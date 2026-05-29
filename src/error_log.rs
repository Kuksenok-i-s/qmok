use std::backtrace::Backtrace;
use std::fs::OpenOptions;
use std::io::Write;
use std::panic;

use crate::util;

const LOG_FILE: &str = "error.log";

/// Ставит глобальный panic hook: паника пишется в `error.log` (имя потока,
/// место, сообщение, backtrace), затем вызывается стандартный hook (stderr).
/// Без этого паники в GUI-сборке теряются — у процесса нет видимого stderr,
/// и реальную причину краша на чужой машине не видно.
pub fn install_panic_hook() {
    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("<unnamed>");

        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "<non-string panic payload>".to_string());

        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "<unknown location>".to_string());

        let backtrace = Backtrace::force_capture();

        append(
            "panic",
            format!("thread '{thread_name}' at {location}: {message}\n{backtrace}"),
        );

        default_hook(info);
    }));
}

/// Дописывает ошибку в `./error.log` с меткой времени.
pub fn append(context: &str, err: impl std::fmt::Display) {
    let timestamp = util::now_unix();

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
