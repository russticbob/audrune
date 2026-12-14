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
fn release_id_path(artist: &str, album: &str) -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| std::path::PathBuf::from(p).join(".cache")))?;
    use sha2::{Digest, Sha256};
    let key =
        serde_json::to_vec(&(artist.trim().to_lowercase(), album.trim().to_lowercase())).ok()?;
    let hash = Sha256::digest(key)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    Some(
        base.join("audrune/musicbrainz-ids")
            .join(format!("{hash}.txt")),
    )
}
fn read_release_id(artist: &str, album: &str) -> Option<String> {
    let id = fs::read_to_string(release_id_path(artist, album)?).ok()?;
    let id = id.trim();
    (id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
        .then(|| id.to_string())
}
fn write_release_id(artist: &str, album: &str, id: &str) {
    if let Some(path) = release_id_path(artist, album) {
        if let Some(parent) = path.parent() {
            if fs::create_dir_all(parent).is_ok() {
                let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
                if fs::write(&tmp, id).is_ok() {
                    let _ = fs::rename(tmp, path);
                }
            }
        }
    }
}
fn remove_release_id(artist: &str, album: &str) {
    if let Some(path) = release_id_path(artist, album) {
        let _ = fs::remove_file(path);
    }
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
    let demo = track.file_name().is_some_and(|n| n == "audrune-demo.flac");
    let image = resolve(track)
        .or_else(|| {
            if demo {
                demo_cover()
            } else {
                cached(artist, album)
            }
        })
        .or_else(fallback)?;
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    let bytes = bytes.into_inner();
    let id = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let target = base.join("audrune/mpris-artwork").join(format!("{id}.png"));
    if !target.is_file() {
        fs::create_dir_all(target.parent()?).ok()?;
        let tmp = target.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, bytes).ok()?;
        fs::rename(&tmp, &target).ok()?;
    }
    url::Url::from_file_path(target).ok().map(|u| u.to_string())
}
fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}
// Preserve letters and numbers while treating punctuation as word separators.
fn normalized(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn match_rank(actual: &str, expected: &str) -> Option<u8> {
    if actual.trim().eq_ignore_ascii_case(expected.trim()) {
        return Some(0);
    }
    let a = normalized(actual);
    let b = normalized(expected);
    (!a.is_empty() && a == b).then_some(1)
}
fn search_terms(s: &str) -> String {
    normalized(s)
        .split_whitespace()
        .map(quoted)
        .collect::<Vec<_>>()
        .join(" AND ")
}
#[cfg(test)]
mod matching_tests {
    use super::*;
    #[test]
    fn punctuation_variants_match() {
        assert_eq!(
            match_rank("De–Loused in the Comatorium", "De-Loused in the Comatorium"),
            Some(1)
        );
        assert_eq!(match_rank("THE MARS VOLTA", "The Mars Volta"), Some(0));
        assert_eq!(
            match_rank("Frances the Mute", "De-Loused in the Comatorium"),
            None
        );
        assert_eq!(match_rank("Mars Volta Tribute", "The Mars Volta"), None);
    }
}
/// Opt-in diagnostics to stderr; never record artist names or file paths.
pub fn diagnostic(message: &str) {
    if std::env::var_os("AUDRUNE_ART_DEBUG").as_deref() == Some(std::ffi::OsStr::new("1")) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        eprintln!("[artwork {}] {}", now.as_secs(), message);
    }
}
fn error_kind(e: &ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(code) => format!("HTTP {code}"),
        ureq::Error::Timeout(_) => "timeout".into(),
        _ => "transport or protocol error".into(),
    }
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
    let mut release_ids = Vec::<String>::new();
    if let Some(id) = read_release_id(artist, album) {
        diagnostic("Using cached MusicBrainz release ID");
        release_ids.push(id);
    } else {
        let query = format!(
            "artist:({}) AND release:({})",
            search_terms(artist),
            search_terms(album)
        );
        diagnostic("MusicBrainz search started");
        let mut response = agent
            .get("https://musicbrainz.org/ws/2/release/")
            .header(
                "User-Agent",
                concat!(
                    "Audrune/",
                    env!("CARGO_PKG_VERSION"),
                    " (https://github.com/russticbob/audrune)"
                ),
            )
            .query("query", &query)
            .query("fmt", "json")
            .query("limit", "25")
            .call()
            .map_err(|e| {
                diagnostic(&format!("MusicBrainz request failed: {}", error_kind(&e)));
            })?;
        diagnostic(&format!("MusicBrainz HTTP {}", response.status()));
        let data: serde_json::Value = response
            .body_mut()
            .with_config()
            .limit(2_000_000)
            .read_json()
            .map_err(|_| ())?;
        let mut ranked = Vec::new();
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
            if let (Some(title_rank), Some(artist_rank)) =
                (match_rank(title, album), match_rank(&credits, artist))
            {
                if let Some(id) = release["id"].as_str() {
                    if id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
                        ranked.push((title_rank + artist_rank, id.to_string()));
                    }
                }
            }
        }
        ranked.sort_by_key(|(rank, _)| *rank);
        release_ids.extend(ranked.into_iter().map(|(_, id)| id));
        diagnostic(&format!("Matched {} release candidates", release_ids.len()));
    }
    for id in release_ids {
        if !online_enabled() {
            return Ok(None);
        }
        write_release_id(artist, album, &id);
        diagnostic(&format!("CAA request release {id}"));
        let response = agent
            .get(format!(
                "https://coverartarchive.org/release/{id}/front-500"
            ))
            .header(
                "User-Agent",
                concat!(
                    "Audrune/",
                    env!("CARGO_PKG_VERSION"),
                    " (https://github.com/russticbob/audrune)"
                ),
            )
            .call();
        let mut res = match response {
            Ok(r) => {
                diagnostic(&format!("CAA HTTP {}", r.status()));
                r
            }
            Err(ureq::Error::StatusCode(404)) => {
                diagnostic("CAA HTTP 404");
                remove_release_id(artist, album);
                continue;
            }
            Err(e) => {
                diagnostic(&format!("CAA request failed: {}", error_kind(&e)));
                return Err(());
            }
        };
        let bytes = res
            .body_mut()
            .with_config()
            .limit(MAX_BYTES)
            .read_to_vec()
            .map_err(|_| ())?;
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
                    if fs::rename(&tmp, &p).is_ok() {
                        diagnostic("Artwork cache write succeeded");
                    }
                }
                let _ = fs::remove_file(tmp);
            }
        }
        diagnostic("Artwork retrieved");
        return Ok(Some(img));
    }
    diagnostic("No matching cover");
    Ok(None)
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
