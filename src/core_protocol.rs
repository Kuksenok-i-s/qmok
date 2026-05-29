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
    /// Пересканировать альбомы/плейлисты по `library_root` (новые папки, лайки).
    RefreshLibraryAlbums,
    /// Переключить album-очередь на папку альбома.
    SetActiveAlbum(PathBuf),
    /// Добавить/удалить текущий трек в плейлист Liked.
    ToggleTrackLike,
    /// Загрузить папку и начать воспроизведение (torrent complete).
    LoadFolderPlay(PathBuf),
    /// Persist torrent UI unlock (easter egg).
    SetTorrentUnlocked(bool),
    /// Persist custom torrent download directory.
    SetTorrentDownloadDir(PathBuf),
    Shutdown,
}

/// Плейлист из таблицы `playlists`.
#[derive(Debug, Clone)]
pub struct PlaylistInfo {
    pub id: i64,
    pub name: String,
}

/// Альбом (подпапка library root) для меню в режиме Album.
#[derive(Debug, Clone)]
pub struct AlbumInfo {
    pub folder_path: String,
    pub name: String,
    /// Есть хотя бы один лайкнутый трек в этом альбоме.
    pub has_liked: bool,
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
    /// Заголовок из тегов трека (fallback на UI — имя файла).
    pub track_title: Option<String>,
    /// Исполнитель из тегов трека.
    pub track_artist: Option<String>,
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
    /// Альбомы (подпапки `library_root`), лайкнутые — первыми.
    pub library_albums: Vec<AlbumInfo>,
    /// Папка активного альбома (ключ album-очереди).
    pub active_album_folder: Option<String>,
    /// Корневая папка последнего `LoadFolder` (для импорта подпапок).
    pub library_root: Option<String>,
    pub volume: f32,
    /// BPM из тегов трека или [`crate::track_meta::DEFAULT_BPM`].
    pub bpm: f32,
    /// Полный путь к текущему треку (для обложки рядом с файлом).
    pub track_path: Option<String>,
    /// Текущий трек в плейлисте Liked.
    pub track_liked: bool,
    /// Torrent UI разблокирован (7× Repeat).
    pub torrent_unlocked: bool,
    /// Кастомная папка загрузок torrent.
    pub torrent_download_dir: Option<String>,
}

impl Default for StateSnapshot {
    fn default() -> Self {
        Self {
            track_name: String::from("no track"),
            track_title: None,
            track_artist: None,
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
            library_albums: Vec::new(),
            active_album_folder: None,
            library_root: None,
            volume: 0.85,
            bpm: crate::track_meta::DEFAULT_BPM,
            track_path: None,
            track_liked: false,
            torrent_unlocked: false,
            torrent_download_dir: None,
        }
    }
}
