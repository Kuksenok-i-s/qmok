mod app;
mod audio;
mod audio_meter;
mod core;
mod core_protocol;
mod effects;
mod error_log;
mod open_dialog;
mod player;
mod playlist;
mod renderer;
mod settings;
mod track_meta;
mod time;
mod ui;
mod visual;

use std::path::PathBuf;
use anyhow::Result;

/// Точка входа: запускает GUI и core в разных потоках.
fn main() -> Result<()> {
    let initial_track = std::env::args().nth(1).map(PathBuf::from);

    println!("qmok visual player");
    println!("Controls:");
    println!("  Space     - play / pause");
    println!("  ■         - stop (UI button)");
    println!("  O / ♫     - open audio file or folder");
    println!("  F / 📁    - open folder (rglob album + subdir playlists)");
    println!("  , / .     - prev / next track");
    println!("  N / B     - next / prev effect");
    println!("  1/2/3     - select effect");
    println!("  +/-       - intensity");
    println!("  [ / ]     - volume");
    println!("  P         - toggle Album / Playlist mode");
    println!("  Q / ☰     - queue overlay");
    println!("  Esc       - back from queue / quit");
    if let Some(path) = &initial_track {
        println!("Track: {}", path.display());
    }
    println!();

    let autoplay = initial_track.is_some();
    let core = core::CoreHandle::spawn(initial_track, autoplay)?;

    app::App::run(core)
}
