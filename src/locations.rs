use std::{env, fs, io, path::PathBuf};

pub(crate) fn config_path() -> io::Result<PathBuf> {
    let base = env::var_os("XDG_CONFIG_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
        .ok_or_else(|| io::Error::other("No configuration directory"))?;
    Ok(base.join("audrune/library-paths"))
}

pub fn load() -> io::Result<Vec<PathBuf>> {
    match fs::read_to_string(config_path()?) {
        Ok(data) => Ok(data
            .lines()
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let home = env::var_os("HOME").ok_or_else(|| io::Error::other("HOME not set"))?;
            Ok(vec![PathBuf::from(home).join("Music")])
        }
        Err(e) => Err(e),
    }
}

pub fn save(roots: &[PathBuf]) -> io::Result<()> {
    let mut data = String::new();
    for root in roots {
        let path = root
            .to_str()
            .ok_or_else(|| io::Error::other("Non-UTF-8 path"))?;
        if path.contains(['\n', '\r']) {
            return Err(io::Error::other("Path contains a newline"));
        }
        data.push_str(path);
        data.push('\n');
    }
    let path = config_path()?;
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data)?;
    fs::rename(tmp, path)
}

pub fn destination() -> io::Result<PathBuf> {
    let roots = load()?;
    let saved = fs::read_to_string(config_path()?.with_file_name("import-destination"))
        .ok()
        .map(PathBuf::from);
    saved
        .filter(|p| roots.contains(p))
        .or_else(|| roots.first().cloned())
        .ok_or_else(|| io::Error::other("No library destination configured"))
}
pub fn set_destination(p: &std::path::Path) -> io::Result<()> {
    if !load()?.iter().any(|r| r == p) {
        return Err(io::Error::other("Not a library location"));
    }
    let file = config_path()?.with_file_name("import-destination");
    fs::create_dir_all(file.parent().unwrap())?;
    fs::write(
        file,
        p.to_str()
            .ok_or_else(|| io::Error::other("Non-UTF-8 path"))?,
    )
}
