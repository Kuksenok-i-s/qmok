# AGENTS.md

## Purpose

**qmok** — десктопный визуальный аудиоплеер на Rust: winit + egui для UI, wgpu для рендера, rodio для звука. Эффекты — WGSL-шейдеры, реагирующие на время и уровень аудио.

Этот файл — первая точка входа для агента перед изменением кода.

## Document map

1. Этот файл — границы, потоки, владение модулями.
2. [PROFILE.md](PROFILE.md) — профиль проекта (стек, архитектура, ограничения).
3. `.cursor/rules/*.mdc` — конвенции Rust/WGPU.
4. `.cursor/rules/socraticode.mdc` — **обязательный** SocratiCode на каждой итерации работы с `src/`.
5. Исходники в `src/` — источник истины, если документация расходится с кодом.

## SocratiCode (каждая итерация)

Перед поиском/чтением/правкой кода в `src/`:

1. `codebase_status` → при необходимости index/watch/update.
2. `codebase_search` по текущей подзадаче.
3. `codebase_graph_query` / `codebase_impact` перед правкой.
4. Точечный `Read` 1–3 файлов.
5. После сохранения — `codebase_update`, если watcher неактивен.

Подробности — `.cursor/rules/socraticode.mdc`.

## Architecture

```
main (GUI thread)                    core thread
     │                                    │
     ├─ app.rs (winit loop)              ├─ core.rs (command loop)
     ├─ ui.rs (egui overlay)             ├─ audio.rs + audio_meter.rs
     ├─ renderer.rs (wgpu pipelines)     └─ playlist.rs (rusqlite)
     ├─ player.rs (facade → core IPC)
     └─ effects/ (EffectKind + *.wgsl)
```

- **GUI thread** (`app.rs`): окно, ввод, egui, `Renderer::render`, `Player` отправляет команды в core.
- **Core thread** (`core.rs`): rodio, decode/load, meter, SQLite, album/playlist queue. Не блокировать GUI.
- **Renderer** (`renderer.rs`): surface, effect pipeline cache, post-process, egui_wgpu.
- **Player** (`player.rs`): GUI-фасад; `tick()` читает `StateSnapshot`, шлёт `CoreCommand`.

## Module ownership

| Модуль | Ответственность |
|--------|-----------------|
| `main.rs` | Точка входа, CLI-аргумент трека, spawn/join core |
| `app.rs` | winit `ApplicationHandler`, горячие клавиши, focus throttle |
| `core.rs` | Core loop, dispatch команд, snapshot публикация |
| `core_protocol.rs` | `CoreCommand`, `StateSnapshot`, `NavMode` |
| `playlist.rs` | SQLite: `album_queue_items`, `playlist_items`, session state |
| `error_log.rs` | Append в `./error.log` |
| `renderer.rs` | wgpu device/queue, pipelines, uniform buffers, resize |
| `effects/` | `EffectKind`, `include_str!` шейдеров |
| `player.rs` | GUI facade, rfd open dialog |
| `audio.rs` | rodio sink (только core thread) |
| `audio_meter.rs` | Peak/smooth для визуализации |
| `settings.rs` | Intensity, speed, post-process |
| `time.rs` | Визуальный таймер (идёт и на audio-pause) |
| `ui.rs` | egui theme и overlay |

Не смешивать слои: UI не должен напрямую трогать wgpu; шейдеры не должны знать про rodio.

## High-risk areas

- **Uniform layout**: `EffectUniforms` / `PostUniforms` в `renderer.rs` должны совпадать с WGSL struct (порядок и padding).
- **EffectKind::ALL**: при добавлении эффекта обновить enum, `shader_source()`, `name()`, `ALL`, hotkeys в `app.rs`.
- **Resize**: `Renderer::resize` пересоздаёт scene target и post bind group.
- **Потоки**: rodio `OutputStream` только в core; GUI — `CoreCommand` через `mpsc`.
- **SQLite**: все записи в `playlist.rs` из core thread.

## Build & verify

```bash
cargo check
cargo clippy -- -D warnings
cargo build --release
```

Запуск: `./target/release/qmok [path/to/audio]`

## Controls (runtime)

Space — play/pause · ■ — stop (UI) · O — open file · F — open folder (rglob + subdir playlists) · `,`/`.` — prev/next track · N/B — effect · 1/2/3 — effect · +/- — intensity · [/] — volume · P — Album/Playlist · Q/☰ — queue · Esc — back/quit

## Runtime files (CWD)

- `error.log` — ошибки init/playback/render
- `qmok.db` — session, tracks, playlists
