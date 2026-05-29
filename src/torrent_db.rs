use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};

use crate::torrent_protocol::{TorrentFileEntry, TorrentFileKind};

pub const DB_FILE: &str = "qmok.db";

/// Запись торрента в `qmok.db` (метаданные + файлы + опциональный `.torrent` BLOB).
pub struct TorrentDb {
    conn: Connection,
}

impl std::fmt::Debug for TorrentDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TorrentDb")
    }
}

#[derive(Debug, Clone)]
pub struct TorrentRecordRow {
    pub info_hash: String,
    pub name: String,
    pub output_dir: String,
    pub total_bytes: u64,
    pub added_at: u64,
    pub last_verified_at: Option<u64>,
    pub verify_ok: Option<bool>,
    pub verify_message: Option<String>,
}

pub struct TorrentUpsert<'a> {
    pub info_hash: &'a str,
    pub name: &'a str,
    pub output_dir: &'a Path,
    pub files: &'a [TorrentFileEntry],
    pub total_bytes: u64,
    pub torrent_bytes: Option<&'a [u8]>,
    pub added_at: Option<u64>,
}

impl TorrentDb {
    pub fn open() -> Result<Self> {
        let conn = Connection::open(DB_FILE).context("Failed to open qmok.db for torrents")?;
        conn.execute_batch(
            "
            PRAGMA journal_mode=WAL;
            PRAGMA foreign_keys=ON;
            CREATE TABLE IF NOT EXISTS torrent_records (
                info_hash TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                output_dir TEXT NOT NULL,
                total_bytes INTEGER NOT NULL DEFAULT 0,
                added_at INTEGER NOT NULL,
                last_verified_at INTEGER,
                verify_ok INTEGER,
                verify_message TEXT
            );
            CREATE TABLE IF NOT EXISTS torrent_files (
                info_hash TEXT NOT NULL,
                sort_order INTEGER NOT NULL,
                name TEXT NOT NULL,
                size_bytes INTEGER NOT NULL,
                kind TEXT NOT NULL,
                PRIMARY KEY (info_hash, sort_order),
                FOREIGN KEY (info_hash) REFERENCES torrent_records(info_hash) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS torrent_metadata (
                info_hash TEXT PRIMARY KEY,
                torrent_bytes BLOB NOT NULL,
                FOREIGN KEY (info_hash) REFERENCES torrent_records(info_hash) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS torrent_dht (
                download_dir TEXT PRIMARY KEY,
                dht_json BLOB NOT NULL,
                updated_at INTEGER NOT NULL
            );
            ",
        )?;
        Ok(Self { conn })
    }

    pub fn has_record(&self, info_hash: &str) -> Result<bool> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM torrent_records WHERE info_hash = ?1",
            params![info_hash],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn upsert(&self, row: TorrentUpsert<'_>) -> Result<()> {
        let TorrentUpsert {
            info_hash,
            name,
            output_dir,
            files,
            total_bytes,
            torrent_bytes,
            added_at,
        } = row;
        let added_at = added_at.unwrap_or_else(now_unix);
        let output_dir = output_dir.to_string_lossy();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO torrent_records (
                info_hash, name, output_dir, total_bytes, added_at,
                last_verified_at, verify_ok, verify_message
             ) VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL, NULL)
             ON CONFLICT(info_hash) DO UPDATE SET
                name = excluded.name,
                output_dir = excluded.output_dir,
                total_bytes = excluded.total_bytes",
            params![info_hash, name, output_dir.as_ref(), total_bytes, added_at],
        )?;
        tx.execute(
            "DELETE FROM torrent_files WHERE info_hash = ?1",
            params![info_hash],
        )?;
        for (sort_order, file) in files.iter().enumerate() {
            tx.execute(
                "INSERT INTO torrent_files (info_hash, sort_order, name, size_bytes, kind)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    info_hash,
                    sort_order as i64,
                    file.name,
                    file.size_bytes,
                    file.kind.label(),
                ],
            )?;
        }
        if let Some(bytes) = torrent_bytes.filter(|b| !b.is_empty()) {
            tx.execute(
                "INSERT INTO torrent_metadata (info_hash, torrent_bytes)
                 VALUES (?1, ?2)
                 ON CONFLICT(info_hash) DO UPDATE SET torrent_bytes = excluded.torrent_bytes",
                params![info_hash, bytes],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_verify_result(
        &self,
        info_hash: &str,
        ok: bool,
        message: Option<String>,
    ) -> Result<()> {
        self.set_verify_state(info_hash, now_unix(), ok, message)
    }

    pub fn set_verify_state(
        &self,
        info_hash: &str,
        last_verified_at: u64,
        ok: bool,
        message: Option<String>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE torrent_records
             SET last_verified_at = ?2, verify_ok = ?3, verify_message = ?4
             WHERE info_hash = ?1",
            params![info_hash, last_verified_at, i32::from(ok), message],
        )?;
        Ok(())
    }

    pub fn record_output_dir(&self, info_hash: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT output_dir FROM torrent_records WHERE info_hash = ?1",
                params![info_hash],
                |row| row.get(0),
            )
            .optional()
            .context("Failed to read torrent output_dir")
    }

    pub fn record_name(&self, info_hash: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT name FROM torrent_records WHERE info_hash = ?1",
                params![info_hash],
                |row| row.get(0),
            )
            .optional()
            .context("Failed to read torrent name")
    }

    pub fn torrent_bytes(&self, info_hash: &str) -> Result<Option<Vec<u8>>> {
        self.conn
            .query_row(
                "SELECT torrent_bytes FROM torrent_metadata WHERE info_hash = ?1",
                params![info_hash],
                |row| row.get(0),
            )
            .optional()
            .context("Failed to read torrent metadata blob")
    }

    pub fn list_records(&self) -> Result<Vec<TorrentRecordRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT info_hash, name, output_dir, total_bytes, added_at,
                    last_verified_at, verify_ok, verify_message
             FROM torrent_records
             ORDER BY added_at DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let verify_ok: Option<i32> = row.get(6)?;
            Ok(TorrentRecordRow {
                info_hash: row.get(0)?,
                name: row.get(1)?,
                output_dir: row.get(2)?,
                total_bytes: row.get(3)?,
                added_at: row.get(4)?,
                last_verified_at: row.get(5)?,
                verify_ok: verify_ok.map(|v| v != 0),
                verify_message: row.get(7)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .context("Failed to list torrent records")
    }

    pub fn list_files(&self, info_hash: &str) -> Result<Vec<TorrentFileEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT name, size_bytes, kind FROM torrent_files
             WHERE info_hash = ?1
             ORDER BY sort_order ASC",
        )?;
        let rows = stmt.query_map(params![info_hash], |row| {
            let kind_str: String = row.get(2)?;
            let kind = match kind_str.as_str() {
                "audio" => TorrentFileKind::Audio,
                "cover" | "image" => TorrentFileKind::Image,
                _ => {
                    return Err(rusqlite::Error::InvalidColumnType(
                        2,
                        kind_str,
                        rusqlite::types::Type::Text,
                    ))
                }
            };
            Ok(TorrentFileEntry {
                name: row.get(0)?,
                size_bytes: row.get(1)?,
                kind,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .context("Failed to list torrent files")
    }

    pub fn has_dht_blob(&self, download_dir: &str) -> Result<bool> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM torrent_dht WHERE download_dir = ?1",
            params![download_dir],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    pub fn load_dht_blob(&self, download_dir: &str) -> Result<Option<Vec<u8>>> {
        self.conn
            .query_row(
                "SELECT dht_json FROM torrent_dht WHERE download_dir = ?1",
                params![download_dir],
                |row| row.get(0),
            )
            .optional()
            .context("Failed to read DHT blob")
    }

    pub fn save_dht_blob(&self, download_dir: &str, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO torrent_dht (download_dir, dht_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(download_dir) DO UPDATE SET
                dht_json = excluded.dht_json,
                updated_at = excluded.updated_at",
            params![download_dir, bytes, now_unix()],
        )?;
        Ok(())
    }

    pub fn delete_dht_blob(&self, download_dir: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM torrent_dht WHERE download_dir = ?1",
            params![download_dir],
        )?;
        Ok(())
    }

    pub fn store_metadata_if_missing(&self, info_hash: &str, torrent_bytes: &[u8]) -> Result<()> {
        if torrent_bytes.is_empty() {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO torrent_metadata (info_hash, torrent_bytes)
             VALUES (?1, ?2)
             ON CONFLICT(info_hash) DO NOTHING",
            params![info_hash, torrent_bytes],
        )?;
        Ok(())
    }
}

fn now_unix() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torrent_protocol::TorrentFileKind;

    #[test]
    fn upsert_and_read_roundtrip() {
        let dir = std::env::temp_dir().join(format!("qmok-torrent-db-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _ = std::fs::remove_file(dir.join(super::DB_FILE));
        let prev = std::env::current_dir().unwrap();
        std::env::set_current_dir(&dir).unwrap();

        let db = TorrentDb::open().unwrap();
        let files = vec![crate::torrent_protocol::TorrentFileEntry {
            name: "track.mp3".to_string(),
            size_bytes: 123,
            kind: TorrentFileKind::Audio,
        }];
        db.upsert(TorrentUpsert {
            info_hash: "c0b414c50e72dbc0459d4c4922364d91793e96cc",
            name: "Test",
            output_dir: &dir,
            files: &files,
            total_bytes: 123,
            torrent_bytes: Some(b"d8:announce"),
            added_at: Some(42),
        })
        .unwrap();

        let records = db.list_records().unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].name, "Test");
        assert_eq!(db.list_files(&records[0].info_hash).unwrap().len(), 1);
        assert_eq!(
            db.torrent_bytes(&records[0].info_hash).unwrap().as_deref(),
            Some(b"d8:announce".as_slice())
        );

        let _ = std::env::set_current_dir(prev);
        let _ = std::fs::remove_dir_all(dir);
    }
}
