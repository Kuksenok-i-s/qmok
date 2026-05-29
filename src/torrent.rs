use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use librqbit::api::TorrentIdOrHash;
use librqbit::dht::PersistentDhtConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ManagedTorrentState, Session,
    SessionOptions, SessionPersistenceConfig, TorrentStats,
};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::time;

use crate::core_protocol::CoreCommand;
use crate::cover_art::IMAGE_EXTS;
use crate::error_log;
use crate::paths::torrent_output_dir;
use crate::playlist::AUDIO_EXTENSIONS;
use crate::torrent_history::TorrentHistoryStore;
use crate::torrent_protocol::{
    TorrentCommand, TorrentEntry, TorrentFileEntry, TorrentFileKind, TorrentSnapshot, TorrentState,
};
use crate::torrent_util::{
    decode_torrent_text, humanize_torrent_title, is_placeholder_torrent_name,
    magnet_display_name, magnet_info_hash, normalize_magnet_link,
    resolve_torrent_display_name, torrent_file_paths_from_info, torrent_info_hash_from_bytes,
    torrent_name_from_bytes,
};
use crate::worker;

const RATIO_LIMIT: f64 = 1.0;
const POLL_MS_CONNECTING: u64 = 2000;
const POLL_MS_ACTIVE: u64 = 5000;
const POLL_MS_PAUSED: u64 = 15000;
const POLL_MS_IDLE: u64 = 60000;
const DHT_SYNC_POLLS: u32 = 6;
const SNAPSHOT_PROGRESS_STEP: u64 = 512 * 1024;

enum PauseReason {
    User,
    Ratio,
}

enum TorrentAddSource {
    Magnet(String),
    TorrentFile,
}

#[derive(Clone)]
struct MediaSelection {
    files: Arc<[TorrentFileEntry]>,
    total_bytes: u64,
}

enum TorrentEvent {
    Stage {
        key: String,
        stage: String,
    },
    Rekey {
        old_key: String,
        new_key: String,
        name: String,
        overwrite: bool,
    },
    Resolved {
        key: String,
        id: usize,
        info_hash: String,
        name: String,
        output_dir: PathBuf,
        media: MediaSelection,
        overwrite: bool,
        keep_tracked: bool,
        torrent_bytes: Vec<u8>,
    },
    DropTracked {
        info_hash: String,
    },
    FilesReady {
        key: String,
        files: Vec<TorrentFileEntry>,
    },
    HistoryVerifyProgress {
        info_hash: String,
        progress: f32,
    },
    HistoryVerifyDone {
        info_hash: String,
        ok: bool,
        message: String,
    },
    Failed {
        key: String,
        message: String,
    },
}

/// Handle для отправки команд в torrent thread и чтения snapshot.
pub struct TorrentHandle {
    pub cmd_tx: UnboundedSender<TorrentCommand>,
    pub snapshot: Arc<Mutex<TorrentSnapshot>>,
    handle: thread::JoinHandle<()>,
}

impl TorrentHandle {
    pub fn spawn(core_cmd_tx: Sender<CoreCommand>, initial_download_dir: PathBuf) -> Result<Self> {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let snapshot = Arc::new(Mutex::new(TorrentSnapshot {
            download_dir: initial_download_dir.clone(),
            entries: Vec::new(),
            history: Vec::new(),
        }));

        let snapshot_clone = Arc::clone(&snapshot);
        let handle = thread::Builder::new()
            .name("qmok-torrent".into())
            .spawn(move || {
                // Торрент-подсистема не критична для плеера. Паники (включая
                // ошибки времени в librqbit/chrono при сбитых системных часах)
                // ловим здесь, чтобы они не валили весь процесс: детали уже
                // записаны panic hook'ом, аудио/визуал продолжают работать.
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    torrent_thread_main(cmd_rx, snapshot_clone, core_cmd_tx, initial_download_dir)
                }));
                match result {
                    Ok(Ok(())) => {}
                    Ok(Err(err)) => error_log::append("torrent", err),
                    Err(_) => error_log::append(
                        "torrent",
                        "torrent subsystem stopped after a panic; playback continues. \
                         If this is a time error, check the machine's system clock/date.",
                    ),
                }
            })
            .context("Failed to spawn torrent thread")?;

        Ok(Self {
            cmd_tx,
            snapshot,
            handle,
        })
    }

    pub fn send(&self, cmd: TorrentCommand) {
        if self.cmd_tx.send(cmd).is_err() {
            worker::log_command_dropped("torrent");
        }
    }

    pub fn join(self) {
        worker::join_worker("torrent", self.handle);
    }
}

struct TrackedTorrent {
    id: usize,
    info_hash: String,
    name: String,
    output_dir: PathBuf,
    state: TorrentState,
    loaded_playback: bool,
    ratio_stopped: bool,
    reattach_scheduled: bool,
    files: Arc<[TorrentFileEntry]>,
    total_bytes: u64,
    published_progress_bytes: u64,
    published_uploaded_bytes: u64,
    published_state: TorrentState,
}

struct PendingTorrent {
    info_hash: String,
    name: String,
    state: TorrentState,
    files: Arc<[TorrentFileEntry]>,
    total_bytes: u64,
}

struct TorrentRuntime {
    session: Arc<Session>,
    download_dir: PathBuf,
    session_root: PathBuf,
    session_folder: PathBuf,
    dht_sync_ticks: u32,
    snapshot_dirty: bool,
    tracked: HashMap<String, TrackedTorrent>,
    pending: HashMap<String, PendingTorrent>,
    id_by_hash: HashMap<String, usize>,
    history: TorrentHistoryStore,
}

fn torrent_thread_main(
    mut cmd_rx: UnboundedReceiver<TorrentCommand>,
    snapshot: Arc<Mutex<TorrentSnapshot>>,
    core_cmd_tx: Sender<CoreCommand>,
    initial_download_dir: PathBuf,
) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("Failed to create tokio runtime")?;
    runtime.block_on(async {
        std::fs::create_dir_all(&initial_download_dir).with_context(|| {
            format!(
                "Failed to create torrent download dir {}",
                initial_download_dir.display()
            )
        })?;

        let session_folder = initial_download_dir.join(".session");
        std::fs::create_dir_all(&session_folder).with_context(|| {
            format!(
                "Failed to create torrent session dir {}",
                session_folder.display()
            )
        })?;

        let history = TorrentHistoryStore::open(&initial_download_dir)
            .context("Failed to open torrent history database")?;
        history
            .restore_dht_file(&session_folder, &initial_download_dir)
            .context("Failed to restore DHT cache from database")?;

        let session = create_librqbit_session(
            &initial_download_dir,
            &session_folder,
            &history,
        )
        .await
        .context("Failed to create librqbit session")?;

        let mut rt = TorrentRuntime {
            session,
            download_dir: initial_download_dir.clone(),
            session_root: initial_download_dir.clone(),
            session_folder: session_folder.clone(),
            dht_sync_ticks: 0,
            snapshot_dirty: true,
            tracked: HashMap::new(),
            pending: HashMap::new(),
            id_by_hash: HashMap::new(),
            history,
        };

        rt.history.discover_from_disk(&initial_download_dir)?;
        rebuild_tracked_from_session(&mut rt)?;
        publish_snapshot(&rt, &snapshot);

        let (event_tx, mut event_rx) = mpsc::unbounded_channel();
        let mut poll_sleep = Box::pin(time::sleep(poll_interval_for(&rt)));

        loop {
            tokio::select! {
                biased;
                cmd = cmd_rx.recv() => {
                    match cmd {
                        None | Some(TorrentCommand::Shutdown) => break,
                        Some(cmd) => {
                            if let Err(err) = handle_command(cmd, &mut rt, &snapshot, &event_tx).await {
                                error_log::append("torrent", err);
                            }
                            rt.snapshot_dirty = true;
                            publish_snapshot(&rt, &snapshot);
                            rt.snapshot_dirty = false;
                            poll_sleep.as_mut().reset(time::Instant::now() + poll_interval_for(&rt));
                        }
                    }
                }
                event = event_rx.recv() => {
                    if let Some(event) = event {
                        apply_event(&mut rt, event);
                        rt.snapshot_dirty = true;
                        publish_snapshot(&rt, &snapshot);
                        rt.snapshot_dirty = false;
                    }
                }
                _ = poll_sleep.as_mut() => {
                    if let Err(err) = poll_torrents(&mut rt, &core_cmd_tx, &event_tx).await {
                        error_log::append("torrent", err);
                    }
                    if rt.snapshot_dirty {
                        publish_snapshot(&rt, &snapshot);
                        rt.snapshot_dirty = false;
                    }
                    poll_sleep.set(time::sleep(poll_interval_for(&rt)));
                }
            }
        }

        rt.session.stop().await;
        let _ = rt
            .history
            .persist_dht_file(&rt.session_folder, &rt.session_root);
        Ok(())
    })
}

async fn handle_command(
    cmd: TorrentCommand,
    rt: &mut TorrentRuntime,
    snapshot: &Arc<Mutex<TorrentSnapshot>>,
    event_tx: &UnboundedSender<TorrentEvent>,
) -> Result<()> {
    match cmd {
        TorrentCommand::AddMagnet { magnet, overwrite } => {
            let magnet = match normalize_magnet_link(&magnet) {
                Ok(m) => m,
                Err(err) => {
                    let key = format!("pending-{:x}", ephemeral_hash_str(&magnet));
                    rt.insert_pending(key.clone(), "Magnet link".to_string(), String::new());
                    rt.fail_pending(&key, err.to_string());
                    return Ok(());
                }
            };
            let pending_key = magnet_info_hash(&magnet)
                .unwrap_or_else(|| format!("pending-{:x}", ephemeral_hash_str(&magnet)));
            let name = magnet_display_name(&magnet)
                .map(|n| humanize_torrent_title(&n))
                .unwrap_or_else(|| "Magnet link".to_string());
            if !prepare_for_add_ui(rt, &pending_key, overwrite, &name).await? {
                return Ok(());
            }
            rt.insert_pending(
                pending_key.clone(),
                name,
                "connecting to trackers…".to_string(),
            );
            publish_snapshot(rt, snapshot);

            let session = Arc::clone(&rt.session);
            let download_dir = rt.download_dir.clone();
            let tx = event_tx.clone();
            let magnet_url = magnet.clone();
            tokio::spawn(async move {
                if let Err(err) = run_add_job(AddJobRequest {
                    session,
                    download_dir,
                    add: AddTorrent::from_url(magnet_url.clone()),
                    source: TorrentAddSource::Magnet(magnet_url),
                    pending_key,
                    overwrite,
                    keep_tracked: false,
                    event_tx: tx.clone(),
                })
                .await
                {
                    let _ = tx.send(TorrentEvent::Failed {
                        key: err.0,
                        message: err.1,
                    });
                }
            });
        }
        TorrentCommand::AddTorrentFile { path, overwrite } => {
            let bytes = std::fs::read(&path)
                .with_context(|| format!("Failed to read torrent file {}", path.display()))?;
            let pending_key = torrent_info_hash_from_bytes(&bytes)
                .unwrap_or_else(|| format!("pending-file-{:x}", ephemeral_hash_bytes(&bytes)));
            let name = torrent_name_from_bytes(&bytes)
                .or_else(|| {
                    path.file_stem()
                        .and_then(|s| s.to_str())
                        .map(humanize_torrent_title)
                })
                .unwrap_or_else(|| "Torrent file".to_string());
            if !prepare_for_add_ui(rt, &pending_key, overwrite, &name).await? {
                return Ok(());
            }
            rt.insert_pending(
                pending_key.clone(),
                name,
                "reading torrent file…".to_string(),
            );
            publish_snapshot(rt, snapshot);

            let session = Arc::clone(&rt.session);
            let download_dir = rt.download_dir.clone();
            let tx = event_tx.clone();
            tokio::spawn(async move {
                if let Err(err) = run_add_job(AddJobRequest {
                    session,
                    download_dir,
                    add: AddTorrent::from_bytes(bytes),
                    source: TorrentAddSource::TorrentFile,
                    pending_key,
                    overwrite,
                    keep_tracked: false,
                    event_tx: tx.clone(),
                })
                .await
                {
                    let _ = tx.send(TorrentEvent::Failed {
                        key: err.0,
                        message: err.1,
                    });
                }
            });
        }
        TorrentCommand::SetDownloadDir(dir) => {
            std::fs::create_dir_all(&dir).with_context(|| {
                format!("Failed to create torrent download dir {}", dir.display())
            })?;
            rt.download_dir = dir.clone();
            rt.history.set_session_dir(rt.download_dir.join(".session"));
            rt.history.discover_from_disk(&dir)?;
        }
        TorrentCommand::VerifyHistory { info_hash } => {
            if rt.tracked.contains_key(&info_hash) || rt.pending.contains_key(&info_hash) {
                rt.history.set_verify_result(
                    &info_hash,
                    false,
                    Some("Stop or remove active download before verify".to_string()),
                )?;
                return Ok(());
            }
            let Some(bytes) = rt.history.resolve_torrent_bytes(&info_hash) else {
                rt.history.set_verify_result(
                    &info_hash,
                    false,
                    Some("No .torrent metadata saved — re-add once to enable verify".to_string()),
                )?;
                return Ok(());
            };
            let output_dir = rt
                .history
                .record_output_dir(&info_hash)
                .unwrap_or_else(|| torrent_output_dir(&rt.download_dir, &info_hash));
            rt.history.set_verifying(&info_hash, 0.0);
            let session = Arc::clone(&rt.session);
            let tx = event_tx.clone();
            tokio::spawn(async move {
                if let Err(err) =
                    run_verify_job(session, info_hash, bytes, output_dir, tx.clone()).await
                {
                    let _ = tx.send(TorrentEvent::HistoryVerifyDone {
                        info_hash: err.0,
                        ok: false,
                        message: err.1,
                    });
                }
            });
        }
        TorrentCommand::ResumeHistory { info_hash } => {
            let Some(bytes) = rt.history.resolve_torrent_bytes(&info_hash) else {
                rt.history.set_verify_result(
                    &info_hash,
                    false,
                    Some("No .torrent metadata — open .torrent file to resume".to_string()),
                )?;
                return Ok(());
            };
            let name = rt
                .history
                .record_name(&info_hash)
                .filter(|n| !is_placeholder_torrent_name(n))
                .or_else(|| rt.history.resolve_torrent_bytes(&info_hash).and_then(|b| torrent_name_from_bytes(&b)))
                .unwrap_or_else(|| format!("Download {}", &info_hash[..8.min(info_hash.len())]));
            let overwrite = true;
            if !prepare_for_add_ui(rt, &info_hash, overwrite, &name).await? {
                return Ok(());
            }
            rt.insert_pending(
                info_hash.clone(),
                name.clone(),
                "restoring from history…".to_string(),
            );
            publish_snapshot(rt, snapshot);
            let session = Arc::clone(&rt.session);
            let download_dir = rt.download_dir.clone();
            let tx = event_tx.clone();
            tokio::spawn(async move {
                if let Err(err) = run_add_job(AddJobRequest {
                    session,
                    download_dir,
                    add: AddTorrent::from_bytes(bytes.clone()),
                    source: TorrentAddSource::TorrentFile,
                    pending_key: info_hash,
                    overwrite,
                    keep_tracked: false,
                    event_tx: tx.clone(),
                })
                .await
                {
                    let _ = tx.send(TorrentEvent::Failed {
                        key: err.0,
                        message: err.1,
                    });
                }
            });
        }
        TorrentCommand::Pause { info_hash } => {
            pause_torrent(rt, &info_hash, PauseReason::User).await?;
        }
        TorrentCommand::Resume { info_hash } => {
            resume_torrent(rt, &info_hash).await?;
        }
        TorrentCommand::Remove { info_hash } => {
            remove_torrent(rt, &info_hash).await?;
        }
        TorrentCommand::Shutdown => {}
    }
    Ok(())
}

async fn prepare_for_add(rt: &mut TorrentRuntime, key: &str, overwrite: bool) -> Result<()> {
    if rt.pending.contains_key(key) {
        if overwrite {
            rt.remove_pending(key);
        } else {
            anyhow::bail!("Torrent already added");
        }
    }
    if rt.tracked.contains_key(key) {
        if overwrite {
            remove_torrent(rt, key).await?;
        } else {
            anyhow::bail!("Torrent already added");
        }
    }
    Ok(())
}

/// Как `prepare_for_add`, но дубликат/ошибка → pending с `Error` в UI вместо только error.log.
async fn prepare_for_add_ui(
    rt: &mut TorrentRuntime,
    key: &str,
    overwrite: bool,
    name: &str,
) -> Result<bool> {
    if let Err(err) = prepare_for_add(rt, key, overwrite).await {
        rt.insert_pending(key.to_string(), name.to_string(), String::new());
        rt.fail_pending(key, err.to_string());
        return Ok(false);
    }
    Ok(true)
}

fn apply_event(rt: &mut TorrentRuntime, event: TorrentEvent) {
    match event {
        TorrentEvent::Stage { key, stage } => {
            if rt.pending.contains_key(&key) {
                rt.update_pending_stage(&key, &stage);
            }
        }
        TorrentEvent::Rekey {
            old_key,
            new_key,
            name,
            overwrite,
        } => {
            if rt.tracked.contains_key(&new_key) {
                if overwrite {
                    rt.id_by_hash.remove(&new_key);
                    rt.tracked.remove(&new_key);
                } else {
                    rt.fail_pending(&old_key, "Torrent already added".to_string());
                    return;
                }
            }
            if let Some(pending) = rt.pending.remove(&old_key) {
                rt.pending.insert(
                    new_key.clone(),
                    PendingTorrent {
                        info_hash: new_key,
                        name,
                        state: pending.state,
                        files: pending.files,
                        total_bytes: pending.total_bytes,
                    },
                );
            }
        }
        TorrentEvent::Resolved {
            key,
            id,
            info_hash,
            name,
            output_dir,
            media,
            overwrite,
            keep_tracked,
            torrent_bytes,
        } => {
            rt.remove_pending(&key);
            if overwrite && rt.tracked.contains_key(&info_hash) && !keep_tracked {
                rt.id_by_hash.remove(&info_hash);
                rt.tracked.remove(&info_hash);
            } else if let Some(tracked) = rt.tracked.get_mut(&info_hash) {
                tracked.id = id;
                tracked.name = name.clone();
                tracked.output_dir = output_dir.clone();
                tracked.state = TorrentState::Downloading;
                tracked.files = Arc::clone(&media.files);
                tracked.total_bytes = media.total_bytes;
                tracked.reattach_scheduled = false;
                tracked.published_state = TorrentState::Downloading;
                rt.id_by_hash.insert(info_hash.clone(), id);
                let _ = rt.history.upsert(
                    &info_hash,
                    &name,
                    &output_dir,
                    media.files.as_ref(),
                    media.total_bytes,
                    Some(&torrent_bytes),
                );
                return;
            }
            rt.track_new(
                id,
                info_hash.clone(),
                name.clone(),
                output_dir.clone(),
                TorrentState::Downloading,
                media.clone(),
            );
            let _ = rt.history.upsert(
                &info_hash,
                &name,
                &output_dir,
                media.files.as_ref(),
                media.total_bytes,
                Some(&torrent_bytes),
            );
        }
        TorrentEvent::DropTracked { info_hash } => {
            rt.id_by_hash.remove(&info_hash);
            rt.tracked.remove(&info_hash);
        }
        TorrentEvent::FilesReady { key, files } => {
            if let Some(pending) = rt.pending.get_mut(&key) {
                pending.total_bytes = files.iter().map(|f| f.size_bytes).sum();
                pending.files = Arc::from(files);
            }
        }
        TorrentEvent::HistoryVerifyProgress {
            info_hash,
            progress,
        } => {
            rt.history.set_verifying(&info_hash, progress);
        }
        TorrentEvent::HistoryVerifyDone {
            info_hash,
            ok,
            message,
        } => {
            let _ = rt.history.set_verify_result(
                &info_hash,
                ok,
                if message.is_empty() {
                    None
                } else {
                    Some(message)
                },
            );
        }
        TorrentEvent::Failed { key, message } => {
            if rt.pending.contains_key(&key) {
                rt.fail_pending(&key, message.clone());
            } else if let Some(tracked) = rt.tracked.get_mut(&key) {
                tracked.reattach_scheduled = false;
                tracked.state = TorrentState::Error(message);
            }
        }
    }
}

type AddJobError = (String, String);

struct AddJobRequest<'a> {
    session: Arc<Session>,
    download_dir: PathBuf,
    add: AddTorrent<'a>,
    source: TorrentAddSource,
    pending_key: String,
    overwrite: bool,
    keep_tracked: bool,
    event_tx: UnboundedSender<TorrentEvent>,
}

async fn run_add_job(req: AddJobRequest<'_>) -> std::result::Result<(), AddJobError> {
    let AddJobRequest {
        session,
        download_dir,
        add,
        source,
        mut pending_key,
        overwrite,
        keep_tracked,
        event_tx,
    } = req;
    let fallback_name = match &source {
        TorrentAddSource::Magnet(url) => magnet_display_name(url),
        TorrentAddSource::TorrentFile => None,
    };

    send_stage(&event_tx, &pending_key, "fetching metadata…");

    let list_opts = AddTorrentOptions {
        list_only: true,
        ..Default::default()
    };
    let response = session
        .add_torrent(add, Some(list_opts))
        .await
        .map_err(|err| (pending_key.clone(), err.to_string()))?;

    let AddTorrentResponse::ListOnly(list) = response else {
        return Err((
            pending_key,
            "Expected list-only response when inspecting torrent".to_string(),
        ));
    };

    let info_hash = list.info_hash.as_string();

    if overwrite {
        let _ = session
            .delete(TorrentIdOrHash::Hash(list.info_hash), false)
            .await;
        if !keep_tracked {
            let _ = event_tx.send(TorrentEvent::DropTracked {
                info_hash: info_hash.clone(),
            });
        }
    }

    let file_paths = torrent_file_paths_from_info(&list.info);
    let only_files = filter_media_indices(&file_paths);
    if !only_files
        .iter()
        .any(|&idx| is_audio_path(&file_paths[idx]))
    {
        return Err((
            pending_key,
            "Torrent has no supported audio files".to_string(),
        ));
    }

    let media = media_selection(&file_paths, &only_files, &list.info);
    let name = resolve_torrent_display_name(
        list.info.name.as_ref().map(|n| decode_torrent_text(n.as_ref())).filter(|n| !n.is_empty()),
        &file_paths,
        fallback_name,
    );
    let torrent_bytes = list.torrent_bytes.to_vec();

    let _ = event_tx.send(TorrentEvent::FilesReady {
        key: pending_key.clone(),
        files: media.files.to_vec(),
    });

    if pending_key != info_hash {
        let _ = event_tx.send(TorrentEvent::Rekey {
            old_key: pending_key.clone(),
            new_key: info_hash.clone(),
            name: name.clone(),
            overwrite,
        });
        pending_key = info_hash.clone();
    }

    send_stage(&event_tx, &pending_key, "preparing download…");

    let output_dir = torrent_output_dir(&download_dir, &info_hash);
    std::fs::create_dir_all(&output_dir).map_err(|err| {
        (
            pending_key.clone(),
            format!(
                "Failed to create torrent output dir {}: {err}",
                output_dir.display()
            ),
        )
    })?;

    // librqbit: overwrite=false использует create_new и падает, если файлы уже на диске
    // (докачка после рестарта). UI «Overwrite» — только замена записи в session/списке.
    let add_opts = AddTorrentOptions {
        only_files: Some(only_files),
        output_folder: Some(output_dir.to_string_lossy().into_owned()),
        overwrite: true,
        ..Default::default()
    };

    let readd = match source {
        TorrentAddSource::Magnet(url) => AddTorrent::from_url(url),
        TorrentAddSource::TorrentFile => AddTorrent::from_bytes(torrent_bytes.clone()),
    };

    send_stage(&event_tx, &pending_key, "starting download…");

    let response = session
        .add_torrent(readd, Some(add_opts))
        .await
        .map_err(|err| (pending_key.clone(), err.to_string()))?;

    match response {
        AddTorrentResponse::Added(id, handle) | AddTorrentResponse::AlreadyManaged(id, handle) => {
            if handle.is_paused() {
                let _ = session.unpause(&handle).await;
            }
            let _ = event_tx.send(TorrentEvent::Resolved {
                key: pending_key,
                id,
                info_hash,
                name,
                output_dir,
                media,
                overwrite,
                keep_tracked,
                torrent_bytes,
            });
            Ok(())
        }
        AddTorrentResponse::ListOnly(_) => Err((
            pending_key,
            "Unexpected list-only response on second add".to_string(),
        )),
    }
}

type VerifyJobError = (String, String);

async fn run_verify_job(
    session: Arc<Session>,
    info_hash: String,
    torrent_bytes: Vec<u8>,
    output_dir: PathBuf,
    event_tx: UnboundedSender<TorrentEvent>,
) -> std::result::Result<(), VerifyJobError> {
    let list_opts = AddTorrentOptions {
        list_only: true,
        ..Default::default()
    };
    let response = session
        .add_torrent(
            AddTorrent::from_bytes(torrent_bytes.clone()),
            Some(list_opts),
        )
        .await
        .map_err(|err| (info_hash.clone(), err.to_string()))?;

    let AddTorrentResponse::ListOnly(list) = response else {
        return Err((
            info_hash,
            "Expected list-only response when verifying torrent".to_string(),
        ));
    };

    let file_paths = torrent_file_paths_from_info(&list.info);
    let only_files = filter_media_indices(&file_paths);
    if only_files.is_empty() {
        return Err((
            info_hash,
            "Torrent has no supported media files".to_string(),
        ));
    }

    let _ = session
        .delete(TorrentIdOrHash::Hash(list.info_hash), false)
        .await;

    let add_opts = AddTorrentOptions {
        paused: true,
        overwrite: true,
        only_files: Some(only_files),
        output_folder: Some(output_dir.to_string_lossy().into_owned()),
        ..Default::default()
    };

    let response = session
        .add_torrent(AddTorrent::from_bytes(torrent_bytes), Some(add_opts))
        .await
        .map_err(|err| (info_hash.clone(), err.to_string()))?;

    let handle = response
        .into_handle()
        .ok_or_else(|| (info_hash.clone(), "Failed to start verify job".to_string()))?;
    let torrent_id = handle.id();

    let mut last_progress = 0.0f32;
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let stats = handle.stats();
        let progress = if stats.total_bytes > 0 {
            stats.progress_bytes as f32 / stats.total_bytes as f32
        } else {
            0.0
        };
        if (progress - last_progress).abs() > 0.01 {
            last_progress = progress;
            let _ = event_tx.send(TorrentEvent::HistoryVerifyProgress {
                info_hash: info_hash.clone(),
                progress,
            });
        }

        let finished: Option<(bool, String)> = handle.with_state(|state| match state {
            ManagedTorrentState::Initializing(_) => None,
            ManagedTorrentState::Paused(_) => {
                let stats = handle.stats();
                if stats.finished {
                    Some((true, "All selected files verified".to_string()))
                } else {
                    let missing = stats.total_bytes.saturating_sub(stats.progress_bytes);
                    Some((
                        false,
                        format!("Missing or corrupt data ({missing} bytes needed)"),
                    ))
                }
            }
            ManagedTorrentState::Live(l) => l.get_hns().and_then(|h| {
                if h.finished() {
                    Some((true, "All selected files verified".to_string()))
                } else {
                    None
                }
            }),
            ManagedTorrentState::Error(err) => Some((false, err.to_string())),
            _ => None,
        });

        if let Some((ok, message)) = finished {
            let _ = session.delete(TorrentIdOrHash::Id(torrent_id), false).await;
            let _ = event_tx.send(TorrentEvent::HistoryVerifyDone {
                info_hash: info_hash.clone(),
                ok,
                message,
            });
            return Ok(());
        }
    }
}

fn session_options(session_folder: &Path, dht_persistent: bool) -> SessionOptions {
    SessionOptions {
        persistence: Some(SessionPersistenceConfig::Json {
            folder: Some(session_folder.to_path_buf()),
        }),
        disable_dht_persistence: !dht_persistent,
        enable_upnp_port_forwarding: false,
        dht_config: dht_persistent.then(|| PersistentDhtConfig {
            config_filename: Some(session_folder.join("dht.json")),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn poll_interval_for(rt: &TorrentRuntime) -> Duration {
    if !rt.pending.is_empty() {
        return Duration::from_millis(POLL_MS_CONNECTING);
    }
    if rt.tracked.values().any(|t| {
        matches!(
            t.state,
            TorrentState::Downloading | TorrentState::Connecting(_)
        )
    }) {
        Duration::from_millis(POLL_MS_ACTIVE)
    } else if rt.tracked.is_empty() {
        Duration::from_millis(POLL_MS_IDLE)
    } else {
        Duration::from_millis(POLL_MS_PAUSED)
    }
}

fn stats_publish_changed(
    tracked: &mut TrackedTorrent,
    progress_bytes: u64,
    uploaded_bytes: u64,
    state: &TorrentState,
) -> bool {
    let changed = tracked.published_state != *state
        || progress_bytes.abs_diff(tracked.published_progress_bytes) >= SNAPSHOT_PROGRESS_STEP
        || uploaded_bytes != tracked.published_uploaded_bytes;
    if changed {
        tracked.published_progress_bytes = progress_bytes;
        tracked.published_uploaded_bytes = uploaded_bytes;
        tracked.published_state = state.clone();
    }
    changed
}

fn dht_port_in_use(err: &anyhow::Error) -> bool {
    err.chain()
        .any(|cause| cause.to_string().contains("Address already in use"))
}

async fn create_librqbit_session(
    download_dir: &Path,
    session_folder: &Path,
    history: &TorrentHistoryStore,
) -> Result<Arc<Session>> {
    let opts = session_options(session_folder, true);
    match Session::new_with_opts(download_dir.to_path_buf(), opts).await {
        Ok(session) => Ok(session),
        Err(err) if dht_port_in_use(&err) => {
            error_log::append(
                "torrent",
                format!(
                    "DHT port busy ({err:#}); retrying with ephemeral DHT (close other qmok instances if downloads stall)"
                ),
            );
            history.clear_dht_cache(session_folder, download_dir)?;
            Session::new_with_opts(
                download_dir.to_path_buf(),
                session_options(session_folder, false),
            )
            .await
            .context("Failed to create librqbit session after DHT port retry")
        }
        Err(err) => Err(err).context("Failed to initialize librqbit session"),
    }
}

fn send_stage(event_tx: &UnboundedSender<TorrentEvent>, key: &str, stage: &str) {
    let _ = event_tx.send(TorrentEvent::Stage {
        key: key.to_string(),
        stage: stage.to_string(),
    });
}

fn schedule_reattach(
    rt: &TorrentRuntime,
    info_hash: &str,
    event_tx: &UnboundedSender<TorrentEvent>,
) {
    let Some(bytes) = rt.history.resolve_torrent_bytes(info_hash) else {
        return;
    };
    let session = Arc::clone(&rt.session);
    let download_dir = rt.download_dir.clone();
    let info_hash = info_hash.to_string();
    let tx = event_tx.clone();
    tokio::spawn(async move {
        if let Err(err) = run_add_job(AddJobRequest {
            session,
            download_dir,
            add: AddTorrent::from_bytes(bytes),
            source: TorrentAddSource::TorrentFile,
            pending_key: info_hash,
            overwrite: true,
            keep_tracked: true,
            event_tx: tx.clone(),
        })
        .await
        {
            let _ = tx.send(TorrentEvent::Failed {
                key: err.0,
                message: err.1,
            });
        }
    });
}

fn rebuild_tracked_from_session(rt: &mut TorrentRuntime) -> Result<()> {
    struct RestoredTorrent {
        id: usize,
        info_hash: String,
        name: String,
        output_dir: PathBuf,
        media: MediaSelection,
        finished: bool,
        paused: bool,
    }

    let existing: HashSet<String> = rt.tracked.keys().cloned().collect();
    let download_dir = rt.download_dir.clone();
    let restored = RefCell::new(Vec::new());
    rt.session.with_torrents(|torrents| {
        for (id, handle) in torrents {
            let info_hash = handle.info_hash().as_string();
            if existing.contains(&info_hash) {
                continue;
            }

            let output_dir = torrent_output_dir(&download_dir, &info_hash);
            let handle_name = handle
                .name()
                .filter(|n| !n.is_empty())
                .map(|n| humanize_torrent_title(&n));

            let (media, name) = handle
                .with_metadata(|meta| {
                    let file_paths = torrent_file_paths_from_info(&meta.info);
                    let only_files = handle
                        .only_files()
                        .unwrap_or_else(|| filter_media_indices(&file_paths));
                    let media = media_selection(&file_paths, &only_files, &meta.info);
                    let root = meta
                        .info
                        .name
                        .as_ref()
                        .map(|n| decode_torrent_text(n.as_ref()))
                        .filter(|n| !n.is_empty());
                    let name = resolve_torrent_display_name(root, &file_paths, handle_name.clone());
                    (media, name)
                })
                .unwrap_or((
                    MediaSelection {
                        files: Arc::from([]),
                        total_bytes: 0,
                    },
                    handle_name.unwrap_or_else(|| "Unknown release".to_string()),
                ));

            let finished = handle.stats().finished;
            let paused = handle.is_paused();
            restored.borrow_mut().push(RestoredTorrent {
                id,
                info_hash,
                name,
                output_dir,
                media,
                finished,
                paused,
            });
        }
    });

    for item in restored.into_inner() {
        let state = if item.finished {
            TorrentState::Complete
        } else if item.paused {
            TorrentState::Paused
        } else {
            TorrentState::Downloading
        };
        rt.track_new(
            item.id,
            item.info_hash.clone(),
            item.name.clone(),
            item.output_dir.clone(),
            state,
            item.media.clone(),
        );
        let _ = rt.history.upsert(
            &item.info_hash,
            &item.name,
            &item.output_dir,
            item.media.files.as_ref(),
            item.media.total_bytes,
            None,
        );
        if item.finished {
            if let Some(tracked) = rt.tracked.get_mut(&item.info_hash) {
                tracked.loaded_playback = true;
            }
        }
    }

    Ok(())
}

fn media_selection(
    file_paths: &[String],
    only_files: &[usize],
    info: &librqbit::TorrentMetaV1Info<librqbit::ByteBufOwned>,
) -> MediaSelection {
    let mut files = Vec::new();
    let mut total_bytes = 0u64;

    let file_lengths: Vec<u64> = info
        .iter_file_lengths()
        .ok()
        .map(|iter| iter.collect())
        .unwrap_or_default();

    for &index in only_files {
        let Some(path) = file_paths.get(index) else {
            continue;
        };
        let size_bytes = file_lengths.get(index).copied().unwrap_or(0);
        total_bytes += size_bytes;
        let file_name = Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| path.clone());

        let kind = if is_audio_path(path) {
            TorrentFileKind::Audio
        } else if is_image_path(path) {
            TorrentFileKind::Image
        } else {
            continue;
        };

        files.push(TorrentFileEntry {
            name: file_name,
            size_bytes,
            kind,
        });
    }

    MediaSelection {
        files: Arc::from(files),
        total_bytes,
    }
}

impl TorrentRuntime {
    fn insert_pending(&mut self, info_hash: String, name: String, stage: String) {
        self.pending.insert(
            info_hash.clone(),
            PendingTorrent {
                info_hash,
                name,
                state: TorrentState::Connecting(stage),
                files: Arc::from([]),
                total_bytes: 0,
            },
        );
    }

    fn update_pending_stage(&mut self, info_hash: &str, stage: &str) {
        if let Some(pending) = self.pending.get_mut(info_hash) {
            pending.state = TorrentState::Connecting(stage.to_string());
        }
    }

    fn fail_pending(&mut self, info_hash: &str, message: String) {
        if let Some(pending) = self.pending.get_mut(info_hash) {
            pending.state = TorrentState::Error(message);
        }
    }

    fn remove_pending(&mut self, info_hash: &str) {
        self.pending.remove(info_hash);
    }

    fn track_new(
        &mut self,
        id: usize,
        info_hash: String,
        name: String,
        output_dir: PathBuf,
        state: TorrentState,
        media: MediaSelection,
    ) {
        self.id_by_hash.insert(info_hash.clone(), id);
        let published_state = state.clone();
        self.tracked.insert(
            info_hash.clone(),
            TrackedTorrent {
                id,
                info_hash,
                name,
                output_dir,
                state,
                loaded_playback: false,
                ratio_stopped: false,
                reattach_scheduled: false,
                files: Arc::clone(&media.files),
                total_bytes: media.total_bytes,
                published_progress_bytes: 0,
                published_uploaded_bytes: 0,
                published_state,
            },
        );
    }
}

fn filter_media_indices(file_paths: &[String]) -> Vec<usize> {
    file_paths
        .iter()
        .enumerate()
        .filter(|(_, path)| is_media_path(path))
        .map(|(idx, _)| idx)
        .collect()
}

fn is_media_path(path: &str) -> bool {
    is_audio_path(path) || is_image_path(path)
}

fn is_audio_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|&e| ext.eq_ignore_ascii_case(e))
        })
}

fn is_image_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| IMAGE_EXTS.iter().any(|&e| ext.eq_ignore_ascii_case(e)))
}

async fn poll_torrents(
    rt: &mut TorrentRuntime,
    core_cmd_tx: &Sender<CoreCommand>,
    event_tx: &UnboundedSender<TorrentEvent>,
) -> Result<()> {
    rt.dht_sync_ticks = rt.dht_sync_ticks.wrapping_add(1);
    if rt.dht_sync_ticks.is_multiple_of(DHT_SYNC_POLLS) {
        let _ = rt
            .history
            .persist_dht_file(&rt.session_folder, &rt.session_root);
    }

    let hashes: Vec<String> = rt.tracked.keys().cloned().collect();
    for info_hash in hashes {
        let id = match rt.id_by_hash.get(&info_hash).copied() {
            Some(id) => id,
            None => continue,
        };

        let handle = rt.session.get(TorrentIdOrHash::Id(id));
        let stats = handle.as_ref().map(|h| h.stats());

        if stats.is_none() {
            let mut reattach = false;
            if let Some(tracked) = rt.tracked.get_mut(&info_hash) {
                let prev = tracked.state.clone();
                if tracked.reattach_scheduled {
                    tracked.state = TorrentState::Error(
                        "download lost from session — remove and Resume, or re-add .torrent"
                            .to_string(),
                    );
                } else if rt.history.resolve_torrent_bytes(&info_hash).is_some() {
                    tracked.reattach_scheduled = true;
                    tracked.state = TorrentState::Connecting("reconnecting…".to_string());
                    reattach = true;
                } else {
                    tracked.state =
                        TorrentState::Error("download lost — re-add .torrent file".to_string());
                }
                if tracked.state != prev {
                    rt.snapshot_dirty = true;
                }
            }
            if reattach {
                schedule_reattach(rt, &info_hash, event_tx);
            }
            continue;
        }

        let handle = handle.context("torrent handle missing after stats")?;
        let stats = stats.context("torrent stats missing after handle")?;

        let user_paused = rt
            .tracked
            .get(&info_hash)
            .is_some_and(|t| t.state == TorrentState::Paused);
        if user_paused && !handle.is_paused() {
            let _ = rt.session.pause(&handle).await;
        }

        if let Some(error) = stats.error.clone() {
            if let Some(tracked) = rt.tracked.get_mut(&info_hash) {
                if tracked.state != TorrentState::Error(error.clone()) {
                    tracked.state = TorrentState::Error(error);
                    rt.snapshot_dirty = true;
                }
            }
            continue;
        }

        let finished = stats.finished;
        let downloaded = stats.progress_bytes;
        let uploaded = stats.uploaded_bytes;
        let ratio_reached =
            finished && downloaded > 0 && uploaded as f64 >= downloaded as f64 * RATIO_LIMIT;

        let ratio_stopped = rt
            .tracked
            .get(&info_hash)
            .map(|t| t.ratio_stopped)
            .unwrap_or(false);
        if ratio_reached && !ratio_stopped {
            pause_torrent(rt, &info_hash, PauseReason::Ratio).await?;
        }

        let mut load_folder: Option<PathBuf> = None;
        if let Some(tracked) = rt.tracked.get_mut(&info_hash) {
            if finished {
                if ratio_reached {
                    tracked.ratio_stopped = true;
                    tracked.state = TorrentState::RatioReached;
                } else if uploaded > 0 {
                    tracked.state = TorrentState::Seeding;
                } else {
                    tracked.state = TorrentState::Complete;
                }

                if !tracked.loaded_playback {
                    tracked.loaded_playback = true;
                    load_folder = Some(tracked.output_dir.clone());
                }
            } else if tracked.state != TorrentState::Paused {
                tracked.state = TorrentState::Downloading;
            }

            let state = tracked.state.clone();
            if stats_publish_changed(tracked, downloaded, uploaded, &state) {
                rt.snapshot_dirty = true;
            }
        }

        if let Some(output_dir) = load_folder {
            let _ = core_cmd_tx.send(CoreCommand::LoadFolderPlay(output_dir));
        }
    }

    Ok(())
}

fn torrent_stats(rt: &TorrentRuntime, id: usize) -> Option<TorrentStats> {
    rt.session
        .get(TorrentIdOrHash::Id(id))
        .map(|handle| handle.stats())
}

async fn pause_torrent(
    rt: &mut TorrentRuntime,
    info_hash: &str,
    reason: PauseReason,
) -> Result<()> {
    let id = rt
        .id_by_hash
        .get(info_hash)
        .copied()
        .context("Unknown torrent")?;

    if let Some(handle) = rt.session.get(TorrentIdOrHash::Id(id)) {
        if let Err(err) = rt.session.pause(&handle).await {
            if !err.to_string().contains("already paused") {
                return Err(err);
            }
        }
    }

    if let Some(tracked) = rt.tracked.get_mut(info_hash) {
        if matches!(reason, PauseReason::User) && tracked.state != TorrentState::RatioReached {
            tracked.state = TorrentState::Paused;
        }
    }
    Ok(())
}

async fn resume_torrent(rt: &mut TorrentRuntime, info_hash: &str) -> Result<()> {
    let id = rt
        .id_by_hash
        .get(info_hash)
        .copied()
        .context("Unknown torrent")?;

    if let Some(handle) = rt.session.get(TorrentIdOrHash::Id(id)) {
        if handle.is_paused() {
            rt.session.unpause(&handle).await?;
        }
    }

    if let Some(tracked) = rt.tracked.get_mut(info_hash) {
        if tracked.state == TorrentState::Paused {
            tracked.state = TorrentState::Downloading;
        }
    }
    Ok(())
}

async fn remove_torrent(rt: &mut TorrentRuntime, info_hash: &str) -> Result<()> {
    if rt.pending.remove(info_hash).is_some() {
        return Ok(());
    }

    let id = rt
        .id_by_hash
        .get(info_hash)
        .copied()
        .context("Unknown torrent")?;

    rt.session
        .delete(TorrentIdOrHash::Id(id), false)
        .await
        .context("Failed to remove torrent")?;

    rt.id_by_hash.remove(info_hash);
    rt.tracked.remove(info_hash);
    Ok(())
}

fn publish_snapshot(rt: &TorrentRuntime, snapshot: &Arc<Mutex<TorrentSnapshot>>) {
    let mut entries: Vec<TorrentEntry> = Vec::new();

    for pending in rt.pending.values() {
        entries.push(TorrentEntry {
            name: pending.name.clone(),
            info_hash: pending.info_hash.clone(),
            progress: 0.0,
            state: pending.state.clone(),
            download_speed: 0,
            upload_speed: 0,
            downloaded_bytes: 0,
            total_bytes: pending.total_bytes,
            uploaded_bytes: 0,
            files: Arc::clone(&pending.files),
            eta_label: None,
            output_dir: PathBuf::new(),
        });
    }

    for tracked in rt.tracked.values() {
        let ui_stats = torrent_stats(rt, tracked.id)
            .map(|stats| stats_to_ui(&stats))
            .unwrap_or_else(|| TorrentStatsUi {
                total_bytes: tracked.total_bytes,
                ..TorrentStatsUi::default()
            });

        entries.push(TorrentEntry {
            name: tracked.name.clone(),
            info_hash: tracked.info_hash.clone(),
            progress: ui_stats.progress,
            state: tracked.state.clone(),
            download_speed: ui_stats.download_speed,
            upload_speed: ui_stats.upload_speed,
            downloaded_bytes: ui_stats.downloaded_bytes,
            total_bytes: ui_stats.total_bytes.max(tracked.total_bytes),
            uploaded_bytes: ui_stats.uploaded_bytes,
            files: Arc::clone(&tracked.files),
            eta_label: ui_stats.eta_label,
            output_dir: tracked.output_dir.clone(),
        });
    }

    entries.sort_by(|a, b| a.name.cmp(&b.name));

    let mut active_hashes: HashMap<String, ()> = HashMap::new();
    for pending in rt.pending.keys() {
        active_hashes.insert(pending.clone(), ());
    }
    for tracked in rt.tracked.keys() {
        active_hashes.insert(tracked.clone(), ());
    }
    let history = rt.history.snapshot(&active_hashes);

    if let Ok(mut guard) = snapshot.lock() {
        *guard = TorrentSnapshot {
            download_dir: rt.download_dir.clone(),
            entries,
            history,
        };
    }
}

#[derive(Debug, Clone, Default)]
struct TorrentStatsUi {
    progress: f32,
    download_speed: u64,
    upload_speed: u64,
    downloaded_bytes: u64,
    total_bytes: u64,
    uploaded_bytes: u64,
    eta_label: Option<String>,
}

fn stats_to_ui(stats: &TorrentStats) -> TorrentStatsUi {
    let progress = if stats.total_bytes > 0 {
        stats.progress_bytes as f32 / stats.total_bytes as f32
    } else {
        0.0
    };
    let (download_speed, upload_speed, eta_label) = stats
        .live
        .as_ref()
        .map(|live| {
            (
                speed_bytes_per_sec(live.download_speed.mbps),
                speed_bytes_per_sec(live.upload_speed.mbps),
                live.time_remaining.as_ref().map(|eta| eta.to_string()),
            )
        })
        .unwrap_or((0, 0, None));

    TorrentStatsUi {
        progress,
        download_speed,
        upload_speed,
        downloaded_bytes: stats.progress_bytes,
        total_bytes: stats.total_bytes,
        uploaded_bytes: stats.uploaded_bytes,
        eta_label,
    }
}

fn speed_bytes_per_sec(mbps: f64) -> u64 {
    (mbps * 1024.0 * 1024.0).max(0.0) as u64
}

/// Эфемерный ключ pending до получения info_hash; не для персистентности.
fn ephemeral_hash_str(value: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Эфемерный ключ pending для .torrent до inspect; не для персистентности.
fn ephemeral_hash_bytes(value: &[u8]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}
