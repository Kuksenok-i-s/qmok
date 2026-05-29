use std::thread::JoinHandle;

use crate::error_log;

/// Logs when a background worker command channel is already closed.
pub fn log_command_dropped(target: &'static str) {
    error_log::append(
        target,
        std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            format!("{target} command channel closed"),
        ),
    );
}

/// Joins a background worker thread and logs panics.
pub fn join_worker(target: &'static str, handle: JoinHandle<()>) {
    if let Err(err) = handle.join() {
        error_log::append(
            target,
            std::io::Error::other(format!("{target} thread panicked: {err:?}")),
        );
    }
}
