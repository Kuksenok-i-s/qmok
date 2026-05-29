use std::fs::OpenOptions;
use std::io::Write;
use std::time::SystemTime;

const LOG_FILE: &str = "error.log";

/// Дописывает ошибку в `./error.log` с меткой времени.
pub fn append(context: &str, err: impl std::fmt::Display) {
    let timestamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let line = format!("[{timestamp}] {context}: {err:#}\n");

    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(LOG_FILE) {
        let _ = file.write_all(line.as_bytes());
    }

    eprintln!("{context}: {err:#}");
}

/// Логирует критическую ошибку и завершает процесс.
pub fn fatal(context: &str, err: impl std::fmt::Display) -> ! {
    append(context, err);
    std::process::exit(1);
}
