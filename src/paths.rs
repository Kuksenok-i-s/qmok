use std::path::{Path, PathBuf};

pub const TORRENT_DOWNLOAD_DIR_KEY: &str = "torrent_download_dir";
pub const TORRENT_UNLOCKED_KEY: &str = "torrent_unlocked";

/// Папка загрузок по умолчанию: `{Music}/qmok-downloads`.
pub fn default_download_dir() -> PathBuf {
    #[cfg(target_os = "android")]
    {
        if let Some(data) = dirs::data_dir() {
            return data.join("Music").join("qmok-downloads");
        }
    }

    dirs::audio_dir()
        .map(|dir| dir.join("qmok-downloads"))
        .or_else(|| dirs::home_dir().map(|home| home.join("Music").join("qmok-downloads")))
        .unwrap_or_else(|| PathBuf::from("qmok-downloads"))
}

/// Разрешает путь загрузки: custom из БД или default.
pub fn resolve_download_dir(custom: Option<&str>) -> PathBuf {
    custom
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_download_dir)
}

/// Подпапка для конкретного торрента: `{download_dir}/{info_hash}/`.
pub fn torrent_output_dir(base: &Path, info_hash: &str) -> PathBuf {
    base.join(info_hash)
}
