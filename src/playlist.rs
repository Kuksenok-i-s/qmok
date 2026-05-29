use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::{params, Connection};

use crate::core_protocol::{AlbumInfo, NavMode};

pub const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "wav", "ogg", "aac", "m4a"];
pub const LIKED_PLAYLIST_NAME: &str = "Liked";

const DB_FILE: &str = "qmok.db";

/// Плейлист, собранный из одной поддиректории (rglob внутри неё).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubdirPlaylist {
    pub name: String,
    pub dir: PathBuf,
    pub tracks: Vec<PathBuf>,
}

/// SQLite: треки, плейлисты, album/playlist-очереди и app_state.
pub struct PlaylistDb {
    conn: Connection,
    /// Текущая папка album-очереди (ключ в `album_queue_items`).
    album_folder: Option<PathBuf>,
    /// Кэш album-очереди (загружается из БД или после сканирования).
    album_queue: Vec<PathBuf>,
    /// Кэш playlist-очереди (из `playlist_items`).
    playlist_queue: Vec<PathBuf>,
    queue_index: usize,
    nav_mode: NavMode,
    active_playlist_id: i64,
    /// Кэш списка альбомов (`scan_subdir_playlists` + лайки).
    library_albums_cache: Option<Vec<AlbumInfo>>,
}

impl PlaylistDb {
    pub fn open() -> Result<Self> {
        let conn = Connection::open(DB_FILE).context("Failed to open qmok.db")?;
        let db = Self {
            conn,
            album_folder: None,
            album_queue: Vec::new(),
            playlist_queue: Vec::new(),
            queue_index: 0,
            nav_mode: NavMode::Album,
            active_playlist_id: 1,
            library_albums_cache: None,
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS tracks (
                path TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                duration REAL NOT NULL DEFAULT 0,
                mtime INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS playlists (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS playlist_items (
                playlist_id INTEGER NOT NULL,
                track_path TEXT NOT NULL,
                sort_order INTEGER NOT NULL,
                PRIMARY KEY (playlist_id, sort_order)
            );
            CREATE TABLE IF NOT EXISTS album_queue_items (
                folder_path TEXT NOT NULL,
                sort_order INTEGER NOT NULL,
                track_path TEXT NOT NULL,
                PRIMARY KEY (folder_path, sort_order)
            );
            CREATE TABLE IF NOT EXISTS app_state (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            ",
        )?;
        self.ensure_default_playlist()?;
        Ok(())
    }

    fn ensure_default_playlist(&self) -> Result<()> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM playlists", [], |row| row.get(0))?;
        if count == 0 {
            self.conn
                .execute("INSERT INTO playlists (id, name) VALUES (1, 'default')", [])?;
        }
        Ok(())
    }

    pub fn nav_mode(&self) -> NavMode {
        self.nav_mode
    }

    pub fn set_nav_mode(&mut self, mode: NavMode) -> Result<()> {
        self.nav_mode = mode;
        self.set_state("nav_mode", mode_label(mode))?;
        Ok(())
    }

    pub fn queue_index(&self) -> usize {
        self.queue_index
    }

    pub fn active_queue_len(&self) -> usize {
        self.active_queue().len()
    }

    /// Список активной очереди для GUI: (index, display title).
    pub fn active_queue_entries(&self) -> Vec<(usize, String)> {
        self.active_queue()
            .iter()
            .enumerate()
            .map(|(index, path)| {
                let title = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("track")
                    .to_string();
                (index, title)
            })
            .collect()
    }

    /// Переходит к треку по индексу в активной очереди.
    pub fn jump_to_index(&mut self, index: usize) -> Option<PathBuf> {
        if index >= self.active_queue().len() {
            return None;
        }
        self.queue_index = index;
        self.current_path()
    }

    pub fn active_playlist_id(&self) -> i64 {
        self.active_playlist_id
    }

    /// Все плейлисты из БД.
    pub fn list_playlists(&self) -> Result<Vec<(i64, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name FROM playlists ORDER BY id ASC")?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Переключает активный плейлист и перезагружает playlist-очередь.
    pub fn set_active_playlist(&mut self, id: i64) -> Result<()> {
        let exists: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM playlists WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )?;
        if exists == 0 {
            anyhow::bail!("Playlist {id} not found");
        }

        self.active_playlist_id = id;
        self.set_state("playlist_id", &id.to_string())?;
        self.load_playlist_queue_from_db()?;
        self.queue_index = 0;
        Ok(())
    }

    fn active_queue(&self) -> &[PathBuf] {
        match self.effective_nav_mode() {
            NavMode::Album => &self.album_queue,
            NavMode::Playlist => {
                if self.playlist_queue.is_empty() {
                    &self.album_queue
                } else {
                    &self.playlist_queue
                }
            }
        }
    }

    fn effective_nav_mode(&self) -> NavMode {
        if self.nav_mode == NavMode::Playlist && self.playlist_queue.is_empty() {
            NavMode::Album
        } else {
            self.nav_mode
        }
    }

    /// Рекурсивно собирает поддерживаемые аудиофайлы в `dir` (аналог rglob `**/*.{ext}`).
    pub fn scan_audio_files(dir: &Path) -> Result<Vec<PathBuf>> {
        let mut files = Vec::new();
        collect_audio_files_recursive(dir, &mut files)?;
        files.sort();
        Ok(files)
    }

    /// Группирует аудио по **непосредственным** подпапкам root; файлы в root — отдельный плейлист.
    pub fn scan_subdir_playlists(root: &Path) -> Result<Vec<SubdirPlaylist>> {
        if !root.is_dir() {
            anyhow::bail!("Not a directory: {}", root.display());
        }

        let mut playlists = Vec::new();

        let mut root_files = Vec::new();
        for entry in fs::read_dir(root)
            .with_context(|| format!("Failed to read directory {}", root.display()))?
        {
            let entry = entry?;
            let path = entry.path();
            if path.is_file() && is_audio_file(&path) {
                root_files.push(path);
            }
        }
        root_files.sort();
        if !root_files.is_empty() {
            playlists.push(SubdirPlaylist {
                name: playlist_name_for_root(root),
                dir: root.to_path_buf(),
                tracks: root_files,
            });
        }

        let mut subdirs: Vec<PathBuf> = fs::read_dir(root)
            .with_context(|| format!("Failed to read directory {}", root.display()))?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| path.is_dir())
            .collect();
        subdirs.sort();

        for subdir in subdirs {
            let mut tracks = Vec::new();
            collect_audio_files_recursive(&subdir, &mut tracks)?;
            tracks.sort();
            if tracks.is_empty() {
                continue;
            }
            playlists.push(SubdirPlaylist {
                name: subdir
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("folder")
                    .to_string(),
                dir: subdir,
                tracks,
            });
        }

        playlists.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(playlists)
    }

    /// Создаёт/обновляет плейлисты в БД — по одному на каждую подпапку с аудио.
    pub fn build_playlists_from_subdirs(&mut self, root: &Path) -> Result<usize> {
        let subdirs = Self::scan_subdir_playlists(root)?;
        if subdirs.is_empty() {
            return Ok(0);
        }

        let tx = self.conn.unchecked_transaction()?;
        let mut first_id = None;

        for playlist in &subdirs {
            let id = upsert_playlist(&tx, &playlist.name)?;
            replace_playlist_items(&tx, id, &playlist.tracks)?;
            if first_id.is_none() {
                first_id = Some(id);
            }
        }
        tx.commit()?;

        if let Some(id) = first_id {
            self.active_playlist_id = id;
            self.set_state("playlist_id", &id.to_string())?;
            self.load_playlist_queue_from_db()?;
            self.queue_index = 0;
        }

        self.invalidate_library_albums();
        Ok(subdirs.len())
    }

    pub fn library_root(&self) -> Option<PathBuf> {
        self.get_state("library_root")
            .ok()
            .flatten()
            .map(PathBuf::from)
    }

    pub fn album_folder(&self) -> Option<&PathBuf> {
        self.album_folder.as_ref()
    }

    pub fn invalidate_library_albums(&mut self) {
        self.library_albums_cache = None;
    }

    /// Список альбомов library root; лайкнутые альбомы — в начале.
    pub fn library_albums(&mut self) -> Result<Vec<AlbumInfo>> {
        if let Some(cache) = &self.library_albums_cache {
            return Ok(cache.clone());
        }

        let Some(root) = self.library_root() else {
            return Ok(Vec::new());
        };

        let liked_paths = self.liked_track_paths()?;
        let subdirs = Self::scan_subdir_playlists(&root)?;
        let mut albums: Vec<AlbumInfo> = subdirs
            .into_iter()
            .map(|playlist| {
                let dir_key = playlist.dir.to_string_lossy();
                let has_liked = liked_paths.iter().any(|liked| {
                    liked.starts_with(dir_key.as_ref())
                        || playlist.tracks.iter().any(|track| {
                            track.to_string_lossy().as_ref() == liked.as_str()
                        })
                });
                AlbumInfo {
                    folder_path: playlist.dir.to_string_lossy().into_owned(),
                    name: playlist.name,
                    has_liked,
                }
            })
            .collect();

        albums.sort_by(|a, b| {
            match (a.has_liked, b.has_liked) {
                (true, false) => std::cmp::Ordering::Less,
                (false, true) => std::cmp::Ordering::Greater,
                _ => a.name.cmp(&b.name),
            }
        });

        self.library_albums_cache = Some(albums.clone());
        Ok(albums)
    }

    /// Переключает album-очередь на папку альбома; возвращает первый трек.
    pub fn activate_album_folder(&mut self, folder: &Path) -> Result<Option<PathBuf>> {
        let mut files = Vec::new();
        collect_audio_files_recursive(folder, &mut files)?;
        files.sort();
        if files.is_empty() {
            anyhow::bail!("No audio in album {}", folder.display());
        }
        self.set_album_queue(folder, files, None)?;
        self.invalidate_library_albums();
        Ok(self.current_path())
    }

    fn liked_track_paths(&self) -> Result<Vec<String>> {
        let Some(liked_id) = self.liked_playlist_id()? else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare(
            "SELECT track_path FROM playlist_items WHERE playlist_id = ?1 ORDER BY sort_order ASC",
        )?;
        let paths = stmt
            .query_map(params![liked_id], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(paths)
    }

    fn set_library_root(&self, root: &Path) -> Result<()> {
        self.set_state("library_root", &root.to_string_lossy())
    }

    /// Строит album-очередь из всех поддерживаемых файлов в `dir` (рекурсивно) и пишет в БД.
    pub fn build_folder_queue(&mut self, dir: &Path, start_path: Option<&Path>) -> Result<()> {
        let files = Self::scan_audio_files(dir)?;
        if files.is_empty() {
            anyhow::bail!("No supported audio files in {}", dir.display());
        }
        self.set_library_root(dir)?;
        self.set_album_queue(dir, files, start_path)?;
        self.invalidate_library_albums();
        Ok(())
    }

    /// Сканирует директорию трека заново и сохраняет album-очередь в БД.
    pub fn build_album_queue(&mut self, track_path: &Path) -> Result<()> {
        let dir = track_path
            .parent()
            .context("Track has no parent directory")?;

        let mut files: Vec<PathBuf> = fs::read_dir(dir)?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| path.is_file() && is_audio_file(path))
            .collect();
        files.sort();

        self.set_album_queue(dir, files, Some(track_path))?;
        Ok(())
    }

    fn set_album_queue(
        &mut self,
        folder: &Path,
        files: Vec<PathBuf>,
        focus: Option<&Path>,
    ) -> Result<()> {
        self.persist_album_queue(folder, &files)?;
        self.album_folder = Some(folder.to_path_buf());
        self.album_queue = files;
        self.set_state("album_folder", &folder.to_string_lossy())?;
        self.queue_index = focus
            .and_then(|p| self.album_queue.iter().position(|q| q == p))
            .unwrap_or(0);
        Ok(())
    }

    fn set_queue_index_for_path(&mut self, path: &Path) {
        if let Some(idx) = self.album_queue.iter().position(|p| p == path) {
            self.queue_index = idx;
        }
    }

    fn persist_album_queue(&self, folder: &Path, paths: &[PathBuf]) -> Result<()> {
        let folder_key = folder.to_string_lossy().to_string();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM album_queue_items WHERE folder_path = ?1",
            params![folder_key],
        )?;
        for (order, path) in paths.iter().enumerate() {
            tx.execute(
                "INSERT INTO album_queue_items (folder_path, sort_order, track_path)
                 VALUES (?1, ?2, ?3)",
                params![folder_key, order as i64, path.to_string_lossy().to_string()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn try_load_album_queue_from_db(&mut self, folder: &Path) -> Result<bool> {
        let paths = self.load_album_queue_from_db(folder)?;
        if paths.is_empty() {
            return Ok(false);
        }
        self.album_folder = Some(folder.to_path_buf());
        self.album_queue = paths;
        Ok(true)
    }

    fn load_album_queue_from_db(&self, folder: &Path) -> Result<Vec<PathBuf>> {
        let folder_key = folder.to_string_lossy().to_string();
        let mut stmt = self.conn.prepare(
            "SELECT track_path FROM album_queue_items
             WHERE folder_path = ?1
             ORDER BY sort_order ASC",
        )?;
        let paths: Vec<PathBuf> = stmt
            .query_map(params![folder_key], |row| {
                let path: String = row.get(0)?;
                Ok(PathBuf::from(path))
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|p| p.is_file())
            .collect();
        Ok(paths)
    }

    fn load_playlist_queue_from_db(&mut self) -> Result<()> {
        self.playlist_queue.clear();
        let mut stmt = self.conn.prepare(
            "SELECT track_path FROM playlist_items
             WHERE playlist_id = ?1
             ORDER BY sort_order ASC",
        )?;
        let paths = stmt
            .query_map(params![self.active_playlist_id], |row| {
                let path: String = row.get(0)?;
                Ok(PathBuf::from(path))
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|p| p.is_file())
            .collect();
        self.playlist_queue = paths;
        Ok(())
    }

    pub fn load_track(&mut self, path: PathBuf, duration: f32) -> Result<()> {
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("track")
            .to_string();
        let mtime = fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        self.conn.execute(
            "INSERT INTO tracks (path, title, duration, mtime) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(path) DO UPDATE SET title=?2, duration=?3, mtime=?4",
            params![path.to_string_lossy().to_string(), title, duration, mtime],
        )?;

        self.ensure_track_in_default_playlist(&path)?;
        self.build_album_queue(&path)?;
        self.load_playlist_queue_from_db()?;

        if self.nav_mode == NavMode::Playlist && !self.playlist_queue.is_empty() {
            if let Some(idx) = self.playlist_queue.iter().position(|p| p == &path) {
                self.queue_index = idx;
            }
        }

        self.set_state("last_path", &path.to_string_lossy())?;
        Ok(())
    }

    fn ensure_track_in_default_playlist(&self, path: &Path) -> Result<()> {
        let path_str = path.to_string_lossy().to_string();
        let exists: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM playlist_items WHERE playlist_id = ?1 AND track_path = ?2",
            params![self.active_playlist_id, path_str],
            |row| row.get(0),
        )?;
        if exists == 0 {
            let max_order: i64 = self
                .conn
                .query_row(
                    "SELECT COALESCE(MAX(sort_order), -1) FROM playlist_items WHERE playlist_id = ?1",
                    params![self.active_playlist_id],
                    |row| row.get(0),
                )
                .unwrap_or(-1);
            self.conn.execute(
                "INSERT INTO playlist_items (playlist_id, track_path, sort_order)
                 VALUES (?1, ?2, ?3)",
                params![self.active_playlist_id, path_str, max_order + 1],
            )?;
        }
        Ok(())
    }

    pub fn liked_playlist_id(&self) -> Result<Option<i64>> {
        match self.conn.query_row(
            "SELECT id FROM playlists WHERE name = ?1",
            params![LIKED_PLAYLIST_NAME],
            |row| row.get(0),
        ) {
            Ok(id) => Ok(Some(id)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    fn ensure_liked_playlist(&self) -> Result<i64> {
        upsert_playlist(&self.conn, LIKED_PLAYLIST_NAME)
    }

    pub fn is_track_liked(&self, path: &Path) -> Result<bool> {
        let Some(liked_id) = self.liked_playlist_id()? else {
            return Ok(false);
        };
        let path_str = path.to_string_lossy().to_string();
        let exists: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM playlist_items WHERE playlist_id = ?1 AND track_path = ?2",
            params![liked_id, path_str],
            |row| row.get(0),
        )?;
        Ok(exists > 0)
    }

    /// Добавляет или удаляет трек из плейлиста Liked; возвращает новое состояние.
    pub fn toggle_track_like(&mut self, path: &Path) -> Result<bool> {
        let liked_id = self.ensure_liked_playlist()?;
        let path_str = path.to_string_lossy().to_string();
        let currently_liked = self.is_track_liked(path)?;

        if currently_liked {
            self.conn.execute(
                "DELETE FROM playlist_items WHERE playlist_id = ?1 AND track_path = ?2",
                params![liked_id, path_str],
            )?;
            compact_playlist_sort_order(&self.conn, liked_id)?;
        } else {
            let max_order: i64 = self
                .conn
                .query_row(
                    "SELECT COALESCE(MAX(sort_order), -1) FROM playlist_items WHERE playlist_id = ?1",
                    params![liked_id],
                    |row| row.get(0),
                )
                .unwrap_or(-1);
            self.conn.execute(
                "INSERT INTO playlist_items (playlist_id, track_path, sort_order)
                 VALUES (?1, ?2, ?3)",
                params![liked_id, path_str, max_order + 1],
            )?;
        }

        if self.active_playlist_id == liked_id {
            self.load_playlist_queue_from_db()?;
            if currently_liked {
                self.queue_index = self
                    .queue_index
                    .min(self.playlist_queue.len().saturating_sub(1));
            } else if let Some(idx) = self.playlist_queue.iter().position(|p| p == path) {
                self.queue_index = idx;
            }
        }

        self.invalidate_library_albums();
        Ok(!currently_liked)
    }

    pub fn current_path(&self) -> Option<PathBuf> {
        self.active_queue().get(self.queue_index).cloned()
    }

    pub fn next_path(&mut self) -> Option<PathBuf> {
        let len = self.active_queue().len();
        if len == 0 {
            return None;
        }
        self.queue_index = (self.queue_index + 1) % len;
        self.current_path()
    }

    pub fn prev_path(&mut self) -> Option<PathBuf> {
        let len = self.active_queue().len();
        if len == 0 {
            return None;
        }
        self.queue_index = (self.queue_index + len - 1) % len;
        self.current_path()
    }

    pub fn persist_playback(&self, position: f32, playing: bool, volume: f32) -> Result<()> {
        self.set_state("position", &position.to_string())?;
        self.set_state("playing", if playing { "1" } else { "0" })?;
        self.set_state("volume", &volume.to_string())?;
        self.set_state("queue_index", &self.queue_index.to_string())?;
        if let Some(folder) = &self.album_folder {
            self.set_state("album_folder", &folder.to_string_lossy())?;
        }
        Ok(())
    }

    pub fn restore_session(&mut self) -> Result<Option<(PathBuf, f32, f32)>> {
        let nav = self
            .get_state("nav_mode")?
            .map(|s| parse_nav_mode(&s))
            .unwrap_or(NavMode::Album);
        self.nav_mode = nav;

        if let Some(id) = self.get_state("playlist_id")? {
            if let Ok(parsed) = id.parse::<i64>() {
                self.active_playlist_id = parsed;
            }
        }

        self.load_playlist_queue_from_db()?;

        let volume = self
            .get_state("volume")?
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.85);

        let Some(path_str) = self.get_state("last_path")? else {
            return Ok(None);
        };

        let path = PathBuf::from(&path_str);
        if !path.is_file() {
            return Ok(None);
        }

        let position = self
            .get_state("position")?
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.0);

        if let Some(idx) = self.get_state("queue_index")? {
            if let Ok(parsed) = idx.parse::<usize>() {
                self.queue_index = parsed;
            }
        }

        let folder = self
            .get_state("album_folder")?
            .map(PathBuf::from)
            .or_else(|| path.parent().map(Path::to_path_buf));

        if let Some(folder) = folder {
            if !self.try_load_album_queue_from_db(&folder)? {
                self.build_album_queue(&path)?; // нет в БД — пересканировать
            } else {
                self.set_queue_index_for_path(&path);
                if self.queue_index >= self.album_queue.len() {
                    self.queue_index = 0;
                }
            }
        } else {
            self.build_album_queue(&path)?;
        }

        if self.nav_mode == NavMode::Playlist && !self.playlist_queue.is_empty() {
            if let Some(idx) = self.playlist_queue.iter().position(|p| p == &path) {
                self.queue_index = idx;
            }
        }

        Ok(Some((path, position, volume)))
    }

    fn set_state(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO app_state (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value=?2",
            params![key, value],
        )?;
        Ok(())
    }

    /// Читает значение из `app_state`.
    pub fn get_app_state(&self, key: &str) -> Result<Option<String>> {
        self.get_state(key)
    }

    /// Записывает значение в `app_state`.
    pub fn set_app_state(&self, key: &str, value: &str) -> Result<()> {
        self.set_state(key, value)
    }

    fn get_state(&self, key: &str) -> Result<Option<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT value FROM app_state WHERE key = ?1")?;
        let mut rows = stmt.query(params![key])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row.get(0)?))
        } else {
            Ok(None)
        }
    }
}

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|&e| ext.eq_ignore_ascii_case(e))
        })
}

fn collect_audio_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in
        fs::read_dir(dir).with_context(|| format!("Failed to read directory {}", dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_audio_files_recursive(&path, out)?;
        } else if path.is_file() && is_audio_file(&path) {
            out.push(path);
        }
    }
    Ok(())
}

fn playlist_name_for_root(root: &Path) -> String {
    root.file_name()
        .and_then(|name| name.to_str())
        .map(|name| format!("{name} (root)"))
        .unwrap_or_else(|| "(root)".to_string())
}

fn upsert_playlist(conn: &Connection, name: &str) -> Result<i64> {
    if let Ok(id) = conn.query_row(
        "SELECT id FROM playlists WHERE name = ?1",
        params![name],
        |row| row.get(0),
    ) {
        return Ok(id);
    }

    conn.execute("INSERT INTO playlists (name) VALUES (?1)", params![name])?;
    Ok(conn.last_insert_rowid())
}

fn compact_playlist_sort_order(conn: &Connection, playlist_id: i64) -> Result<()> {
    let mut stmt = conn.prepare(
        "SELECT track_path FROM playlist_items WHERE playlist_id = ?1 ORDER BY sort_order ASC",
    )?;
    let paths: Vec<String> = stmt
        .query_map(params![playlist_id], |row| row.get(0))?
        .collect::<Result<Vec<_>, _>>()?;

    conn.execute(
        "DELETE FROM playlist_items WHERE playlist_id = ?1",
        params![playlist_id],
    )?;
    for (order, path) in paths.iter().enumerate() {
        conn.execute(
            "INSERT INTO playlist_items (playlist_id, track_path, sort_order)
             VALUES (?1, ?2, ?3)",
            params![playlist_id, path, order as i64],
        )?;
    }
    Ok(())
}

fn replace_playlist_items(conn: &Connection, playlist_id: i64, tracks: &[PathBuf]) -> Result<()> {
    conn.execute(
        "DELETE FROM playlist_items WHERE playlist_id = ?1",
        params![playlist_id],
    )?;
    for (order, path) in tracks.iter().enumerate() {
        conn.execute(
            "INSERT INTO playlist_items (playlist_id, track_path, sort_order)
             VALUES (?1, ?2, ?3)",
            params![
                playlist_id,
                path.to_string_lossy().to_string(),
                order as i64
            ],
        )?;
    }
    Ok(())
}

fn mode_label(mode: NavMode) -> &'static str {
    match mode {
        NavMode::Album => "album",
        NavMode::Playlist => "playlist",
    }
}

fn parse_nav_mode(s: &str) -> NavMode {
    if s.eq_ignore_ascii_case("playlist") {
        NavMode::Playlist
    } else {
        NavMode::Album
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn scan_subdir_playlists_groups_by_immediate_subfolder() {
        let dir = std::env::temp_dir().join(format!("qmok_subdir_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("alpha/nested")).unwrap();
        fs::create_dir_all(dir.join("beta")).unwrap();
        fs::write(dir.join("root.mp3"), b"").unwrap();
        fs::write(dir.join("alpha/a1.flac"), b"").unwrap();
        fs::write(dir.join("alpha/nested/a2.wav"), b"").unwrap();
        fs::write(dir.join("beta/b1.ogg"), b"").unwrap();

        let playlists = PlaylistDb::scan_subdir_playlists(&dir).unwrap();
        assert_eq!(playlists.len(), 3);

        let root = playlists
            .iter()
            .find(|p| p.name.contains("(root)"))
            .unwrap();
        assert_eq!(root.tracks.len(), 1);

        let alpha = playlists.iter().find(|p| p.name == "alpha").unwrap();
        assert_eq!(alpha.tracks.len(), 2);

        let beta = playlists.iter().find(|p| p.name == "beta").unwrap();
        assert_eq!(beta.tracks.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_playlists_from_subdirs_writes_sqlite() {
        let dir = std::env::temp_dir().join(format!("qmok_pl_import_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("one")).unwrap();
        fs::create_dir_all(dir.join("two")).unwrap();
        fs::write(dir.join("one/1.mp3"), b"").unwrap();
        fs::write(dir.join("two/2.mp3"), b"").unwrap();

        let db_path = dir.join("test.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE playlists (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL);
             CREATE TABLE playlist_items (
                playlist_id INTEGER NOT NULL,
                track_path TEXT NOT NULL,
                sort_order INTEGER NOT NULL,
                PRIMARY KEY (playlist_id, sort_order)
             );
             CREATE TABLE app_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .unwrap();

        let mut db = PlaylistDb {
            conn,
            album_folder: None,
            album_queue: Vec::new(),
            playlist_queue: Vec::new(),
            queue_index: 0,
            nav_mode: NavMode::Album,
            active_playlist_id: 1,
            library_albums_cache: None,
        };

        let count = db.build_playlists_from_subdirs(&dir).unwrap();
        assert_eq!(count, 2);

        let names: Vec<String> = db
            .list_playlists()
            .unwrap()
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        assert!(names.contains(&"one".to_string()));
        assert!(names.contains(&"two".to_string()));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_audio_files_finds_supported_extensions() {
        let dir = std::env::temp_dir().join(format!("qmok_scan_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("a.mp3"), b"").unwrap();
        fs::write(dir.join("sub/b.flac"), b"").unwrap();
        fs::write(dir.join("note.txt"), b"").unwrap();

        let files = PlaylistDb::scan_audio_files(&dir).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files[0].ends_with("a.mp3"));
        assert!(files[1].ends_with("sub/b.flac"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn album_queue_roundtrip_in_database() {
        let dir = std::env::temp_dir().join(format!("qmok_db_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let a = dir.join("one.mp3");
        let b = dir.join("two.flac");
        fs::write(&a, b"").unwrap();
        fs::write(&b, b"").unwrap();

        let db_path = dir.join("test.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE album_queue_items (
                folder_path TEXT NOT NULL,
                sort_order INTEGER NOT NULL,
                track_path TEXT NOT NULL,
                PRIMARY KEY (folder_path, sort_order)
            );",
        )
        .unwrap();

        let paths = vec![a.clone(), b.clone()];
        let folder_key = dir.to_string_lossy().to_string();
        for (order, path) in paths.iter().enumerate() {
            conn.execute(
                "INSERT INTO album_queue_items (folder_path, sort_order, track_path)
                 VALUES (?1, ?2, ?3)",
                params![folder_key, order as i64, path.to_string_lossy().to_string()],
            )
            .unwrap();
        }

        let mut stmt = conn
            .prepare(
                "SELECT track_path FROM album_queue_items WHERE folder_path = ?1 ORDER BY sort_order",
            )
            .unwrap();
        let loaded: Vec<PathBuf> = stmt
            .query_map(params![folder_key], |row| {
                Ok(PathBuf::from(row.get::<_, String>(0)?))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();

        assert_eq!(loaded, paths);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn toggle_track_like_creates_liked_playlist() {
        let dir = std::env::temp_dir().join(format!("qmok_liked_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let track = dir.join("fav.mp3");
        fs::write(&track, b"").unwrap();

        let db_path = dir.join("test.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE playlists (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL);
             CREATE TABLE playlist_items (
                playlist_id INTEGER NOT NULL,
                track_path TEXT NOT NULL,
                sort_order INTEGER NOT NULL,
                PRIMARY KEY (playlist_id, sort_order)
             );
             CREATE TABLE app_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .unwrap();
        conn.execute("INSERT INTO playlists (id, name) VALUES (1, 'default')", [])
            .unwrap();

        let mut db = PlaylistDb {
            conn,
            album_folder: None,
            album_queue: Vec::new(),
            playlist_queue: Vec::new(),
            queue_index: 0,
            nav_mode: NavMode::Album,
            active_playlist_id: 1,
            library_albums_cache: None,
        };

        assert!(!db.is_track_liked(&track).unwrap());
        assert!(db.toggle_track_like(&track).unwrap());
        assert!(db.is_track_liked(&track).unwrap());

        let liked_id = db.liked_playlist_id().unwrap().unwrap();
        let names: Vec<String> = db
            .list_playlists()
            .unwrap()
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        assert!(names.contains(&LIKED_PLAYLIST_NAME.to_string()));

        assert!(!db.toggle_track_like(&track).unwrap());
        assert!(!db.is_track_liked(&track).unwrap());

        let count: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM playlist_items WHERE playlist_id = ?1",
                params![liked_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn library_albums_puts_liked_first() {
        let dir = std::env::temp_dir().join(format!("qmok_albums_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("alpha")).unwrap();
        fs::create_dir_all(dir.join("zulu")).unwrap();
        let alpha_track = dir.join("alpha/a.mp3");
        let zulu_track = dir.join("zulu/z.mp3");
        fs::write(&alpha_track, b"").unwrap();
        fs::write(&zulu_track, b"").unwrap();

        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE playlists (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL);
             CREATE TABLE playlist_items (
                playlist_id INTEGER NOT NULL,
                track_path TEXT NOT NULL,
                sort_order INTEGER NOT NULL,
                PRIMARY KEY (playlist_id, sort_order)
             );
             CREATE TABLE app_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .unwrap();
        conn.execute("INSERT INTO playlists (id, name) VALUES (1, 'default')", [])
            .unwrap();

        let mut db = PlaylistDb {
            conn,
            album_folder: None,
            album_queue: Vec::new(),
            playlist_queue: Vec::new(),
            queue_index: 0,
            nav_mode: NavMode::Album,
            active_playlist_id: 1,
            library_albums_cache: None,
        };
        db.set_library_root(&dir).unwrap();
        assert!(db.toggle_track_like(&zulu_track).unwrap());
        assert!(db.is_track_liked(&zulu_track).unwrap());

        let albums = db.library_albums().unwrap();
        assert_eq!(albums.len(), 2);
        assert!(albums[0].has_liked);
        assert_eq!(albums[0].name, "zulu");
        assert!(!albums[1].has_liked);
        assert_eq!(albums[1].name, "alpha");

        let _ = fs::remove_dir_all(&dir);
    }
}
