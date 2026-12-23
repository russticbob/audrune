//! Launch the bundled standalone Go simulation over the existing frame/input protocol.
use std::{fs, io, os::unix::process::CommandExt, path::PathBuf, process::Command};

pub fn paths() -> io::Result<(PathBuf, PathBuf)> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|v| PathBuf::from(v).join(".local/share")))
        .ok_or_else(|| io::Error::other("No data directory"))?;
    let state = base.join("audrune/goingup");
    let exe = std::env::current_exe()?;
    let bin = exe.parent().ok_or_else(|| io::Error::other("No executable directory"))?;
    let mut candidates = vec![bin.join("assets/goingup")];
    if let Some(p) = bin.parent() {
        candidates.push(p.join("share/audrune/goingup"));
        if p.file_name().is_some_and(|v| v == "target") {
            if let Some(project) = p.parent() {
                candidates.push(project.join("assets/goingup"));
            }
        }
    }
    let assets = candidates.into_iter().find(|p| p.join("tower").is_file())
        .ok_or_else(|| io::Error::other("Tower payload missing. Reinstall the complete Audrune package."))?;
    fs::create_dir_all(&state)?;
    Ok((assets.canonicalize()?, state.canonicalize()?))
}

pub fn worker() -> io::Result<()> {
    let (assets,state) = paths()?;
    // Replace this worker process, so Audrune directly owns the game's pipes and lifetime.
    Err(Command::new(assets.join("tower")).arg(&state).current_dir(&state).exec())
}
