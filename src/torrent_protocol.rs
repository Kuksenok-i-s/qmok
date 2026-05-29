use std::path::PathBuf;
use std::sync::Arc;

/// Команды GUI → torrent thread.
#[derive(Debug)]
pub enum TorrentCommand {
    AddMagnet {
        magnet: String,
        overwrite: bool,
    },
    AddTorrentFile {
        path: PathBuf,
        overwrite: bool,
    },
    SetDownloadDir(PathBuf),
    Pause {
        info_hash: String,
    },
    /// Возобновить приостановленную активную загрузку.
    Resume {
        info_hash: String,
    },
    Remove {
        info_hash: String,
    },
    /// Проверить целостность файлов по сохранённому `.torrent`.
    VerifyHistory {
        info_hash: String,
    },
    /// Вернуть торрент из истории в активные загрузки.
    ResumeHistory {
        info_hash: String,
    },
    Shutdown,
}

/// Состояние одной загрузки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TorrentState {
    /// Magnet / metadata: подключение к трекерам и DHT.
    Connecting(String),
    Downloading,
    Paused,
    Seeding,
    RatioReached,
    Complete,
    Error(String),
}

impl TorrentState {
    pub fn label(&self) -> &str {
        match self {
            TorrentState::Connecting(_) => "connecting",
            TorrentState::Downloading => "downloading",
            TorrentState::Paused => "paused",
            TorrentState::Seeding => "seeding",
            TorrentState::RatioReached => "ratio reached",
            TorrentState::Complete => "complete",
            TorrentState::Error(_) => "error",
        }
    }

    pub fn is_connecting(&self) -> bool {
        matches!(self, TorrentState::Connecting(_))
    }

    pub fn connect_stage(&self) -> Option<&str> {
        match self {
            TorrentState::Connecting(stage) => Some(stage.as_str()),
            _ => None,
        }
    }

    pub fn error_message(&self) -> Option<&str> {
        match self {
            TorrentState::Error(message) => Some(message.as_str()),
            _ => None,
        }
    }
}

/// Результат проверки файлов в истории.
#[derive(Debug, Clone, PartialEq)]
pub enum TorrentVerifyStatus {
    Unknown,
    Verifying { progress: f32 },
    Ok,
    Failed(String),
}

impl TorrentVerifyStatus {
    pub fn label(&self) -> &str {
        match self {
            TorrentVerifyStatus::Unknown => "not verified",
            TorrentVerifyStatus::Verifying { .. } => "verifying…",
            TorrentVerifyStatus::Ok => "verified ok",
            TorrentVerifyStatus::Failed(_) => "verify failed",
        }
    }
}

/// Запись в списке ранее запускавшихся торрентов.
#[derive(Debug, Clone)]
pub struct TorrentHistoryEntry {
    pub info_hash: String,
    pub name: String,
    pub output_dir: PathBuf,
    pub files: Arc<[TorrentFileEntry]>,
    pub total_bytes: u64,
    #[allow(dead_code)]
    pub added_at: u64,
    pub last_verified_at: Option<u64>,
    pub verify_status: TorrentVerifyStatus,
    /// Есть сохранённый `.torrent` для verify/resume.
    pub has_metadata: bool,
}

impl TorrentHistoryEntry {
    pub fn audio_file_count(&self) -> usize {
        self.files
            .iter()
            .filter(|f| f.kind == TorrentFileKind::Audio)
            .count()
    }
}

/// Тип скачиваемого media-файла.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TorrentFileKind {
    Audio,
    Image,
}

impl TorrentFileKind {
    pub fn label(&self) -> &'static str {
        match self {
            TorrentFileKind::Audio => "audio",
            TorrentFileKind::Image => "cover",
        }
    }

    pub fn from_label(s: &str) -> Option<Self> {
        match s {
            "audio" => Some(TorrentFileKind::Audio),
            "cover" | "image" => Some(TorrentFileKind::Image),
            _ => None,
        }
    }
}

/// Один скачиваемый файл (audio или обложка).
#[derive(Debug, Clone)]
pub struct TorrentFileEntry {
    pub name: String,
    pub size_bytes: u64,
    pub kind: TorrentFileKind,
}

/// Элемент списка загрузок для UI.
#[derive(Debug, Clone)]
pub struct TorrentEntry {
    pub name: String,
    pub info_hash: String,
    pub progress: f32,
    pub state: TorrentState,
    pub download_speed: u64,
    pub upload_speed: u64,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub uploaded_bytes: u64,
    pub files: Arc<[TorrentFileEntry]>,
    pub eta_label: Option<String>,
    pub output_dir: PathBuf,
}

impl TorrentEntry {
    pub fn audio_file_count(&self) -> usize {
        self.files
            .iter()
            .filter(|f| f.kind == TorrentFileKind::Audio)
            .count()
    }

    pub fn image_file_count(&self) -> usize {
        self.files
            .iter()
            .filter(|f| f.kind == TorrentFileKind::Image)
            .count()
    }
}

/// Снимок torrent thread → GUI.
#[derive(Debug, Clone, Default)]
pub struct TorrentSnapshot {
    pub download_dir: PathBuf,
    pub entries: Vec<TorrentEntry>,
    pub history: Vec<TorrentHistoryEntry>,
}
