use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::Result;

use crate::core::CoreHandle;
use crate::core_protocol::{
    AlbumInfo, CoreCommand, NavMode, PlaylistInfo, QueueEntry, StateSnapshot,
};
use crate::time::Time;
use crate::torrent_protocol::{TorrentCommand, TorrentSnapshot};
use crate::visual::{VisualFrame, VisualSmoother};
use tokio::sync::mpsc::UnboundedSender;

/// GUI-фасад: команды в core, состояние из snapshot.
pub struct Player {
    pub time: Time,
    cmd_tx: Sender<CoreCommand>,
    snapshot: Arc<Mutex<StateSnapshot>>,
    torrent_cmd_tx: Option<UnboundedSender<TorrentCommand>>,
    torrent_snapshot: Option<Arc<Mutex<TorrentSnapshot>>>,
    /// Якорь для плавной интерполяции позиции между обновлениями core (~16 ms).
    playback_anchor: f32,
    playback_anchor_at: Instant,
    last_track_name: String,
    visual: VisualSmoother,
    /// Кэш core snapshot на один GUI-кадр (обновляется в `tick`).
    frame_state: StateSnapshot,
    /// Кэш torrent snapshot на один GUI-кадр.
    frame_torrent: Option<TorrentSnapshot>,
}

impl Player {
    pub fn new(core: &CoreHandle) -> Self {
        Self {
            time: Time::new(),
            cmd_tx: core.cmd_tx.clone(),
            snapshot: Arc::clone(&core.snapshot),
            torrent_cmd_tx: None,
            torrent_snapshot: None,
            playback_anchor: 0.0,
            playback_anchor_at: Instant::now(),
            last_track_name: String::new(),
            visual: VisualSmoother::new(),
            frame_state: StateSnapshot::default(),
            frame_torrent: None,
        }
    }

    pub fn attach_torrent(&mut self, torrent: &crate::torrent::TorrentHandle) {
        self.torrent_cmd_tx = Some(torrent.cmd_tx.clone());
        self.torrent_snapshot = Some(Arc::clone(&torrent.snapshot));
    }

    pub fn torrent_unlocked(&self) -> bool {
        self.state().torrent_unlocked
    }

    pub fn set_torrent_unlocked(&mut self, unlocked: bool) {
        let _ = self.cmd_tx.send(CoreCommand::SetTorrentUnlocked(unlocked));
    }

    pub fn torrent_download_dir(&self) -> PathBuf {
        self.torrent_snap()
            .map(|s| s.download_dir.clone())
            .unwrap_or_else(|| {
                crate::paths::resolve_download_dir(self.state().torrent_download_dir.as_deref())
            })
    }

    pub fn torrent_entries(&self) -> Vec<crate::torrent_protocol::TorrentEntry> {
        self.torrent_snap()
            .map(|s| s.entries.clone())
            .unwrap_or_default()
    }

    pub fn add_magnet(&mut self, magnet: String, overwrite: bool) {
        if let Some(tx) = &self.torrent_cmd_tx {
            let _ = tx.send(TorrentCommand::AddMagnet { magnet, overwrite });
        }
    }

    pub fn add_torrent_file(&mut self, path: PathBuf, overwrite: bool) {
        if let Some(tx) = &self.torrent_cmd_tx {
            let _ = tx.send(TorrentCommand::AddTorrentFile { path, overwrite });
        }
    }

    pub fn set_torrent_download_dir(&mut self, dir: PathBuf) {
        let _ = self
            .cmd_tx
            .send(CoreCommand::SetTorrentDownloadDir(dir.clone()));
        if let Some(tx) = &self.torrent_cmd_tx {
            let _ = tx.send(TorrentCommand::SetDownloadDir(dir));
        }
    }

    pub fn remove_torrent(&self, info_hash: String) {
        if let Some(tx) = &self.torrent_cmd_tx {
            let _ = tx.send(TorrentCommand::Remove { info_hash });
        }
    }

    pub fn pause_torrent(&self, info_hash: String) {
        if let Some(tx) = &self.torrent_cmd_tx {
            let _ = tx.send(TorrentCommand::Pause { info_hash });
        }
    }

    pub fn resume_torrent(&self, info_hash: String) {
        if let Some(tx) = &self.torrent_cmd_tx {
            let _ = tx.send(TorrentCommand::Resume { info_hash });
        }
    }

    pub fn torrent_history(&self) -> Vec<crate::torrent_protocol::TorrentHistoryEntry> {
        self.torrent_snap()
            .map(|s| s.history.clone())
            .unwrap_or_default()
    }

    pub fn verify_torrent_history(&self, info_hash: String) {
        if let Some(tx) = &self.torrent_cmd_tx {
            let _ = tx.send(TorrentCommand::VerifyHistory { info_hash });
        }
    }

    pub fn resume_torrent_history(&self, info_hash: String) {
        if let Some(tx) = &self.torrent_cmd_tx {
            let _ = tx.send(TorrentCommand::ResumeHistory { info_hash });
        }
    }

    fn torrent_snap(&self) -> Option<&TorrentSnapshot> {
        self.frame_torrent.as_ref()
    }

    fn state(&self) -> &StateSnapshot {
        &self.frame_state
    }

    fn refresh_frame_cache(&mut self) {
        self.frame_state = self
            .snapshot
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        self.frame_torrent = self
            .torrent_snapshot
            .as_ref()
            .and_then(|snap| snap.lock().ok().map(|guard| guard.clone()));
    }

    /// Отображаемый заголовок: тег title или имя файла.
    pub fn display_title(&self) -> String {
        let state = self.state();
        state
            .track_title
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| state.track_name.clone())
    }

    /// Исполнитель из тегов (если есть).
    pub fn track_artist(&self) -> Option<String> {
        self.state().track_artist.clone().filter(|a| !a.is_empty())
    }

    pub fn track_path(&self) -> Option<String> {
        self.state().track_path.clone()
    }

    pub fn has_track(&self) -> bool {
        self.state().has_track
    }

    pub fn track_liked(&self) -> bool {
        self.state().track_liked
    }

    pub fn toggle_track_like(&mut self) {
        let _ = self.cmd_tx.send(CoreCommand::ToggleTrackLike);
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
        self.state().queue.clone()
    }

    pub fn queue_index(&self) -> usize {
        self.state().queue_index
    }

    pub fn play_queue_index(&mut self, index: usize) {
        let _ = self.cmd_tx.send(CoreCommand::JumpToQueueIndex(index));
    }

    pub fn playlists(&self) -> Vec<PlaylistInfo> {
        self.state().playlists.clone()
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

    pub fn refresh_library_albums(&mut self) {
        let _ = self.cmd_tx.send(CoreCommand::RefreshLibraryAlbums);
    }

    pub fn library_albums(&self) -> Vec<AlbumInfo> {
        self.state().library_albums.clone()
    }

    pub fn active_album_folder(&self) -> Option<String> {
        self.state().active_album_folder.clone()
    }

    pub fn set_active_album(&mut self, folder: PathBuf) {
        let _ = self.cmd_tx.send(CoreCommand::SetActiveAlbum(folder));
    }

    pub fn has_library_root(&self) -> bool {
        self.state().library_root.is_some()
    }

    /// Обновляет визуальный таймер (независимо от аудио) и якорь позиции для UI.
    pub fn tick(&mut self) {
        self.refresh_frame_cache();
        self.sync_playback_anchor();

        self.time.tick();

        self.visual
            .update(self.time.elapsed, self.audio_level(), self.time.delta);

        if self.frame_state.playing {
            self.time.play();
        } else {
            self.time.pause();
        }
    }

    fn sync_playback_anchor(&mut self) {
        let state = &self.frame_state;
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
