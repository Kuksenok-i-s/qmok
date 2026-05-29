use std::fs::File;
use std::path::Path;

use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, MetadataRevision, StandardTagKey, Value};
use symphonia::core::probe::Hint;

/// BPM по умолчанию, если тег отсутствует или невалиден.
pub const DEFAULT_BPM: f32 = 120.0;

const MIN_BPM: f32 = 40.0;
const MAX_BPM: f32 = 220.0;

/// Метаданные трека из тегов: для UI (title/artist) и визуала (bpm).
#[derive(Debug, Clone)]
pub struct TrackMeta {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub bpm: f32,
}

impl Default for TrackMeta {
    fn default() -> Self {
        Self {
            title: None,
            artist: None,
            bpm: DEFAULT_BPM,
        }
    }
}

/// Читает title/artist/BPM одним проходом; при ошибке — значения по умолчанию.
pub fn read_meta(path: &Path) -> TrackMeta {
    try_read_meta(path).unwrap_or_default()
}

fn try_read_meta(path: &Path) -> Option<TrackMeta> {
    let src = File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(src), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let mut probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .ok()?;

    let mut meta = TrackMeta::default();
    if let Some(revision) = probed.format.metadata().current() {
        apply_revision(revision, &mut meta);
    }
    Some(meta)
}

fn apply_revision(revision: &MetadataRevision, meta: &mut TrackMeta) {
    for tag in revision.tags() {
        match tag.std_key {
            Some(StandardTagKey::TrackTitle) if meta.title.is_none() => {
                meta.title = string_value(&tag.value);
            }
            Some(StandardTagKey::Artist) if meta.artist.is_none() => {
                meta.artist = string_value(&tag.value);
            }
            Some(StandardTagKey::AlbumArtist) if meta.artist.is_none() => {
                meta.artist = string_value(&tag.value);
            }
            Some(StandardTagKey::Bpm) => {
                if let Some(bpm) = parse_bpm_value(&tag.value)
                    .filter(|bpm| bpm.is_finite())
                    .map(|bpm| bpm.clamp(MIN_BPM, MAX_BPM))
                {
                    meta.bpm = bpm;
                }
            }
            _ => {}
        }
    }
}

fn string_value(value: &Value) -> Option<String> {
    let text = match value {
        Value::String(s) => s.trim().to_string(),
        Value::UnsignedInt(v) => v.to_string(),
        Value::SignedInt(v) => v.to_string(),
        Value::Float(v) => v.to_string(),
        _ => return None,
    };
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn parse_bpm_value(value: &Value) -> Option<f32> {
    match value {
        Value::Float(v) => Some(*v as f32),
        Value::UnsignedInt(v) => Some(*v as f32),
        Value::SignedInt(v) => Some(*v as f32),
        Value::String(s) => {
            let num: String = s
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            num.parse().ok()
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_bpm_string_variants() {
        assert_eq!(
            parse_bpm_value(&Value::String(String::from("128 BPM"))),
            Some(128.0)
        );
        assert_eq!(
            parse_bpm_value(&Value::String(String::from("90.5"))),
            Some(90.5)
        );
    }

    #[test]
    fn default_when_missing() {
        let meta = read_meta(Path::new("/nonexistent/track.wav"));
        assert_eq!(meta.bpm, DEFAULT_BPM);
        assert!(meta.title.is_none());
        assert!(meta.artist.is_none());
    }
}
