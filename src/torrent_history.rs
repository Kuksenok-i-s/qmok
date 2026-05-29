use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::cover_art::IMAGE_EXTS;
use crate::playlist::AUDIO_EXTENSIONS;
use crate::torrent_db::{TorrentDb, TorrentUpsert};
use crate::torrent_util::{
    is_placeholder_torrent_name, name_from_file_paths, torrent_name_from_bytes,
};
use crate::torrent_protocol::{TorrentFileEntry, TorrentFileKind, TorrentVerifyStatus};

const HISTORY_FILE: &str = "history.json";
const HISTORY_TORRENTS_DIR: &str = "history";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredFile {
    name: String,
    size_bytes: u64,
    kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredRecord {
    info_hash: String,
    name: String,
    output_dir: PathBuf,
    files: Vec<StoredFile>,
    total_bytes: u64,
    added_at: u64,
    last_verified_at: Option<u64>,
    verify_ok: Option<bool>,
    verify_message: Option<String>,
}

#[derive(Debug)]
pub struct TorrentHistoryStore {
    db: TorrentDb,
    session_dir: PathBuf,
    verifying: HashMap<String, f32>,
}

impl TorrentHistoryStore {
    /// Открывает хранилище в `qmok.db` и при необходимости мигрирует legacy `history.json`.
    pub fn open(download_dir: &Path) -> Result<Self> {
        let db = TorrentDb::open()?;
        let session_dir = download_dir.join(".session");
        let store = Self {
            db,
            session_dir: session_dir.clone(),
            verifying: HashMap::new(),
        };
        store.migrate_legacy_json(&session_dir)?;
        Ok(store)
    }

    fn migrate_legacy_json(&self, session_dir: &Path) -> Result<()> {
        let json_path = session_dir.join(HISTORY_FILE);
        if !json_path.is_file() {
            return Ok(());
        }

        let bytes = std::fs::read(&json_path)
            .with_context(|| format!("Failed to read legacy {}", json_path.display()))?;
        let records: HashMap<String, StoredRecord> =
            serde_json::from_slice(&bytes).unwrap_or_default();
        if records.is_empty() {
            return Ok(());
        }

        let torrents_dir = session_dir.join(HISTORY_TORRENTS_DIR);
        for record in records.values() {
            if self.db.has_record(&record.info_hash)? {
                continue;
            }
            let files: Vec<TorrentFileEntry> =
                record.files.iter().filter_map(stored_to_entry).collect();
            let torrent_bytes = torrents_dir
                .join(format!("{}.torrent", record.info_hash))
                .is_file()
                .then(|| {
                    std::fs::read(torrents_dir.join(format!("{}.torrent", record.info_hash))).ok()
                })
                .flatten();
            self.db.upsert(TorrentUpsert {
                info_hash: &record.info_hash,
                name: &record.name,
                output_dir: &record.output_dir,
                files: &files,
                total_bytes: record.total_bytes,
                torrent_bytes: torrent_bytes.as_deref(),
                added_at: Some(record.added_at),
            })?;
            if let Some(ok) = record.verify_ok {
                let at = record.last_verified_at.unwrap_or_else(now_unix);
                self.db.set_verify_state(
                    &record.info_hash,
                    at,
                    ok,
                    record.verify_message.clone(),
                )?;
            }
        }

        let backup = session_dir.join("history.json.migrated");
        let _ = std::fs::rename(&json_path, &backup);
        Ok(())
    }

    pub fn discover_from_disk(&mut self, download_dir: &Path) -> Result<()> {
        let read_dir = match std::fs::read_dir(download_dir) {
            Ok(dir) => dir,
            Err(_) => return Ok(()),
        };

        for entry in read_dir.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') || !is_info_hash_dir(name) {
                continue;
            }
            let (files, total_bytes) = scan_media_files(&path);
            if files.is_empty() {
                continue;
            }
            let title = self.discovered_title(name, &files);
            if self.db.has_record(name)? {
                let existing_files = self.db.list_files(name)?;
                let existing_name = self.db.record_name(name)?.unwrap_or_default();
                if existing_files.is_empty() || is_placeholder_torrent_name(&existing_name) {
                    self.db.upsert(TorrentUpsert {
                        info_hash: name,
                        name: &title,
                        output_dir: &path,
                        files: &files,
                        total_bytes,
                        torrent_bytes: None,
                        added_at: None,
                    })?;
                }
                continue;
            }
            self.db.upsert(TorrentUpsert {
                info_hash: name,
                name: &title,
                output_dir: &path,
                files: &files,
                total_bytes,
                torrent_bytes: None,
                added_at: None,
            })?;
        }

        Ok(())
    }

    fn discovered_title(&self, info_hash: &str, files: &[TorrentFileEntry]) -> String {
        let paths: Vec<String> = files.iter().map(|f| f.name.clone()).collect();
        self.resolve_torrent_bytes(info_hash)
            .and_then(|bytes| torrent_name_from_bytes(&bytes))
            .or_else(|| name_from_file_paths(&paths))
            .unwrap_or_else(|| format!("Download {}", short_hash(info_hash)))
    }

    pub fn upsert(
        &mut self,
        info_hash: &str,
        name: &str,
        output_dir: &Path,
        files: &[TorrentFileEntry],
        total_bytes: u64,
        torrent_bytes: Option<&[u8]>,
    ) -> Result<()> {
        self.db.upsert(TorrentUpsert {
            info_hash,
            name,
            output_dir,
            files,
            total_bytes,
            torrent_bytes,
            added_at: None,
        })
    }

    pub fn set_verifying(&mut self, info_hash: &str, progress: f32) {
        self.verifying
            .insert(info_hash.to_string(), progress.clamp(0.0, 1.0));
    }

    pub fn set_session_dir(&mut self, session_dir: PathBuf) {
        self.session_dir = session_dir;
    }

    /// Восстанавливает `dht.json` из БД (или мигрирует legacy файл) перед стартом librqbit.
    pub fn restore_dht_file(&self, session_dir: &Path, download_dir: &Path) -> Result<()> {
        let key = download_dir_key(download_dir);
        let legacy = session_dir.join("dht.json");
        if !self.db.has_dht_blob(&key)? && legacy.is_file() {
            if let Ok(bytes) = std::fs::read(&legacy) {
                if !bytes.is_empty() {
                    self.db.save_dht_blob(&key, &bytes)?;
                }
            }
        }
        if let Some(bytes) = self.db.load_dht_blob(&key)? {
            std::fs::write(&legacy, bytes).with_context(|| {
                format!(
                    "Failed to write DHT cache {}",
                    legacy.display()
                )
            })?;
        }
        Ok(())
    }

    /// Сохраняет актуальный `dht.json` librqbit в БД.
    pub fn persist_dht_file(&self, session_dir: &Path, download_dir: &Path) -> Result<()> {
        let legacy = session_dir.join("dht.json");
        if !legacy.is_file() {
            return Ok(());
        }
        let bytes = std::fs::read(&legacy)
            .with_context(|| format!("Failed to read DHT cache {}", legacy.display()))?;
        if bytes.is_empty() {
            return Ok(());
        }
        self.db
            .save_dht_blob(&download_dir_key(download_dir), &bytes)
    }

    /// Удаляет DHT-кэш с диска и из БД (при конфликте UDP-порта).
    pub fn clear_dht_cache(&self, session_dir: &Path, download_dir: &Path) -> Result<()> {
        let legacy = session_dir.join("dht.json");
        let _ = std::fs::remove_file(&legacy);
        self.db
            .delete_dht_blob(&download_dir_key(download_dir))
    }

    pub fn set_verify_result(
        &mut self,
        info_hash: &str,
        ok: bool,
        message: Option<String>,
    ) -> Result<()> {
        self.verifying.remove(info_hash);
        self.db.set_verify_result(info_hash, ok, message)
    }

    pub fn record_output_dir(&self, info_hash: &str) -> Option<PathBuf> {
        self.db
            .record_output_dir(info_hash)
            .ok()
            .flatten()
            .map(PathBuf::from)
    }

    pub fn record_name(&self, info_hash: &str) -> Option<String> {
        self.db.record_name(info_hash).ok().flatten()
    }

    pub fn resolve_torrent_bytes(&self, info_hash: &str) -> Option<Vec<u8>> {
        if let Ok(Some(bytes)) = self.db.torrent_bytes(info_hash) {
            return Some(bytes);
        }
        let legacy = self
            .session_dir
            .join(HISTORY_TORRENTS_DIR)
            .join(format!("{info_hash}.torrent"));
        if legacy.is_file() {
            if let Ok(bytes) = std::fs::read(&legacy) {
                let _ = self.db.store_metadata_if_missing(info_hash, &bytes);
                return Some(bytes);
            }
        }
        librqbit_session_torrent_path(&self.session_dir, info_hash)
            .and_then(|path| std::fs::read(path).ok())
            .inspect(|bytes| {
                let _ = self.db.store_metadata_if_missing(info_hash, bytes);
            })
    }

    pub fn snapshot(
        &self,
        active_hashes: &HashMap<String, ()>,
    ) -> Vec<crate::torrent_protocol::TorrentHistoryEntry> {
        let records = self.db.list_records().unwrap_or_default();
        records
            .into_iter()
            .filter(|r| !active_hashes.contains_key(&r.info_hash))
            .filter_map(|record| self.to_entry(record).ok())
            .collect()
    }

    fn to_entry(
        &self,
        record: crate::torrent_db::TorrentRecordRow,
    ) -> Result<crate::torrent_protocol::TorrentHistoryEntry> {
        let verify_status = if let Some(progress) = self.verifying.get(&record.info_hash) {
            TorrentVerifyStatus::Verifying {
                progress: *progress,
            }
        } else {
            match record.verify_ok {
                None => TorrentVerifyStatus::Unknown,
                Some(true) => TorrentVerifyStatus::Ok,
                Some(false) => TorrentVerifyStatus::Failed(
                    record
                        .verify_message
                        .clone()
                        .unwrap_or_else(|| "verification failed".to_string()),
                ),
            }
        };

        let files = self.db.list_files(&record.info_hash).unwrap_or_default();

        Ok(crate::torrent_protocol::TorrentHistoryEntry {
            info_hash: record.info_hash.clone(),
            name: record.name,
            output_dir: PathBuf::from(record.output_dir),
            files: Arc::from(files),
            total_bytes: record.total_bytes,
            added_at: record.added_at,
            last_verified_at: record.last_verified_at,
            verify_status,
            has_metadata: self.resolve_torrent_bytes(&record.info_hash).is_some(),
        })
    }
}

fn stored_to_entry(file: &StoredFile) -> Option<TorrentFileEntry> {
    let kind = match file.kind.as_str() {
        "audio" => TorrentFileKind::Audio,
        "cover" | "image" => TorrentFileKind::Image,
        _ => return None,
    };
    Some(TorrentFileEntry {
        name: file.name.clone(),
        size_bytes: file.size_bytes,
        kind,
    })
}

fn is_info_hash_dir(name: &str) -> bool {
    name.len() == 40 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

fn short_hash(hash: &str) -> String {
    hash.chars().take(8).collect()
}

fn download_dir_key(download_dir: &Path) -> String {
    download_dir
        .canonicalize()
        .unwrap_or_else(|_| download_dir.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn scan_media_files(root: &Path) -> (Vec<TorrentFileEntry>, u64) {
    let mut files = Vec::new();
    let mut total_bytes = 0u64;
    scan_media_files_inner(root, root, &mut files, &mut total_bytes);
    files.sort_by(|a, b| a.name.cmp(&b.name));
    (files, total_bytes)
}

fn scan_media_files_inner(
    root: &Path,
    dir: &Path,
    files: &mut Vec<TorrentFileEntry>,
    total_bytes: &mut u64,
) {
    let read_dir = match std::fs::read_dir(dir) {
        Ok(dir) => dir,
        Err(_) => return,
    };

    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_media_files_inner(root, &path, files, total_bytes);
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let kind = if AUDIO_EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
            TorrentFileKind::Audio
        } else if IMAGE_EXTS.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
            TorrentFileKind::Image
        } else {
            continue;
        };
        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        *total_bytes += size_bytes;
        let name = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        files.push(TorrentFileEntry {
            name,
            size_bytes,
            kind,
        });
    }
}

/// Путь к `.torrent` в session store librqbit (совпадает с lowercase hex hash).
fn librqbit_session_torrent_path(session_dir: &Path, info_hash: &str) -> Option<PathBuf> {
    if !is_info_hash_dir(info_hash) {
        return None;
    }
    Some(session_dir.join(format!("{info_hash}.torrent")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_hash_dir_detection() {
        assert!(is_info_hash_dir("c0b414c50e72dbc0459d4c4922364d91793e96cc"));
        assert!(!is_info_hash_dir(".session"));
        assert!(!is_info_hash_dir("short"));
    }
}
