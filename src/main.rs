mod app;
mod audio;
mod audio_meter;
mod core;
mod db;
mod core_protocol;
mod cover_art;
mod effects;
mod error_log;
mod frame_profile;
mod open_dialog;
mod paths;
mod player;
mod playlist;
mod renderer;
mod settings;
mod time;
mod torrent;
mod torrent_db;
mod torrent_history;
mod torrent_protocol;
mod torrent_util;
mod track_meta;
mod ui;
mod util;
mod visual;
mod worker;

use anyhow::Result;
use std::path::PathBuf;

/// Точка входа: запускает GUI и core в разных потоках.
fn main() -> Result<()> {
    error_log::install_panic_hook();
    frame_profile::init_from_env();

    let initial_track = std::env::args().nth(1).map(PathBuf::from);

    println!("qmok visual player");
    println!("Controls:");
    println!("  Space     - play / pause");
    println!("  O / 📂    - open audio file or folder");
    println!("  , / .     - prev / next track");
    println!("  N / B     - next / prev effect");
    println!("  1/2/3/4   - select effect");
    println!("  +/-       - intensity");
    println!("  [ / ]     - volume");
    println!("  P         - toggle Album / Playlist mode");
    println!("  Q / ☰     - queue overlay");
    println!("  Esc       - back from queue / quit");
    if let Some(path) = &initial_track {
        println!("Track: {}", path.display());
    }
    println!();

    // При старте не автозапускаем: последняя сессия или трек из argv — только на паузе.
    let core = core::CoreHandle::spawn(initial_track, false)?;

    let download_dir = match playlist::PlaylistDb::open() {
        Ok(db) => {
            let custom = db
                .get_app_state(paths::TORRENT_DOWNLOAD_DIR_KEY)
                .ok()
                .flatten();
            paths::resolve_download_dir(custom.as_deref())
        }
        Err(_) => paths::default_download_dir(),
    };
    let torrent = torrent::TorrentHandle::spawn(core.cmd_tx.clone(), download_dir)?;
    app::App::run(core, torrent)
}
