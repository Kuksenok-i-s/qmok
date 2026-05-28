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

/// Читает BPM из тегов файла; при ошибке или отсутствии — [`DEFAULT_BPM`].
pub fn read_bpm(path: &Path) -> f32 {
    try_read_bpm(path)
        .filter(|bpm| bpm.is_finite())
        .map(|bpm| bpm.clamp(MIN_BPM, MAX_BPM))
        .unwrap_or(DEFAULT_BPM)
}

fn try_read_bpm(path: &Path) -> Option<f32> {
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

    bpm_from_revision(probed.format.metadata().current())
}

fn bpm_from_revision(revision: Option<&MetadataRevision>) -> Option<f32> {
    let revision = revision?;
    for tag in revision.tags() {
        if tag.std_key == Some(StandardTagKey::Bpm) {
            if let Some(bpm) = parse_bpm_value(&tag.value) {
                return Some(bpm);
            }
        }
    }
    None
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
        assert_eq!(read_bpm(Path::new("/nonexistent/track.wav")), DEFAULT_BPM);
    }
}
