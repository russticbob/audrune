//! Local-first album artwork resolution.
use image::{DynamicImage, ImageReader, Limits};
use lofty::{file::TaggedFileExt, picture::PictureType, probe::Probe};
use std::{fs, io::Cursor, path::Path};

const MAX_BYTES: u64 = 20 * 1024 * 1024;

fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    Some(reader.decode().ok()?.thumbnail(1024, 1024))
}

pub fn load_file(path: &Path) -> Option<DynamicImage> {
    if fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    decode(&fs::read(path).ok()?)
}

pub fn resolve(path: &Path) -> Option<DynamicImage> {
    if let Ok(tagged) = Probe::open(path).and_then(|p| p.read()) {
        for tag in tagged.tags() {
            for picture in tag
                .pictures()
                .iter()
                .filter(|p| p.pic_type() == PictureType::CoverFront)
                .chain(tag.pictures().iter())
            {
                if let Some(image) = decode(picture.data()) {
                    return Some(image);
                }
            }
        }
    }
    let entries: Vec<_> = fs::read_dir(path.parent()?).ok()?.flatten().collect();
    for stem in ["cover", "folder", "front", "album", "albumart"] {
        for ext in ["jpg", "jpeg", "png", "webp"] {
            let name = format!("{stem}.{ext}");
            for entry in &entries {
                if entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&name)
                {
                    if let Some(image) = load_file(&entry.path()) {
                        return Some(image);
                    }
                }
            }
        }
    }
    None
}

/// Bundled artwork is available even when installed as a standalone binary.
pub fn fallback() -> Option<DynamicImage> {
    decode(include_bytes!("../assets/artwork/fallback.png"))
}

pub fn demo_cover() -> Option<DynamicImage> {
    decode(include_bytes!("../assets/demo/cover.png"))
}
