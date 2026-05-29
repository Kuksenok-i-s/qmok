use anyhow::{Context, Result};
use rusqlite::Connection;

pub const DB_FILE: &str = "qmok.db";

/// Opens `qmok.db` with shared PRAGMA settings for all callers.
pub fn open_db() -> Result<Connection> {
    let conn = Connection::open(DB_FILE).context("Failed to open qmok.db")?;
    conn.execute_batch(
        "
        PRAGMA journal_mode=WAL;
        PRAGMA foreign_keys=ON;
        PRAGMA busy_timeout=5000;
        ",
    )?;
    Ok(conn)
}
