//! Local-first album artwork resolution.
use image::{DynamicImage, ImageReader, Limits};
use lofty::{file::TaggedFileExt, picture::PictureType, probe::Probe};
use std::{
    fs,
    io::Cursor,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

const USER_AGENT: &str = concat!(
    "Audrune/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/russticbob/audrune)"
);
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

pub fn load_file_from_bytes(bytes: &[u8]) -> Option<DynamicImage> {
    decode(bytes)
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
// A quoted phrase lets MusicBrainz's analyzer handle apostrophes and other
// punctuation. The word-based query remains a fallback for variant titles.
fn search_queries(artist: &str, album: &str) -> [String; 2] {
    [
        format!(
            "artist:{} AND release:{}",
            quoted(artist.trim()),
            quoted(album.trim())
        ),
        format!(
            "artist:({}) AND release:({})",
            search_terms(artist),
            search_terms(album)
        ),
    ]
}

fn busy_delay(failures: u32, retry_after: Option<u64>) -> Duration {
    let backoff = 10 * (1u64 << failures.saturating_sub(1).min(4));
    Duration::from_secs(retry_after.unwrap_or(0).max(backoff))
}

#[cfg(test)]
mod matching_tests {
    use super::*;
    #[test]
    fn exact_phrase_preserves_apostrophes() {
        let queries = search_queries("Veil Of Maya", "The Common Man's Collapse");
        assert_eq!(
            queries[0],
            r#"artist:"Veil Of Maya" AND release:"The Common Man's Collapse""#
        );
        assert!(queries[1].contains(r#""man" AND "s""#));
        assert_eq!(
            match_rank("The Common Man’s Collapse", "The Common Man's Collapse"),
            Some(1)
        );
        assert_ne!(
            search_queries("The Mars Volta", "De-Loused in the Comatorium")[0],
            search_queries("The Mars Volta", "De-Loused in the Comatorium")[1]
        );
    }

    #[test]
    fn provider_backoff_respects_retry_after_without_hammering() {
        assert_eq!(busy_delay(1, Some(1)).as_secs(), 10);
        assert_eq!(busy_delay(2, Some(1)).as_secs(), 20);
        assert_eq!(busy_delay(3, Some(60)).as_secs(), 60);
        assert_eq!(busy_delay(50, None).as_secs(), 160);
    }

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
/// A provider can defer requests without treating every album as a failure.
#[derive(Debug, Clone, Copy)]
pub enum FetchError {
    Transient,
    Deferred(Duration),
}

struct RequestGate {
    next_request: Instant,
    blocked_until: Option<Instant>,
    busy_failures: u32,
}

impl RequestGate {
    fn new() -> Self {
        Self {
            next_request: Instant::now(),
            blocked_until: None,
            busy_failures: 0,
        }
    }
}

pub struct ArtworkClient {
    agent: ureq::Agent,
    musicbrainz: Mutex<RequestGate>,
    archive: Mutex<RequestGate>,
}

impl ArtworkClient {
    pub fn new() -> Self {
        Self {
            agent: ureq::Agent::config_builder()
                .http_status_as_error(false)
                .timeout_connect(Some(Duration::from_secs(8)))
                .timeout_recv_response(Some(Duration::from_secs(20)))
                .timeout_recv_body(Some(Duration::from_secs(15)))
                .timeout_global(Some(Duration::from_secs(30)))
                .build()
                .into(),
            musicbrainz: Mutex::new(RequestGate::new()),
            archive: Mutex::new(RequestGate::new()),
        }
    }

    // Gate each provider independently. Reuse the HTTP connection pool and
    // respect request-start spacing even when two albums are being resolved.
    fn request(
        &self,
        gate: &Mutex<RequestGate>,
        provider: &str,
        send: impl FnOnce(&ureq::Agent) -> Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<ureq::http::Response<ureq::Body>, FetchError> {
        let mut gate = gate.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if let Some(until) = gate.blocked_until {
            if until > now {
                return Err(FetchError::Deferred(until.duration_since(now)));
            }
            gate.blocked_until = None;
        }
        std::thread::sleep(gate.next_request.saturating_duration_since(now));
        if !online_enabled() {
            return Err(FetchError::Deferred(Duration::ZERO));
        }
        let started = Instant::now();
        gate.next_request = started + Duration::from_millis(1100);
        let response = send(&self.agent).map_err(|e| {
            diagnostic(&format!(
                "{provider} request failed after {:.2}s: {}",
                started.elapsed().as_secs_f64(),
                error_kind(&e)
            ));
            FetchError::Transient
        })?;
        let status = response.status().as_u16();
        diagnostic(&format!(
            "{provider} HTTP {status} after {:.2}s",
            started.elapsed().as_secs_f64()
        ));
        if status == 429 || status == 503 {
            gate.busy_failures = gate.busy_failures.saturating_add(1);
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|seconds| {
                    Instant::now()
                        .checked_add(Duration::from_secs(*seconds))
                        .is_some()
                });
            let delay = busy_delay(gate.busy_failures, retry_after);
            gate.blocked_until = Instant::now().checked_add(delay);
            diagnostic(&format!("{provider} deferred for {}s", delay.as_secs()));
            return Err(FetchError::Deferred(delay));
        }
        if status < 500 {
            gate.busy_failures = 0;
        }
        Ok(response)
    }

    pub fn fetch(&self, artist: &str, album: &str) -> Result<Option<DynamicImage>, FetchError> {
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
        // A cached release ID can bypass MusicBrainz entirely. If its cover
        // disappears, continue with a fresh search in this same attempt.
        let cached_id = read_release_id(artist, album);
        if let Some(id) = cached_id.as_deref() {
            diagnostic("Using cached MusicBrainz release ID");
            if let Some(img) = self.fetch_cover(artist, album, id)? {
                return Ok(Some(img));
            }
            remove_release_id(artist, album);
        }
        let release_ids = self.search(artist, album)?;
        for id in release_ids {
            if cached_id.as_deref() == Some(id.as_str()) {
                continue;
            }
            if !online_enabled() {
                return Ok(None);
            }
            write_release_id(artist, album, &id);
            if let Some(img) = self.fetch_cover(artist, album, &id)? {
                return Ok(Some(img));
            }
            remove_release_id(artist, album);
        }
        diagnostic("No matching cover");
        Ok(None)
    }

    fn search(&self, artist: &str, album: &str) -> Result<Vec<String>, FetchError> {
        for (index, query) in search_queries(artist, album).iter().enumerate() {
            diagnostic(if index == 0 {
                "MusicBrainz phrase search started"
            } else {
                "MusicBrainz normalized fallback search started"
            });
            let ids = self.search_query(artist, album, query)?;
            if !ids.is_empty() {
                return Ok(ids);
            }
        }
        Ok(Vec::new())
    }

    fn search_query(
        &self,
        artist: &str,
        album: &str,
        query: &str,
    ) -> Result<Vec<String>, FetchError> {
        let mut response = self.request(&self.musicbrainz, "MusicBrainz", |agent| {
            agent
                .get("https://musicbrainz.org/ws/2/release/")
                .header("User-Agent", USER_AGENT)
                .query("query", query)
                .query("fmt", "json")
                .query("limit", "25")
                .call()
        })?;
        if !response.status().is_success() {
            return Err(FetchError::Transient);
        }
        let data: serde_json::Value = response
            .body_mut()
            .with_config()
            .limit(2_000_000)
            .read_json()
            .map_err(|e| {
                diagnostic(&format!("MusicBrainz body error: {}", error_kind(&e)));
                FetchError::Transient
            })?;
        let mut ranked = Vec::new();
        for release in data["releases"].as_array().ok_or(FetchError::Transient)? {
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
        let mut seen = std::collections::HashSet::new();
        let release_ids: Vec<String> = ranked
            .into_iter()
            .map(|(_, id)| id)
            .filter(|id| seen.insert(id.clone()))
            .collect();
        diagnostic(&format!("Matched {} release candidates", release_ids.len()));
        Ok(release_ids)
    }

    fn fetch_cover(
        &self,
        artist: &str,
        album: &str,
        id: &str,
    ) -> Result<Option<DynamicImage>, FetchError> {
        diagnostic("CAA front thumbnail request");
        let mut res = self.request(&self.archive, "CAA", |agent| {
            agent
                .get(format!(
                    "https://coverartarchive.org/release/{id}/front-500"
                ))
                .header("User-Agent", USER_AGENT)
                .call()
        })?;
        if res.status().as_u16() == 404 {
            return Ok(None);
        }
        if !res.status().is_success() {
            return Err(FetchError::Transient);
        }
        let bytes = res
            .body_mut()
            .with_config()
            .limit(MAX_BYTES)
            .read_to_vec()
            .map_err(|e| {
                diagnostic(&format!("CAA body error: {}", error_kind(&e)));
                FetchError::Transient
            })?;
        let Some(img) = decode(&bytes) else {
            diagnostic("CAA image could not be decoded");
            return Ok(None);
        };
        if !online_enabled() {
            return Ok(None);
        }
        if let Some(p) = cache_path(artist, album) {
            if fs::create_dir_all(p.parent().ok_or(FetchError::Transient)?).is_ok() {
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
        Ok(Some(img))
    }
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
