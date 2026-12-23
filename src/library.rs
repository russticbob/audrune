use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
    time::Duration,
};

use lofty::{
    file::{AudioFile, TaggedFileExt},
    prelude::Accessor,
    probe::Probe,
};

#[derive(Clone)]
pub struct Song {
    pub artist: String,
    pub album: String,
    pub title: String,
    pub track: Option<u32>,
    pub duration: Duration,
    pub path: PathBuf,
}

pub fn scan_music(roots: &[PathBuf]) -> Vec<Song> {
    scan_music_with_user_count(roots).0
}

// Scan the real library once, then append any bundled demo tracks. The
// startup roast uses the real-library slice, not the player's demo content.
pub fn scan_music_with_user_count(roots: &[PathBuf]) -> (Vec<Song>, usize) {
    let mut songs = Vec::new();
    let mut visited = HashSet::new();
    for root in roots {
        scan_directory(root, &mut songs, &mut visited);
    }
    let user_count = songs.len();
    if let Some(demo_dir) = find_demo_directory() {
        scan_directory(&demo_dir, &mut songs, &mut visited);
    }
    (songs, user_count)
}

fn find_demo_directory() -> Option<PathBuf> {
    let mut candidates = Vec::new();

    // Development: launched from the AUDRUNE project directory.
    if let Ok(cwd) = env::current_dir() {
        candidates.push(cwd.join("assets/demo"));
    }

    // Installed application: demo music next to the executable.
    if let Ok(exe) = env::current_exe() {
        if let Some(bin_dir) = exe.parent() {
            candidates.push(bin_dir.join("assets/demo"));
            candidates.push(bin_dir.join("demo"));

            // Development: target/debug or target/release.
            if let Some(project_dir) = bin_dir.parent().and_then(|p| p.parent()) {
                candidates.push(project_dir.join("assets/demo"));
            }

            // Conventional Linux installation:
            // /usr/bin/audrune -> /usr/share/audrune/demo
            if let Some(prefix) = bin_dir.parent() {
                candidates.push(prefix.join("share/audrune/demo"));
            }
        }
    }

    candidates.into_iter().find(|path| path.is_dir())
}

fn scan_directory(dir: &Path, songs: &mut Vec<Song>, visited: &mut HashSet<PathBuf>) {
    let Ok(canonical) = dir.canonicalize() else {
        return;
    };
    if !visited.insert(canonical) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();

        if path.is_dir() {
            scan_directory(&path, songs, visited);
            continue;
        }

        let supported = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                ["mp3", "flac", "ogg", "m4a", "opus", "wav"]
                    .iter()
                    .any(|format| ext.eq_ignore_ascii_case(format))
            });

        if !supported {
            continue;
        }

        let Ok(path) = path.canonicalize() else {
            continue;
        };
        if !visited.insert(path.clone()) {
            continue;
        }
        let Ok(tagged) = Probe::open(&path).and_then(|p| p.read()) else {
            continue;
        };

        let duration = tagged.properties().duration();
        let tag = tagged.primary_tag().or_else(|| tagged.first_tag());

        let title = tag
            .and_then(|t| t.title())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });

        let artist = tag
            .and_then(|t| t.artist())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "Unknown Artist".into());

        let album = tag
            .and_then(|t| t.album())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "Unknown Album".into());

        let track = tag.and_then(|t| t.track());

        songs.push(Song {
            artist,
            album,
            title,
            track,
            duration,
            path,
        });
    }
}
