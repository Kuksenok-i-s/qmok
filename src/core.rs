use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};

use crate::audio::AudioPlayer;
use crate::core_protocol::{AlbumInfo, CoreCommand, PlaylistInfo, QueueEntry, StateSnapshot};
use crate::error_log;
use crate::playlist::PlaylistDb;

const TICK_MS: u64 = 16;

/// Handle для отправки команд в core и чтения snapshot.
pub struct CoreHandle {
    pub cmd_tx: Sender<CoreCommand>,
    pub snapshot: Arc<Mutex<StateSnapshot>>,
    thread: CoreThread,
}

impl CoreHandle {
    pub fn spawn(initial_track: Option<PathBuf>, autoplay_initial: bool) -> Result<Self> {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(StateSnapshot::default()));

        let snapshot_clone = Arc::clone(&snapshot);
        let handle = thread::Builder::new()
            .name("qmok-core".into())
            .spawn(move || {
                if let Err(err) = core_loop(cmd_rx, snapshot_clone, initial_track, autoplay_initial)
                {
                    error_log::append("core", err);
                }
            })
            .context("Failed to spawn core thread")?;

        Ok(Self {
            cmd_tx,
            snapshot,
            thread: CoreThread { handle },
        })
    }

    pub fn send(&self, cmd: CoreCommand) {
        if self.cmd_tx.send(cmd).is_err() {
            error_log::append(
                "core",
                std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "core command channel closed",
                ),
            );
        }
    }

    pub fn join(self) {
        if let Err(err) = self.thread.handle.join() {
            error_log::append(
                "core",
                std::io::Error::other(format!("Core thread panicked: {err:?}")),
            );
        }
    }
}

struct CoreThread {
    handle: thread::JoinHandle<()>,
}

fn core_loop(
    cmd_rx: Receiver<CoreCommand>,
    snapshot: Arc<Mutex<StateSnapshot>>,
    initial_track: Option<PathBuf>,
    autoplay_initial: bool,
) -> Result<()> {
    let mut audio = AudioPlayer::new().context("Failed to initialize audio in core")?;
    let mut db = PlaylistDb::open().context("Failed to open playlist database")?;

    if initial_track.is_none() {
        if let Ok(Some((path, position, volume))) = db.restore_session() {
            if load_track(&mut audio, &mut db, &path, false).is_ok() {
                audio.set_volume(volume);
                let _ = audio.seek(position);
                audio.pause();
                let _ = db.persist_playback(audio.position(), false, volume);
            }
        }
    }

    if let Some(path) = initial_track {
        load_track(&mut audio, &mut db, &path, autoplay_initial)?;
    }

    publish_snapshot(&audio, &mut db, &snapshot);

    loop {
        match cmd_rx.recv_timeout(Duration::from_millis(TICK_MS)) {
            Ok(cmd) => {
                if matches!(cmd, CoreCommand::Shutdown) {
                    break;
                }
                if let Err(err) = dispatch_command(cmd, &mut audio, &mut db) {
                    error_log::append("playback", err);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }

        if audio.update() {
            audio.pause();
        }

        let _ = db.persist_playback(
            audio.position(),
            audio.has_track() && audio.is_playing(),
            audio.volume(),
        );
        publish_snapshot(&audio, &mut db, &snapshot);
    }

    Ok(())
}

fn dispatch_command(cmd: CoreCommand, audio: &mut AudioPlayer, db: &mut PlaylistDb) -> Result<()> {
    match cmd {
        CoreCommand::Load(path) => {
            load_track(audio, db, &path, false)?;
        }
        CoreCommand::LoadFolder(dir) => {
            load_folder(audio, db, dir.as_path(), false)?;
        }
        CoreCommand::Play => {
            audio.play()?;
        }
        CoreCommand::Pause => {
            audio.pause();
        }
        CoreCommand::Seek(position) => {
            audio.seek(position)?;
        }
        CoreCommand::SetVolume(volume) => {
            audio.set_volume(volume);
        }
        CoreCommand::Next => {
            if let Some(path) = db.next_path() {
                load_track(audio, db, &path, audio.is_playing())?;
            }
        }
        CoreCommand::Prev => {
            if let Some(path) = db.prev_path() {
                load_track(audio, db, &path, audio.is_playing())?;
            }
        }
        CoreCommand::SetNavMode(mode) => {
            db.set_nav_mode(mode)?;
        }
        CoreCommand::JumpToQueueIndex(index) => {
            if let Some(path) = db.jump_to_index(index) {
                load_track(audio, db, &path, audio.is_playing())?;
            }
        }
        CoreCommand::SetActivePlaylist(id) => {
            db.set_active_playlist(id)?;
            if db.nav_mode() == crate::core_protocol::NavMode::Playlist {
                if let Some(path) = db.current_path() {
                    load_track(audio, db, &path, audio.is_playing())?;
                }
            }
        }
        CoreCommand::RebuildSubdirPlaylists => {
            let Some(root) = db.library_root() else {
                anyhow::bail!("No library root — open a folder first (F)");
            };
            let playlist_count = db.build_playlists_from_subdirs(&root)?;
            if playlist_count == 0 {
                anyhow::bail!("No audio in subfolders of {}", root.display());
            }
            db.set_nav_mode(crate::core_protocol::NavMode::Playlist)?;
            if let Some(path) = db.current_path() {
                load_track(audio, db, &path, audio.is_playing())?;
            }
        }
        CoreCommand::RefreshLibraryAlbums => {
            db.invalidate_library_albums();
            if let Some(root) = db.library_root() {
                let _ = db.build_playlists_from_subdirs(&root);
            }
        }
        CoreCommand::SetActiveAlbum(folder) => {
            if let Some(path) = db.activate_album_folder(folder.as_path())? {
                load_track(audio, db, &path, audio.is_playing())?;
            }
        }
        CoreCommand::ToggleTrackLike => {
            if let Some(path) = db.current_path() {
                db.toggle_track_like(&path)?;
            }
        }
        CoreCommand::LoadFolderPlay(dir) => {
            load_folder(audio, db, dir.as_path(), true)?;
        }
        CoreCommand::SetTorrentUnlocked(unlocked) => {
            db.set_app_state(
                crate::paths::TORRENT_UNLOCKED_KEY,
                if unlocked { "1" } else { "0" },
            )?;
        }
        CoreCommand::SetTorrentDownloadDir(dir) => {
            db.set_app_state(
                crate::paths::TORRENT_DOWNLOAD_DIR_KEY,
                &dir.to_string_lossy(),
            )?;
        }
        CoreCommand::Shutdown => {}
    }
    Ok(())
}

fn load_folder(audio: &mut AudioPlayer, db: &mut PlaylistDb, dir: &Path, play: bool) -> Result<()> {
    db.build_folder_queue(dir, None)?;
    let playlist_count = db.build_playlists_from_subdirs(dir)?;
    if playlist_count > 0 {
        db.set_nav_mode(crate::core_protocol::NavMode::Playlist)?;
    }
    if let Some(path) = db.current_path() {
        load_track(audio, db, &path, play)?;
    }
    Ok(())
}

fn load_track(
    audio: &mut AudioPlayer,
    db: &mut PlaylistDb,
    path: &PathBuf,
    play: bool,
) -> Result<()> {
    audio.load(path)?;
    db.load_track(path.clone(), audio.duration())?;
    if play {
        audio.play()?;
    } else {
        audio.pause();
    }
    Ok(())
}

fn publish_snapshot(audio: &AudioPlayer, db: &mut PlaylistDb, snapshot: &Arc<Mutex<StateSnapshot>>) {
    let playing = audio.is_playing();
    let queue: Vec<QueueEntry> = db
        .active_queue_entries()
        .into_iter()
        .map(|(index, title)| QueueEntry { title, index })
        .collect();
    let playlists: Vec<PlaylistInfo> = db
        .list_playlists()
        .unwrap_or_default()
        .into_iter()
        .map(|(id, name)| PlaylistInfo { id, name })
        .collect();
    let library_albums: Vec<AlbumInfo> = db.library_albums().unwrap_or_default();
    let state = StateSnapshot {
        track_name: audio.track_name().to_string(),
        track_title: audio.track_title().map(str::to_string),
        track_artist: audio.track_artist().map(str::to_string),
        has_track: audio.has_track(),
        position: audio.position(),
        duration: audio.duration(),
        playing,
        meter: audio.meter_level(playing),
        nav_mode: db.nav_mode(),
        queue_index: db.queue_index(),
        queue_len: db.active_queue_len(),
        queue,
        playlists,
        active_playlist_id: db.active_playlist_id(),
        library_albums,
        active_album_folder: db
            .album_folder()
            .map(|p| p.to_string_lossy().into_owned()),
        library_root: db.library_root().map(|p| p.to_string_lossy().into_owned()),
        volume: audio.volume(),
        bpm: audio.bpm(),
        track_path: db.current_path().map(|p| p.to_string_lossy().into_owned()),
        track_liked: db
            .current_path()
            .map(|p| db.is_track_liked(&p).unwrap_or(false))
            .unwrap_or(false),
        torrent_unlocked: db
            .get_app_state(crate::paths::TORRENT_UNLOCKED_KEY)
            .ok()
            .flatten()
            .is_some_and(|v| v == "1"),
        torrent_download_dir: db
            .get_app_state(crate::paths::TORRENT_DOWNLOAD_DIR_KEY)
            .ok()
            .flatten(),
    };

    if let Ok(mut guard) = snapshot.lock() {
        *guard = state;
    }
}
