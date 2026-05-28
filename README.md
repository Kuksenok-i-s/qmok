# qmok

Desktop visual audio player: **winit** + **egui** + **wgpu** + **rodio**. Full-screen WGSL effects react to time and audio level.

## Build

```bash
cargo build --release
```

Verify:

```bash
cargo check
cargo clippy -- -D warnings
```

## Run

```bash
./target/release/qmok
./target/release/qmok /path/to/track.mp3
```

Run from the directory where you want `error.log` and `qmok.db` created (current working directory).

## Controls

| Key | Action |
|-----|--------|
| Space | Play / pause |
| O | Open audio file |
| `,` / `.` | Previous / next track |
| N / B | Next / previous effect |
| 1 / 2 / 3 | Select effect preset |
| + / - | Effect intensity |
| [ / ] | Volume down / up |
| P | Toggle Album / Playlist navigation |
| Esc | Quit |

## Queue modes

- **Album** — all audio files in the same folder as the current track (sorted by name); prev/next cycles through them.
- **Playlist** — tracks from the default SQLite playlist. If empty, falls back to Album mode.

Opening a track adds it to the default playlist automatically.

## Session restore

On startup (without a CLI track argument), qmok restores the last track and position from `qmok.db` and starts **paused**.

CLI track argument loads that file and starts **playing**.

## Files in CWD

| File | Purpose |
|------|---------|
| `error.log` | Append-only log for init, playback, and render errors |
| `qmok.db` | SQLite: tracks, playlists, album/playlist queues, session state |

## Supported audio

Common formats via symphonia/rodio: MP3, FLAC, WAV, OGG, AAC, M4A.

## Architecture

- **GUI thread** — window, egui, wgpu renderer, file dialog
- **Core thread** — rodio playback, audio meter, SQLite, track queue

See [PROFILE.md](PROFILE.md) for full project profile and [AGENTS.md](AGENTS.md) for agent guidelines.
