use lofty::{file::TaggedFileExt, prelude::Accessor, probe::Probe};
use std::{
    collections::{BTreeMap, BTreeSet},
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
        let value: String = clean.chars().take(60).collect();
        if crate::platform::valid_filename(&value) { value } else { format!("_{}", value.trim_end_matches([' ', '.'])) }
    }
}
// Compare decoded samples, not container metadata. Unsupported audio is never assumed identical.
fn same_audio(data: &[u8], path: &Path) -> bool {
    use rodio::{Decoder, Source};
    // Byte-identical files need no expensive full-track decode.
    if fs::metadata(path).is_ok_and(|m| m.len() == data.len() as u64)
        && fs::read(path).is_ok_and(|bytes| bytes == data)
    {
        return true;
    }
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
fn copy_unique(
    mut input: impl Read,
    root: &Path,
    name: &Path,
    size: u64,
) -> io::Result<(bool, PathBuf)> {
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
            return Ok((false, dir));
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
                return Ok((true, dir));
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if fs::symlink_metadata(&p)?.file_type().is_file()
                    && fs::metadata(&p)?.len() == size
                    && fs::read(&p)? == data
                {
                    return Ok((false, dir));
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("Too many filename collisions"))
}
// Pick a unique album for an archive entry, walking up its original
// directory hierarchy. Never arbitrarily assign extras to one of several albums.
fn album_for_entry<'a>(
    name: &Path,
    folders: &'a BTreeMap<PathBuf, BTreeSet<PathBuf>>,
) -> Option<&'a Path> {
    for parent in name.parent()?.ancestors() {
        if let Some(albums) = folders.get(parent) {
            return (albums.len() == 1).then(|| albums.first().unwrap().as_path());
        }
    }
    None
}

fn cover_extension(name: &Path) -> Option<String> {
    let stem = name.file_stem()?.to_str()?.to_ascii_lowercase();
    let ext = name.extension()?.to_str()?.to_ascii_lowercase();
    let cover = [
        "cover",
        "folder",
        "front",
        "album",
        "albumart",
        "cover art",
        "front cover",
        "album cover",
    ];
    (cover.contains(&stem.as_str()) && ["jpg", "jpeg", "png", "webp"].contains(&ext.as_str()))
        .then_some(ext)
}

// Create only real directories beneath the already verified album directory.
fn extra_directory(album: &Path, relative: &Path) -> io::Result<PathBuf> {
    let mut dir = album.to_path_buf();
    for component in std::iter::once(std::ffi::OsStr::new("extras")).chain(relative.iter()) {
        dir.push(safe_component(&component.to_string_lossy()));
        match fs::create_dir(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        if !fs::symlink_metadata(&dir)?.file_type().is_dir() {
            return Err(io::Error::other("Unsafe extras directory"));
        }
    }
    Ok(dir)
}

// Preserve bundled cover art at a filename the player recognizes. Existing
// files are never overwritten; additional art and accessories go into extras.
fn copy_asset(mut input: impl Read, album: &Path, name: &Path, size: u64) -> io::Result<()> {
    if size > 512 * 1024 * 1024 {
        return Err(io::Error::other("Archive asset exceeds 512 MiB"));
    }
    let mut data = Vec::new();
    input.by_ref().take(size + 1).read_to_end(&mut data)?;
    if data.len() as u64 != size {
        return Err(io::Error::other("Unexpected archive asset size"));
    }
    if let Some(ext) = cover_extension(name) {
        let target = album.join(format!("cover.{ext}"));
        if crate::artwork::load_file_from_bytes(&data).is_some() {
            match write_asset(&target, &data)? {
                true => return Ok(()),
                false => {} // Distinct existing cover; preserve this one under extras.
            }
        }
    }
    let dir = extra_directory(album, name.parent().unwrap_or(Path::new("")))?;
    let filename = safe_component(
        &name
            .file_name()
            .ok_or_else(|| io::Error::other("Invalid asset filename"))?
            .to_string_lossy(),
    );
    let dest = dir.join(filename);
    let stem = dest.file_stem().unwrap_or_default().to_string_lossy();
    let ext = dest
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    for n in 0..10000 {
        let target = if n == 0 {
            dest.clone()
        } else {
            dir.join(format!("{stem} ({n}){ext}"))
        };
        if write_asset(&target, &data)? {
            return Ok(());
        }
    }
    Err(io::Error::other("Too many asset filename collisions"))
}

// true means safely stored or byte-identical to a regular existing file.
fn write_asset(path: &Path, data: &[u8]) -> io::Result<bool> {
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => {
            if let Err(e) = file.write_all(data) {
                drop(file);
                let _ = fs::remove_file(path);
                return Err(e);
            }
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let meta = fs::symlink_metadata(path)?;
            Ok(meta.file_type().is_file()
                && meta.len() == data.len() as u64
                && fs::read(path)? == data)
        }
        Err(e) => Err(e),
    }
}

#[derive(Default)]
pub struct ImportResult {
    pub imported: usize,
    pub duplicates: usize,
    pub preserved_entries: usize,
    pub retained_entries: usize,
}

impl ImportResult {
    pub fn has_processed_audio(&self) -> bool {
        self.imported + self.duplicates > 0
    }
}

pub fn import(path: &Path, dest: &Path) -> io::Result<ImportResult> {
    if !dest.is_dir() {
        return Err(io::Error::other("Import destination offline"));
    }
    if audio(path) {
        let (added, _) = copy_unique(File::open(path)?, dest, path, fs::metadata(path)?.len())?;
        return Ok(ImportResult {
            imported: added as usize,
            duplicates: (!added) as usize,
            ..ImportResult::default()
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
        if f.is_file() {
            total = total.saturating_add(f.size());
        }
    }
    if total > LIMIT {
        return Err(io::Error::other("Archive exceeds import limit"));
    }
    let mut result = ImportResult::default();
    let mut folders = BTreeMap::<PathBuf, BTreeSet<PathBuf>>::new();
    // Process audio first so the destination album directories are known.
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let name = f
            .enclosed_name()
            .ok_or_else(|| io::Error::other("Unsafe archive path"))?;
        if !f.is_file() || !audio(&name) || f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000)
        {
            continue;
        }
        let size = f.size();
        let (added, dir) = copy_unique(&mut f, dest, &name, size)?;
        if added {
            result.imported += 1;
        } else {
            result.duplicates += 1;
        }
        for parent in name.parent().unwrap_or(Path::new("")).ancestors() {
            folders
                .entry(parent.to_path_buf())
                .or_default()
                .insert(dir.clone());
        }
    }
    // Then preserve all assignable non-audio entries without extracting links.
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        let name = f
            .enclosed_name()
            .ok_or_else(|| io::Error::other("Unsafe archive path"))?;
        if !f.is_file() || f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            result.retained_entries += 1;
            continue;
        }
        if audio(&name) {
            continue;
        }
        let Some(album) = album_for_entry(&name, &folders) else {
            result.retained_entries += 1;
            continue;
        };
        let size = f.size();
        if copy_asset(&mut f, album, &name, size).is_ok() {
            result.preserved_entries += 1;
        } else {
            result.retained_entries += 1;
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "audrune-import-test-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn bandcamp_style_zip_preserves_cover_and_extras_and_original() {
        let fixture = Fixture::new();
        let source = fixture.0.join("album.zip");
        let dest = fixture.0.join("library");
        fs::create_dir(&dest).unwrap();
        let mut zip = zip::ZipWriter::new(File::create(&source).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, bytes) in [
            (
                "Band - Album/01 - Demo.flac",
                include_bytes!("../assets/demo/audrune-demo.flac").as_slice(),
            ),
            (
                "Band - Album/cover.png",
                include_bytes!("../assets/demo/cover.png").as_slice(),
            ),
            (
                "Band - Album/credits.txt",
                b"Bandcamp album credits".as_slice(),
            ),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();

        let result = import(&source, &dest).unwrap();
        assert_eq!(result.imported, 1);
        assert_eq!(result.preserved_entries, 2);
        assert_eq!(result.retained_entries, 0);
        assert!(result.has_processed_audio());
        assert!(source.is_file(), "import must never delete the source");
        let artist = fs::read_dir(&dest).unwrap().next().unwrap().unwrap().path();
        let album = fs::read_dir(artist)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(
            fs::read(album.join("cover.png")).unwrap(),
            include_bytes!("../assets/demo/cover.png")
        );
        assert_eq!(
            fs::read(album.join("extras/Band - Album/credits.txt")).unwrap(),
            b"Bandcamp album credits"
        );

        let duplicate = import(&source, &dest).unwrap();
        assert_eq!(duplicate.imported, 0);
        assert_eq!(duplicate.duplicates, 1);
        assert_eq!(duplicate.preserved_entries, 2);
        assert!(duplicate.has_processed_audio());
        assert!(source.is_file());
    }

    #[test]
    fn a_distinct_existing_cover_is_never_overwritten() {
        let fixture = Fixture::new();
        let old_cover = fixture.0.join("cover.png");
        fs::write(&old_cover, b"existing cover").unwrap();
        let incoming = include_bytes!("../assets/demo/cover.png");
        copy_asset(
            incoming.as_slice(),
            &fixture.0,
            Path::new("cover.png"),
            incoming.len() as u64,
        )
        .unwrap();
        assert_eq!(fs::read(&old_cover).unwrap(), b"existing cover");
        assert_eq!(
            fs::read(fixture.0.join("extras/cover.png")).unwrap(),
            incoming
        );
    }

    #[test]
    fn ambiguous_extras_are_not_assigned_to_the_wrong_album() {
        let folders = BTreeMap::from([
            (
                PathBuf::from(""),
                BTreeSet::from([PathBuf::from("A"), PathBuf::from("B")]),
            ),
            (
                PathBuf::from("disc-a"),
                BTreeSet::from([PathBuf::from("A")]),
            ),
        ]);
        assert_eq!(
            album_for_entry(Path::new("disc-a/cover.png"), &folders),
            Some(Path::new("A"))
        );
        assert_eq!(album_for_entry(Path::new("booklet.pdf"), &folders), None);
        let incomplete = ImportResult {
            imported: 1,
            retained_entries: 1,
            ..Default::default()
        };
        assert!(
            incomplete.has_processed_audio(),
            "the UI offers the choice with a warning"
        );
    }
}
