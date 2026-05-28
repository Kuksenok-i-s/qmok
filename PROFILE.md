# Профиль проекта: qmok

## Кратко

| | |
|---|---|
| **Название** | qmok |
| **Версия** | 0.1.0 |
| **Тип** | Desktop-приложение (нативное окно) |
| **Язык** | Rust 2021 |
| **Назначение** | Визуальный аудиоплеер: полноэкранные WGSL-эффекты, реагирующие на время и уровень звука |
| **Лицензия** | Не указана в репозитории |
| **Платформы** | macOS, Linux, Windows (через winit/wgpu/rodio) |

## Стек

| Слой | Crate | Версия | Роль |
|------|-------|--------|------|
| Окно / ввод | winit | 0.30 | Event loop, клавиатура, resize, focus |
| UI overlay | egui + egui-winit + egui-wgpu | 0.30 | Панель плеера поверх сцены |
| Рендер | wgpu | 23 | GPU: эффекты → post-process → egui |
| Аудио | rodio | 0.19 | Воспроизведение, seek (через reload sink) |
| БД | rusqlite (bundled) | 0.32 | Треки, плейлисты, сессия |
| Диалог файлов | rfd | 0.15 | Open track (GUI thread) |
| Ошибки | anyhow | 1 | Контекст на границах модулей |
| GPU data | bytemuck | 1 | Uniform buffers (`Pod`) |

## Архитектура

Два потока: GUI не блокируется decode/seek/SQLite.

```
┌─────────────────────────────────────────────────────────────┐
│ GUI thread (main)                                           │
│  main → App (winit) → Renderer (wgpu) + ui (egui)           │
│  Player ──mpsc──► CoreCommand                               │
│  Player ◄──Arc<Mutex<StateSnapshot>>── core                 │
└─────────────────────────────────────────────────────────────┘
                              │
┌─────────────────────────────▼───────────────────────────────┐
│ Core thread ("qmok-core")                                   │
│  core_loop: commands → audio + playlist → snapshot          │
│  AudioPlayer (rodio) · AudioMeter · PlaylistDb (SQLite)     │
└─────────────────────────────────────────────────────────────┘
```

### Пайплайн рендера (каждый кадр)

```
Effect shader (fullscreen tri) → scene texture
    → post_process.wgsl (blur/glow) → swapchain
    → egui (player bar) → present
```

### Поток данных аудио

```
Файл → Decoder (rodio) → MeteredSource → Sink
                              ↓
                         AudioMeter (atomic peak)
                              ↓
                    StateSnapshot.meter → шейдеры
```

## Структура репозитория

```
qmok/
├── Cargo.toml
├── README.md          # Быстрый старт
├── PROFILE.md         # Этот файл
├── AGENTS.md          # Контекст для AI-агентов
├── src/
│   ├── main.rs
│   ├── app.rs         # winit ApplicationHandler
│   ├── ui.rs          # egui: нижняя панель плеера
│   ├── renderer.rs    # wgpu pipelines, uniforms
│   ├── player.rs      # GUI facade → core
│   ├── core.rs        # Core thread loop
│   ├── core_protocol.rs
│   ├── audio.rs
│   ├── audio_meter.rs
│   ├── playlist.rs    # qmok.db
│   ├── settings.rs
│   ├── time.rs
│   ├── error_log.rs
│   └── effects/
│       ├── mod.rs
│       ├── blurred_gradient.wgsl
│       ├── plasma.wgsl
│       ├── noise_flow.wgsl
│       └── post_process.wgsl
└── .cursor/rules/     # Конвенции разработки
```

## Модули и владение

| Модуль | Поток | Зона ответственности |
|--------|-------|----------------------|
| `app.rs` | GUI | Окно, hotkeys, focus throttle (~10 FPS без фокуса) |
| `ui.rs` | GUI | Тема egui, transport, progress, volume |
| `renderer.rs` | GUI | wgpu init, кэш effect pipelines, resize |
| `player.rs` | GUI | Команды в core, `tick()` + `Time` |
| `core.rs` | Core | Dispatch, `audio.update()`, persist |
| `playlist.rs` | Core | Album/Playlist, restore сессии |
| `audio.rs` | Core | rodio sink, seek, position |
| `effects/` | — | WGSL + `EffectKind` |

## Визуальные эффекты

| Preset | Файл | Hotkey |
|--------|------|--------|
| Blurred Gradient | `blurred_gradient.wgsl` | 1 |
| Plasma | `plasma.wgsl` | 2 |
| Noise Flow | `noise_flow.wgsl` | 3 |

Переключение по кругу: `N` / `B`. Intensity: `+` / `-`.  
Параметры `speed`, `blur`, `glow` — в `PlayerSettings` (по умолчанию; UI-панель FX убрана).

Uniform `EffectUniforms` (32 B): `time`, `width`, `height`, `intensity`, `speed`, `audio_level`, padding — синхрон с WGSL обязателен.

## Очередь треков

| Режим | Поведение |
|-------|-----------|
| **Album** | Все audio-файлы в папке текущего трека, sorted, prev/next по кругу |
| **Playlist** | Очередь из SQLite `playlist_items`; если пусто → fallback Album |

Переключение режима: `P`. Трек при открытии добавляется в default playlist.

## Сессия и файлы runtime

Запускать из каталога, где нужны лог и БД (CWD):

| Файл | Содержимое |
|------|------------|
| `qmok.db` | `tracks`, `playlists`, `playlist_items`, `album_queue_items`, `app_state` |
| `error.log` | Init, playback, render (append) |

| Сценарий старта | Поведение |
|-----------------|-----------|
| Без CLI-аргумента | Restore last track + position, **paused** |
| `qmok track.mp3` | Load + **autoplay** |

## Управление

| Клавиша | Действие |
|---------|----------|
| Space | Play / pause |
| O | Открыть файл |
| `,` / `.` | Prev / next track |
| N / B | Next / prev effect |
| 1 / 2 / 3 | Preset эффекта |
| + / - | Intensity |
| [ / ] | Volume |
| P | Album ↔ Playlist |
| Esc | Выход |

## Сборка и качество

```bash
cargo check
cargo clippy -- -D warnings
cargo build --release
./target/release/qmok [path/to/audio.mp3]
```

## Ограничения (текущая версия)

- Seek = переоткрытие файла и `skip_duration` (может лагать на длинных треках).
- Нет M3U import, CI, RAM-buffer decode.
- `error.log` / `qmok.db` только в CWD (не app data dir).
- Нет отдельного UI для blur/glow/speed (только код / будущие hotkeys).
- Core thread обязателен: rodio `OutputStream` не переносить в GUI.

## Планируемое (вне v0.1)

- Импорт M3U в SQLite
- Быстрый seek (буфер в core)
- GitHub Actions
- App data directory для db/log
- CI и тесты

## Документация

| Документ | Аудитория |
|----------|-----------|
| [README.md](README.md) | Пользователь / быстрый старт |
| [PROFILE.md](PROFILE.md) | Обзор проекта (этот файл) |
| [AGENTS.md](AGENTS.md) | AI-агенты и контрибьюторы |

## Контакты и метаданные

- **Edition:** 2021  
- **Binary:** `qmok`  
- **Default window:** 960×540, resizable  
- **VSync:** AutoVsync  
