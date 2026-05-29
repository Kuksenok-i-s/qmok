use std::path::{Path, PathBuf};

use egui::{ColorImage, Context, TextureHandle, TextureOptions};

pub const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp"];
const SHARED_NAMES: &[&str] = &[
    "cover", "folder", "front", "album", "artwork", "art", "thumb",
];

/// Ищет обложку рядом с аудиофайлом: `{stem}.jpg`, `cover.jpg` и т.п.
pub fn find_cover_for_track(track_path: &Path) -> Option<PathBuf> {
    let dir = track_path.parent()?;
    let stem = track_path.file_stem()?.to_string_lossy();

    for ext in IMAGE_EXTS {
        let candidate = dir.join(format!("{stem}.{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    for name in SHARED_NAMES {
        for ext in IMAGE_EXTS {
            let candidate = dir.join(format!("{name}.{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

/// Кэш текстуры обложки для текущего трека.
pub struct CoverArtCache {
    loaded_for: Option<String>,
    texture: Option<TextureHandle>,
}

impl CoverArtCache {
    pub fn new() -> Self {
        Self {
            loaded_for: None,
            texture: None,
        }
    }

    pub fn texture(&mut self, ctx: &Context, track_path: Option<&str>) -> Option<&TextureHandle> {
        let path_str = track_path?;
        if self.loaded_for.as_deref() != Some(path_str) {
            self.loaded_for = Some(path_str.to_string());
            self.texture = None;

            let track = PathBuf::from(path_str);
            if let Some(cover_path) = find_cover_for_track(&track) {
                self.texture = load_texture(ctx, &cover_path);
            }
        }
        self.texture.as_ref()
    }
}

fn load_texture(ctx: &Context, path: &Path) -> Option<TextureHandle> {
    let image = image::open(path).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    let color_image = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
    Some(ctx.load_texture(
        format!("cover:{}", path.to_string_lossy()),
        color_image,
        TextureOptions::LINEAR,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_same_stem_cover() {
        let dir = tempfile::tempdir().unwrap();
        let track = dir.path().join("song.flac");
        fs::write(&track, b"").unwrap();
        fs::write(dir.path().join("song.jpg"), b"fake").unwrap();

        assert_eq!(
            find_cover_for_track(&track),
            Some(dir.path().join("song.jpg"))
        );
    }

    #[test]
    fn finds_shared_cover_name() {
        let dir = tempfile::tempdir().unwrap();
        let track = dir.path().join("01-track.mp3");
        fs::write(&track, b"").unwrap();
        fs::write(dir.path().join("cover.png"), b"fake").unwrap();

        assert_eq!(
            find_cover_for_track(&track),
            Some(dir.path().join("cover.png"))
        );
    }
}
