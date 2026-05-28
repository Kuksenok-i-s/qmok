use std::path::PathBuf;

/// Режим навигации по трекам.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavMode {
    Album,
    Playlist,
}

impl NavMode {
    pub fn label(self) -> &'static str {
        match self {
            NavMode::Album => "ALBUM",
            NavMode::Playlist => "PLAYLIST",
        }
    }
}

/// Команды GUI → core.
#[derive(Debug)]
pub enum CoreCommand {
    Load(PathBuf),
    /// Рекурсивный поиск поддерживаемых файлов в папке и загрузка первого.
    LoadFolder(PathBuf),
    Play,
    Pause,
    Stop,
    Seek(f32),
    SetVolume(f32),
    Next,
    Prev,
    SetNavMode(NavMode),
    /// Перейти к треку в активной очереди по индексу.
    JumpToQueueIndex(usize),
    /// Выбрать плейлист из БД (режим PLAYLIST).
    SetActivePlaylist(i64),
    /// Пересоздать плейлисты из подпапок последней library root.
    RebuildSubdirPlaylists,
    Shutdown,
}

/// Плейлист из таблицы `playlists`.
#[derive(Debug, Clone)]
pub struct PlaylistInfo {
    pub id: i64,
    pub name: String,
}

/// Элемент активной очереди для UI.
#[derive(Debug, Clone)]
pub struct QueueEntry {
    pub title: String,
    pub index: usize,
}

/// Снимок состояния плеера для GUI (core → GUI).
#[derive(Debug, Clone)]
pub struct StateSnapshot {
    pub track_name: String,
    pub has_track: bool,
    pub position: f32,
    pub duration: f32,
    pub playing: bool,
    pub meter: f32,
    pub nav_mode: NavMode,
    pub queue_index: usize,
    pub queue_len: usize,
    pub queue: Vec<QueueEntry>,
    pub playlists: Vec<PlaylistInfo>,
    pub active_playlist_id: i64,
    /// Корневая папка последнего `LoadFolder` (для импорта подпапок).
    pub library_root: Option<String>,
    pub volume: f32,
    /// BPM из тегов трека или [`crate::track_meta::DEFAULT_BPM`].
    pub bpm: f32,
}

impl Default for StateSnapshot {
    fn default() -> Self {
        Self {
            track_name: String::from("no track"),
            has_track: false,
            position: 0.0,
            duration: 0.0,
            playing: false,
            meter: 0.0,
            nav_mode: NavMode::Album,
            queue_index: 0,
            queue_len: 0,
            queue: Vec::new(),
            playlists: Vec::new(),
            active_playlist_id: 1,
            library_root: None,
            volume: 0.85,
            bpm: crate::track_meta::DEFAULT_BPM,
        }
    }
}
