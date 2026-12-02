use lofty::{file::TaggedFileExt, prelude::Accessor, probe::Probe};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
const LIMIT: u64 = 8 * 1024 * 1024 * 1024;
pub fn audio(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "mp3" | "flac" | "ogg" | "m4a" | "opus" | "wav"
        )
    })
}
fn zip_has_audio(path: &Path) -> io::Result<bool> {
    let mut archive = zip::ZipArchive::new(File::open(path)?)?;
    if archive.len() > 10000 {
        return Ok(false);
    }
    let mut found = false;
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        let Some(name) = entry.enclosed_name() else {
            return Ok(false);
        };
        if entry.is_file()
            && !entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000)
            && audio(&name)
        {
            found = true;
        }
    }
    Ok(found)
}
pub fn candidates(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = vec![];
    for e in fs::read_dir(dir)? {
        let e = e?;
        let p = e.path();
        if e.file_type()?.is_file()
            && (audio(&p) || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")))
        {
            if e.metadata()?
                .modified()?
                .elapsed()
                .unwrap_or_default()
                .as_secs()
                >= 30
            {
                if audio(&p) || zip_has_audio(&p).unwrap_or(false) {
                    paths.push(p);
                }
            }
        }
    }
    paths.sort();
    Ok(paths)
}
fn safe_component(value: &str) -> String {
    let clean: String = value
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_matches('.').trim();
    if clean.is_empty() {
        "Unknown".into()
    } else {
        clean.chars().take(60).collect()
    }
}
// Compare decoded samples, not container metadata. Unsupported audio is never assumed identical.
fn same_audio(data: &[u8], path: &Path) -> bool {
    use rodio::{Decoder, Source};
    let Ok(file) = File::open(path) else {
        return false;
    };
    let Ok(mut a) = Decoder::new(std::io::Cursor::new(data.to_vec())) else {
        return false;
    };
    let Ok(mut b) = Decoder::new(std::io::BufReader::new(file)) else {
        return false;
    };
    if a.channels() != b.channels() || a.sample_rate() != b.sample_rate() {
        return false;
    }
    let mut count = 0usize;
    loop {
        match (a.next(), b.next()) {
            (Some(x), Some(y)) if x.to_bits() == y.to_bits() => count += 1,
            (None, None) => return count > 0,
            _ => return false,
        }
    }
}
fn copy_unique(mut input: impl Read, root: &Path, name: &Path, size: u64) -> io::Result<bool> {
    if size > LIMIT {
        return Err(io::Error::other("File exceeds import limit"));
    }
    let mut data = Vec::new();
    // Bound individual allocations as well as archive size.
    if size > 512 * 1024 * 1024 {
        return Err(io::Error::other("Track exceeds 512 MiB"));
    }
    input.by_ref().take(size + 1).read_to_end(&mut data)?;
    if data.len() as u64 != size {
        return Err(io::Error::other("Unexpected track size"));
    }
    let tagged = Probe::new(std::io::Cursor::new(&data))
        .guess_file_type()
        .and_then(|p| p.read().map_err(io::Error::other))
        .map_err(io::Error::other)?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let artist = safe_component(
        tag.and_then(|t| t.artist())
            .as_deref()
            .unwrap_or("Unknown Artist"),
    );
    let album = safe_component(
        tag.and_then(|t| t.album())
            .as_deref()
            .unwrap_or("Unknown Album"),
    );
    let title = safe_component(tag.and_then(|t| t.title()).as_deref().unwrap_or_else(|| {
        name.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown Track")
    }));
    let ext = name
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("audio")
        .to_ascii_lowercase();
    let filename = match tag.and_then(|t| t.track()) {
        Some(n) => format!("{n:02} - {title}.{ext}"),
        None => format!("{title}.{ext}"),
    };
    let root = root.canonicalize()?;
    let mut dir = root.clone();
    for component in [artist, album] {
        dir.push(component);
        match fs::create_dir(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        if !fs::symlink_metadata(&dir)?.file_type().is_dir() {
            return Err(io::Error::other("Unsafe album directory"));
        }
    }
    // Check all regular audio files in this album, including differently named copies.
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() && audio(&entry.path()) && same_audio(&data, &entry.path())
        {
            return Ok(false);
        }
    }
    let dest = dir.join(filename);
    let stem = dest.file_stem().unwrap_or_default().to_string_lossy();
    let ext = dest.extension().unwrap_or_default().to_string_lossy();
    for n in 0..10000 {
        let p = if n == 0 {
            dest.to_path_buf()
        } else {
            dest.with_file_name(format!("{stem} ({n}).{ext}"))
        };
        match OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(&data) {
                    drop(f);
                    let _ = fs::remove_file(&p);
                    return Err(e);
                }
                return Ok(true);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if fs::symlink_metadata(&p)?.file_type().is_file()
                    && fs::metadata(&p)?.len() == size
                    && fs::read(&p)? == data
                {
                    return Ok(false);
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("Too many filename collisions"))
}
#[derive(Default)]
pub struct ImportResult {
    pub imported: usize,
    pub duplicates: usize,
    pub retained_entries: usize,
}
pub fn import(path: &Path, dest: &Path) -> io::Result<ImportResult> {
    if !dest.is_dir() {
        return Err(io::Error::other("Import destination offline"));
    }
    if audio(path) {
        let added = copy_unique(File::open(path)?, dest, path, fs::metadata(path)?.len())?;
        return Ok(ImportResult {
            imported: added as usize,
            duplicates: (!added) as usize,
            retained_entries: 0,
        });
    }
    let mut zip = zip::ZipArchive::new(File::open(path)?)?;
    if zip.len() > 10000 {
        return Err(io::Error::other("Too many archive entries"));
    }
    let mut total = 0u64;
    for i in 0..zip.len() {
        let f = zip.by_index(i)?;
        if f.enclosed_name().is_none() {
            return Err(io::Error::other("Unsafe archive path"));
        }
        if f.is_file() && audio(Path::new(f.name()?.as_ref())) {
            total = total.saturating_add(f.size());
        }
    }
    if total > LIMIT {
        return Err(io::Error::other("Archive exceeds import limit"));
    }
    let mut result = ImportResult::default();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        if !f.is_file() || !audio(Path::new(f.name()?.as_ref())) {
            if !f.is_dir() {
                result.retained_entries += 1;
            }
            continue;
        }
        if f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            result.retained_entries += 1;
            continue;
        }
        let name = f
            .enclosed_name()
            .and_then(|p| p.file_name().map(|n| n.to_owned()))
            .ok_or_else(|| io::Error::other("Invalid filename"))?;
        let size = f.size();
        if copy_unique(&mut f, dest, Path::new(&name), size)? {
            result.imported += 1;
        } else {
            result.duplicates += 1;
        }
    }
    Ok(result)
}

pub fn ignored(path: &Path) -> bool {
    let Ok(config) = crate::locations::config_path() else {
        return false;
    };
    let Ok(data) = fs::read_to_string(config.with_file_name("ignored-downloads")) else {
        return false;
    };
    path.to_str()
        .is_some_and(|p| data.lines().any(|line| line == p))
}
pub fn ignore_forever(path: &Path) -> io::Result<()> {
    let name = path
        .to_str()
        .filter(|p| !p.contains(['\n', '\r']))
        .ok_or_else(|| io::Error::other("Unsupported filename"))?;
    let file = crate::locations::config_path()?.with_file_name("ignored-downloads");
    fs::create_dir_all(file.parent().unwrap())?;
    let mut out = OpenOptions::new().create(true).append(true).open(file)?;
    writeln!(out, "{name}")
}
