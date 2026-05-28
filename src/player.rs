use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::Result;

use crate::core::CoreHandle;
use crate::core_protocol::{CoreCommand, NavMode, PlaylistInfo, QueueEntry, StateSnapshot};
use crate::time::Time;
use crate::visual::{VisualFrame, VisualSmoother};

/// GUI-фасад: команды в core, состояние из snapshot.
pub struct Player {
    pub time: Time,
    cmd_tx: Sender<CoreCommand>,
    snapshot: Arc<Mutex<StateSnapshot>>,
    /// Якорь для плавной интерполяции позиции между обновлениями core (~16 ms).
    playback_anchor: f32,
    playback_anchor_at: Instant,
    last_track_name: String,
    visual: VisualSmoother,
}

impl Player {
    pub fn new(core: &CoreHandle) -> Self {
        Self {
            time: Time::new(),
            cmd_tx: core.cmd_tx.clone(),
            snapshot: Arc::clone(&core.snapshot),
            playback_anchor: 0.0,
            playback_anchor_at: Instant::now(),
            last_track_name: String::new(),
            visual: VisualSmoother::new(),
        }
    }

    fn state(&self) -> StateSnapshot {
        self.snapshot
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn track_name(&self) -> String {
        self.state().track_name
    }

    pub fn has_track(&self) -> bool {
        self.state().has_track
    }

    pub fn duration(&self) -> f32 {
        self.state().duration
    }

    /// Плавная позиция для UI и шейдеров: интерполяция между snapshot core.
    pub fn display_position(&self) -> f32 {
        let state = self.state();
        if !state.has_track {
            return 0.0;
        }

        let duration = state.duration;
        let mut pos = if state.playing {
            self.playback_anchor + self.playback_anchor_at.elapsed().as_secs_f32()
        } else {
            self.playback_anchor
        };

        if duration > 0.0 {
            pos = pos.clamp(0.0, duration);
        } else {
            pos = pos.max(0.0);
        }
        pos
    }

    pub fn nav_mode(&self) -> NavMode {
        self.state().nav_mode
    }

    pub fn nav_mode_label(&self) -> &'static str {
        self.nav_mode().label()
    }

    pub fn queue_label(&self) -> String {
        let s = self.state();
        if s.queue_len == 0 {
            return String::new();
        }
        format!("{}/{}", s.queue_index + 1, s.queue_len)
    }

    pub fn audio_level(&self) -> f32 {
        let state = self.state();
        if state.playing {
            state.meter
        } else {
            0.0
        }
    }

    /// Сглаженные параметры для фоновых шейдеров.
    pub fn visual_frame(&self) -> VisualFrame {
        self.visual.frame(self.bpm())
    }

    pub fn volume(&self) -> f32 {
        self.state().volume
    }

    pub fn bpm(&self) -> f32 {
        self.state().bpm
    }

    pub fn queue(&self) -> Vec<QueueEntry> {
        self.state().queue
    }

    pub fn queue_index(&self) -> usize {
        self.state().queue_index
    }

    pub fn play_queue_index(&mut self, index: usize) {
        let _ = self.cmd_tx.send(CoreCommand::JumpToQueueIndex(index));
    }

    pub fn playlists(&self) -> Vec<PlaylistInfo> {
        self.state().playlists
    }

    pub fn active_playlist_id(&self) -> i64 {
        self.state().active_playlist_id
    }

    pub fn set_active_playlist(&mut self, id: i64) {
        let _ = self.cmd_tx.send(CoreCommand::SetActivePlaylist(id));
    }

    pub fn rebuild_subdir_playlists(&mut self) {
        let _ = self.cmd_tx.send(CoreCommand::RebuildSubdirPlaylists);
    }

    pub fn has_library_root(&self) -> bool {
        self.state().library_root.is_some()
    }

    /// Обновляет визуальный таймер (независимо от аудио) и якорь позиции для UI.
    pub fn tick(&mut self) {
        let state = self.state();
        self.sync_playback_anchor(&state);

        self.time.tick();

        self.visual.update(
            self.time.elapsed,
            self.audio_level(),
            self.time.delta,
        );

        if state.playing {
            self.time.play();
        } else {
            self.time.pause();
        }
    }

    fn sync_playback_anchor(&mut self, state: &StateSnapshot) {
        const DRIFT_THRESHOLD: f32 = 0.15;

        let track_changed = state.track_name != self.last_track_name;
        if track_changed {
            self.last_track_name = state.track_name.clone();
            self.playback_anchor = state.position;
            self.playback_anchor_at = Instant::now();
            return;
        }

        if !state.has_track {
            self.playback_anchor = 0.0;
            self.playback_anchor_at = Instant::now();
            return;
        }

        if !state.playing {
            if (self.playback_anchor - state.position).abs() > 0.01 {
                self.playback_anchor = state.position;
            }
            self.playback_anchor_at = Instant::now();
            return;
        }

        let expected = self.playback_anchor + self.playback_anchor_at.elapsed().as_secs_f32();
        if (state.position - expected).abs() > DRIFT_THRESHOLD {
            self.playback_anchor = state.position;
            self.playback_anchor_at = Instant::now();
        }
    }

    /// Мгновенно обновляет якорь (клик/drag по ползунку).
    pub fn scrub_to(&mut self, position: f32) {
        let duration = self.duration();
        self.playback_anchor = if duration > 0.0 {
            position.clamp(0.0, duration)
        } else {
            position.max(0.0)
        };
        self.playback_anchor_at = Instant::now();
    }

    pub fn load_track(&mut self, path: PathBuf) {
        let _ = self.cmd_tx.send(CoreCommand::Load(path));
    }

    /// Файл или папка (macOS: одно окно; остальные ОС: выбор файла).
    pub fn open_audio_dialog(&mut self) -> Result<bool> {
        let Some(path) = crate::open_dialog::pick_audio_path() else {
            return Ok(false);
        };

        if path.is_dir() {
            let _ = self.cmd_tx.send(CoreCommand::LoadFolder(path));
        } else {
            self.load_track(path);
        }
        Ok(true)
    }

    /// Только папка (рекурсивный scan).
    pub fn open_folder_dialog(&mut self) -> Result<bool> {
        let Some(dir) = rfd::FileDialog::new()
            .set_title("Open folder")
            .pick_folder()
        else {
            return Ok(false);
        };

        let _ = self.cmd_tx.send(CoreCommand::LoadFolder(dir));
        Ok(true)
    }

    pub fn play(&mut self) {
        let _ = self.cmd_tx.send(CoreCommand::Play);
    }

    pub fn pause(&mut self) {
        let _ = self.cmd_tx.send(CoreCommand::Pause);
    }

    pub fn toggle_playback(&mut self) {
        if self.state().playing {
            self.pause();
        } else {
            self.play();
        }
    }

    pub fn stop(&mut self) {
        let _ = self.cmd_tx.send(CoreCommand::Stop);
        self.time.stop();
        self.visual.reset();
        self.playback_anchor = 0.0;
        self.playback_anchor_at = Instant::now();
    }

    pub fn seek(&mut self, position: f32) {
        self.scrub_to(position);
        let _ = self.cmd_tx.send(CoreCommand::Seek(position));
    }

    pub fn seek_fraction(&mut self, fraction: f32) {
        if self.duration() <= 0.0 {
            return;
        }
        self.seek(fraction.clamp(0.0, 1.0) * self.duration());
    }

    pub fn set_volume(&mut self, volume: f32) {
        let _ = self.cmd_tx.send(CoreCommand::SetVolume(volume));
    }

    pub fn adjust_volume(&mut self, delta: f32) {
        self.set_volume((self.volume() + delta).clamp(0.0, 1.0));
    }

    pub fn next_track(&mut self) {
        let _ = self.cmd_tx.send(CoreCommand::Next);
    }

    pub fn prev_track(&mut self) {
        let _ = self.cmd_tx.send(CoreCommand::Prev);
    }

    pub fn set_nav_mode(&mut self, mode: NavMode) {
        let _ = self.cmd_tx.send(CoreCommand::SetNavMode(mode));
    }

    pub fn toggle_nav_mode(&mut self) {
        let next = match self.nav_mode() {
            NavMode::Album => NavMode::Playlist,
            NavMode::Playlist => NavMode::Album,
        };
        self.set_nav_mode(next);
    }
}
