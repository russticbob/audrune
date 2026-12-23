//! Shared filesystem and worker primitives. Keep native user directories and
//! the binary frame stream independent of the terminal's working directory.
use std::{env, fs, io, path::{Path, PathBuf}, ffi::CString};

#[cfg(windows)]
fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::{UI::Shell::SHGetKnownFolderPath, System::Com::CoTaskMemFree};
    let mut p = std::ptr::null_mut();
    let result = unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p) };
    if result < 0 || p.is_null() { return None; }
    let path = unsafe {
        let mut n = 0;
        while *p.add(n) != 0 { n += 1; }
        let s = std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, n));
        CoTaskMemFree(p.cast());
        PathBuf::from(s)
    };
    Some(path)
}
fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name).filter(|p| !p.is_empty()).map(PathBuf::from)
}
#[cfg(windows)]
pub fn home_dir() -> Option<PathBuf> {
    use windows_sys::Win32::UI::Shell::FOLDERID_Profile;
    known_folder(&FOLDERID_Profile).or_else(|| env_path("USERPROFILE"))
}
#[cfg(not(windows))]
pub fn home_dir() -> Option<PathBuf> { env_path("HOME") }

pub fn music_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    if let Some(path) = known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Music) {
        return Some(path);
    }
    home_dir().map(|p| p.join("Music"))
}
pub fn downloads_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    if let Some(path) = known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Downloads) {
        return Some(path);
    }
    home_dir().map(|p| p.join("Downloads"))
}
pub fn config_base() -> Option<PathBuf> {
    if let Some(path) = env_path("XDG_CONFIG_HOME") { return Some(path); }
    #[cfg(windows)]
    return known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_RoamingAppData)
        .or_else(|| env_path("APPDATA"));
    #[cfg(not(windows))]
    home_dir().map(|p| p.join(".config"))
}
#[cfg(windows)]
fn local_base() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_LocalAppData)
        .or_else(|| env_path("LOCALAPPDATA"))
}
pub fn data_base() -> Option<PathBuf> {
    if let Some(path) = env_path("XDG_DATA_HOME") { return Some(path); }
    #[cfg(windows)]
    return local_base().map(|p| p.join("data"));
    #[cfg(not(windows))]
    home_dir().map(|p| p.join(".local/share"))
}
pub fn cache_base() -> Option<PathBuf> {
    if let Some(path) = env_path("XDG_CACHE_HOME") { return Some(path); }
    #[cfg(windows)]
    return local_base().map(|p| p.join("cache"));
    #[cfg(not(windows))]
    home_dir().map(|p| p.join(".cache"))
}
pub fn state_base() -> Option<PathBuf> {
    if let Some(path) = env_path("XDG_STATE_HOME") { return Some(path); }
    #[cfg(windows)]
    return local_base().map(|p| p.join("state"));
    #[cfg(not(windows))]
    home_dir().map(|p| p.join(".local/state"))
}

pub fn drives() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;
        let bits = unsafe { GetLogicalDrives() };
        (0..26).filter(|i| bits & (1 << i) != 0)
            .map(|i| PathBuf::from(format!("{}:\\", (b'A' + i as u8) as char)))
            .collect()
    }
    #[cfg(not(windows))]
    {
        let mut drives = Vec::new();
        if let Ok(mounts) = fs::read_to_string("/proc/self/mountinfo") {
            for line in mounts.lines() {
                let fields: Vec<_> = line.split_whitespace().collect();
                if fields.len() < 6 { continue; }
                let path = PathBuf::from(fields[4].replace("\\040", " ").replace("\\134", "\\"));
                if (path.starts_with("/mnt") || path.starts_with("/media") || path.starts_with("/run/media"))
                    && path.is_dir() && !drives.contains(&path) { drives.push(path); }
            }
        }
        drives
    }
}

// Windows device names remain reserved even with an extension (e.g. NUL.flac).
fn windows_valid_filename(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    !name.ends_with([' ', '.'])
        && !name.contains([':', '*', '?', '"', '<', '>', '|'])
        && !matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !["COM", "LPT"].iter().any(|prefix| {
            base.strip_prefix(prefix).is_some_and(|suffix| matches!(suffix, "1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³"))
        })
}
pub fn valid_filename(name: &str) -> bool { !cfg!(windows) || windows_valid_filename(name) }

// Hold the identity of the original file across the import and confirmation.
// same-file uses st_dev/st_ino on Unix and the volume/file ID on Windows.
pub struct OriginalDownload {
    identity: same_file::Handle,
    metadata: fs::Metadata,
}
impl OriginalDownload {
    pub fn capture(path: &Path) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_file() { return Err(io::Error::other("Not a regular download")); }
        let identity = same_file::Handle::from_path(path)?;
        Ok(Self { identity, metadata })
    }
    pub fn remove_if_unchanged(&self, path: &Path) -> io::Result<()> {
        let now = fs::symlink_metadata(path)?;
        if !now.is_file()
            || same_file::Handle::from_path(path)? != self.identity
            || now.len() != self.metadata.len()
            || now.modified()? != self.metadata.modified()?
        {
            return Err(io::Error::other("Download changed; keeping original"));
        }
        fs::remove_file(path)
    }
}

#[cfg(windows)]
pub const PRBOOM_LIBRARY: &str = "prboom_libretro.dll";
#[cfg(not(windows))]
pub const PRBOOM_LIBRARY: &str = "prboom_libretro.so";
#[cfg(windows)]
pub const MAYOR_LIBRARY: &str = "mayor_core.dll";
#[cfg(not(windows))]
pub const MAYOR_LIBRARY: &str = "mayor_core.so";
#[cfg(windows)]
pub const TOWER_BINARY: &str = "tower.exe";
#[cfg(not(windows))]
pub const TOWER_BINARY: &str = "tower";

pub fn c_path(path: &Path) -> io::Result<CString> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        CString::new(path.as_os_str().as_bytes()).map_err(io::Error::other)
    }
    #[cfg(windows)]
    CString::new(path.to_str().ok_or_else(|| io::Error::other("Non-Unicode game path"))?).map_err(io::Error::other)
}

pub fn reserve_frame_stdout() -> io::Result<fs::File> {
    #[cfg(unix)]
    unsafe {
        use std::os::fd::FromRawFd;
        let fd = libc::dup(libc::STDOUT_FILENO);
        if fd < 0 { return Err(io::Error::last_os_error()); }
        let file = fs::File::from_raw_fd(fd);
        if libc::dup2(libc::STDERR_FILENO, libc::STDOUT_FILENO) < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(file)
    }
    #[cfg(windows)]
    unsafe {
        use std::os::windows::io::FromRawHandle;
        unsafe extern "C" { fn audrune_reserve_frame_pipe() -> *mut std::ffi::c_void; }
        let handle = audrune_reserve_frame_pipe();
        if handle.is_null() { return Err(io::Error::other("Could not isolate game frame pipe")); }
        Ok(fs::File::from_raw_handle(handle))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_reserved_filenames() {
        for name in ["CON", "NUL.flac", "com1", "LPT²", "AUX", "bad:name", "trail.", "trail "] {
            assert!(!windows_valid_filename(name), "{name}");
        }
        for name in ["Audrune", "COM10", "The Mars Volta", "Dé-loused"] {
            assert!(windows_valid_filename(name), "{name}");
        }
    }
    #[test]
    fn replaced_download_is_not_deleted() {
        let dir = env::temp_dir().join(format!("audrune-original-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("album.zip");
        fs::write(&p, "old").unwrap();
        let original = OriginalDownload::capture(&p).unwrap();
        fs::rename(&p, dir.join("old.zip")).unwrap();
        fs::write(&p, "new").unwrap();
        assert!(original.remove_if_unchanged(&p).is_err());
        assert_eq!(fs::read_to_string(&p).unwrap(), "new");
        drop(original);
        let new = OriginalDownload::capture(&p).unwrap();
        new.remove_if_unchanged(&p).unwrap();
        drop(new);
        fs::remove_dir_all(dir).unwrap();
    }
}
