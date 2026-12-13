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

pub fn online_enabled() -> bool {
    crate::locations::config_path()
        .ok()
        .and_then(|p| fs::read_to_string(p.with_file_name("online-artwork")).ok())
        .is_some_and(|s| s.trim() == "enabled")
}
pub fn set_online(enabled: bool) -> std::io::Result<()> {
    let p = crate::locations::config_path()?.with_file_name("online-artwork");
    fs::create_dir_all(p.parent().unwrap())?;
    fs::write(p, if enabled { "enabled" } else { "disabled" })
}
fn cache_path(artist: &str, album: &str) -> Option<std::path::PathBuf> {
    use sha2::{Digest, Sha256};
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| std::path::PathBuf::from(p).join(".cache")))?;
    let key =
        serde_json::to_vec(&(artist.trim().to_lowercase(), album.trim().to_lowercase())).ok()?;
    Some(base.join("audrune/artwork").join(format!(
            "{}.png",
            Sha256::digest(key)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        )))
}
pub fn cached(artist: &str, album: &str) -> Option<DynamicImage> {
    load_file(&cache_path(artist, album)?)
}

/// Materialize artwork for desktop media integrations as a stable local file URL.
pub fn mpris_art_url(track: &Path, artist: &str, album: &str) -> Option<String> {
    use sha2::{Digest, Sha256};
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| std::path::PathBuf::from(p).join(".cache")))?;
    let key = track.to_string_lossy();
    let id = Sha256::digest(key.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let target = base.join("audrune/mpris-artwork").join(format!("{id}.png"));
    if !target.is_file() {
        let demo = track.file_name().is_some_and(|n| n == "audrune-demo.flac");
        let image = resolve(track)
            .or_else(|| cached(artist, album))
            .or_else(|| if demo { demo_cover() } else { None })
            .or_else(fallback)?;
        fs::create_dir_all(target.parent()?).ok()?;
        let tmp = target.with_extension(format!("{}.tmp", std::process::id()));
        image.save_with_format(&tmp, image::ImageFormat::Png).ok()?;
        fs::rename(&tmp, &target).ok()?;
    }
    url::Url::from_file_path(target).ok().map(|u| u.to_string())
}
fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}
pub fn fetch(artist: &str, album: &str) -> Result<Option<DynamicImage>, ()> {
    if !online_enabled()
        || artist.trim().is_empty()
        || album.trim().is_empty()
        || artist.to_lowercase().starts_with("unknown")
        || album.to_lowercase().starts_with("unknown")
    {
        return Ok(None);
    }
    if let Some(img) = cached(artist, album) {
        return Ok(Some(img));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(12)))
        .build()
        .into();
    let query = format!("artist:{} AND release:{}", quoted(artist), quoted(album));
    let mut response = {
        let mut retry = 0;
        loop {
            if !online_enabled() {
                return Ok(None);
            }
            let response = agent
                .get("https://musicbrainz.org/ws/2/release/")
                .header(
                    "User-Agent",
                    "Audrune/0.8.0 (https://github.com/russticbob/audrune)",
                )
                .query("query", &query)
                .query("fmt", "json")
                .query("limit", "10")
                .call();

            match response {
                Ok(res) => break res,
                Err(ureq::Error::StatusCode(429 | 500 | 502 | 503 | 504)) if retry < 2 => {
                    let seconds = [5, 15][retry];
                    retry += 1;
                    for _ in 0..seconds {
                        if !online_enabled() {
                            return Ok(None);
                        }
                        std::thread::sleep(std::time::Duration::from_secs(1));
                    }
                }
                Err(_) => return Err(()),
            }
        }
    };
    let data: serde_json::Value = response
        .body_mut()
        .with_config()
        .limit(2_000_000)
        .read_json()
        .map_err(|_| ())?;
    let mut service_error = false;
    for release in data["releases"].as_array().ok_or(())? {
        let title = release["title"].as_str().unwrap_or_default();
        let credits = release["artist-credit"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|v| {
                        format!(
                            "{}{}",
                            v["name"].as_str().unwrap_or_default(),
                            v["joinphrase"].as_str().unwrap_or_default()
                        )
                    })
                    .collect::<String>()
            })
            .unwrap_or_default();
        if title.trim().to_lowercase() != album.trim().to_lowercase()
            || credits.trim().to_lowercase() != artist.trim().to_lowercase()
        {
            continue;
        }
        let id = release["id"].as_str().ok_or(())?;
        if id.len() != 36
            || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
            || !online_enabled()
        {
            return Ok(None);
        }
        let response = agent
            .get(format!(
                "https://coverartarchive.org/release/{id}/front-500"
            ))
            .header(
                "User-Agent",
                "Audrune/0.8.0 (https://github.com/russticbob/audrune)",
            )
            .call();
        let mut res = match response {
            Ok(r) => r,
            Err(ureq::Error::StatusCode(404)) => continue,
            Err(_) => {
                service_error = true;
                continue;
            }
        };
        let Ok(bytes) = res.body_mut().with_config().limit(MAX_BYTES).read_to_vec() else {
            continue;
        };
        let Some(img) = decode(&bytes) else {
            continue;
        };
        if !online_enabled() {
            return Ok(None);
        }
        if let Some(p) = cache_path(artist, album) {
            if fs::create_dir_all(p.parent().ok_or(())?).is_ok() {
                let tmp = p.with_extension(format!("{}.tmp", std::process::id()));
                if img.save_with_format(&tmp, image::ImageFormat::Png).is_ok() {
                    let _ = fs::rename(&tmp, &p);
                }
                let _ = fs::remove_file(tmp);
            }
        }
        return Ok(Some(img));
    }
    if service_error { Err(()) } else { Ok(None) }
}

pub fn clear_cache() -> std::io::Result<usize> {
    let path = cache_path("", "").ok_or_else(|| std::io::Error::other("No cache directory"))?;
    let entries = match fs::read_dir(path.parent().unwrap()) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    let mut count = 0;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        if name
            .to_string_lossy()
            .strip_suffix(".png")
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            && entry.file_type()?.is_file()
        {
            fs::remove_file(entry.path())?;
            count += 1;
        }
    }
    Ok(count)
}
