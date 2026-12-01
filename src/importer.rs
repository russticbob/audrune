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
fn copy_unique(mut input: impl Read, dest: &Path, size: u64) -> io::Result<bool> {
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
pub fn import(path: &Path, dest: &Path) -> io::Result<usize> {
    if !dest.is_dir() {
        return Err(io::Error::other("Import destination offline"));
    }
    if audio(path) {
        return Ok(copy_unique(
            File::open(path)?,
            &dest.join(path.file_name().unwrap()),
            fs::metadata(path)?.len(),
        )? as usize);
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
    let mut count = 0;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        if !f.is_file() || !audio(Path::new(f.name()?.as_ref())) {
            continue;
        }
        if f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            continue;
        }
        let name = f
            .enclosed_name()
            .and_then(|p| p.file_name().map(|n| n.to_owned()))
            .ok_or_else(|| io::Error::other("Invalid filename"))?;
        let size = f.size();
        count += copy_unique(&mut f, &dest.join(name), size)? as usize;
    }
    Ok(count)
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
