mod artwork;
mod importer;
mod library;
mod locations;
mod manager;
mod mpris;
mod player;
mod themes;

use clap::Parser;

#[derive(Debug, Parser)]
#[command(name = "audrune", version, about = "A terminal music player for Linux")]
struct Cli {
    /// Import a local M3U or M3U8 playlist and exit
    #[arg(short = 'i', long = "import", value_name = "FILE")]
    import: Option<PathBuf>,
    /// Add a music library directory
    #[arg(long, value_name = "DIRECTORY")]
    add_library: Option<PathBuf>,
    /// Remove a library directory without deleting music
    #[arg(long, value_name = "DIRECTORY")]
    remove_library: Option<PathBuf>,
    /// List configured music library directories
    #[arg(long)]
    list_libraries: bool,
}

use std::{
    collections::{BTreeMap, VecDeque},
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};

use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Clear, Gauge, List, ListItem, ListState, Paragraph},
};

#[derive(Clone)]
enum View {
    Artists,
    Albums(String),
    Songs(String, String),
    Playlists,
    PlaylistSongs(String),
}

type MusicLibrary<'a> = BTreeMap<String, BTreeMap<String, Vec<&'a library::Song>>>;

#[derive(Clone, Copy)]
enum RepeatMode {
    Off,
    Song,
    Album,
}

impl RepeatMode {
    fn next(self) -> Self {
        match self {
            Self::Off => Self::Song,
            Self::Song => Self::Album,
            Self::Album => Self::Off,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Song => "Song",
            Self::Album => "Album",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShuffleMode {
    Off,
    Album,
    Library,
}

impl ShuffleMode {
    fn next(self) -> Self {
        match self {
            Self::Off => Self::Album,
            Self::Album => Self::Library,
            Self::Library => Self::Off,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Album => "Album",
            Self::Library => "Library",
        }
    }
}

// A tiny PRNG for track selection; no new Cargo dependencies.
fn random_index(limit: usize) -> usize {
    if limit <= 1 {
        return 0;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    let mut x = nanos ^ (nanos >> 32);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    (x as usize) % limit
}

// Playback state is independent of the currently browsed album.
#[derive(Clone)]
struct PlayingTrack {
    artist: String,
    album: String,
    index: usize,
}

#[derive(Clone, Copy)]
enum PlaylistAction {
    Clear,
    Delete,
    RemoveSong(usize),
}

struct App {
    view: View,
    selected: usize,
    artist_selected: usize,
    album_selected: usize,
    now_playing: Option<String>,
    playing_track: Option<PlayingTrack>,
    queue: VecDeque<PlayingTrack>,
    playlist_up_next: VecDeque<PlayingTrack>,
    playlist_playing: bool,
    playlists: BTreeMap<String, Vec<PathBuf>>,
    active_playlist: Option<String>,
    naming_playlist: Option<String>,
    pending_playlist_action: Option<(String, PlaylistAction)>,
    repeat_mode: RepeatMode,
    shuffle_mode: ShuffleMode,
    show_help: bool,
    status: String,
}

impl App {
    fn new() -> Self {
        Self {
            view: View::Artists,
            selected: 0,
            artist_selected: 0,
            album_selected: 0,
            now_playing: None,
            playing_track: None,
            queue: VecDeque::new(),
            playlist_up_next: VecDeque::new(),
            playlist_playing: false,
            playlists: BTreeMap::new(),
            active_playlist: None,
            naming_playlist: None,
            pending_playlist_action: None,
            repeat_mode: RepeatMode::Off,
            shuffle_mode: ShuffleMode::Off,
            show_help: false,
            status: "Ready to play".into(),
        }
    }

    fn up(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    fn down(&mut self, count: usize) {
        if count > 0 {
            self.selected = (self.selected + 1).min(count - 1);
        }
    }

    fn enter(&mut self, entries: &[String]) {
        let Some(entry) = entries.get(self.selected) else {
            return;
        };

        match &self.view {
            View::Artists => {
                self.artist_selected = self.selected;
                self.view = View::Albums(entry.clone());
                self.selected = 0;
            }
            View::Albums(artist) => {
                self.album_selected = self.selected;
                self.view = View::Songs(artist.clone(), entry.clone());
                self.selected = 0;
            }
            View::Songs(_, _) | View::Playlists | View::PlaylistSongs(_) => {}
        }
    }

    fn back(&mut self) {
        match &self.view {
            View::Artists => {}
            View::Playlists => {
                self.view = View::Artists;
                self.selected = 0;
            }
            View::PlaylistSongs(_) => {
                self.view = View::Playlists;
                self.selected = 0;
            }
            View::Albums(_) => {
                self.view = View::Artists;
                self.selected = self.artist_selected;
            }
            View::Songs(artist, _) => {
                self.view = View::Albums(artist.clone());
                self.selected = self.album_selected;
            }
        }
    }
}

fn format_time(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn main() -> io::Result<()> {
    let cli = Cli::parse();
    if let Some(path) = cli.import {
        return import_playlist(&path);
    }

    let mut roots = locations::load()?;
    if let Some(path) = cli.add_library {
        let path = path.canonicalize()?;
        if !path.is_dir() {
            return Err(io::Error::other("Library location must be a directory"));
        }
        if !roots.contains(&path) {
            roots.push(path);
            locations::save(&roots)?;
        }
        return Ok(());
    }
    if let Some(path) = cli.remove_library {
        let path = path.canonicalize().unwrap_or(path);
        roots.retain(|root| root != &path);
        locations::save(&roots)?;
        return Ok(());
    }
    if cli.list_libraries {
        for root in roots {
            println!("{}", root.display());
        }
        return Ok(());
    }
    let songs = library::scan_music(&roots);

    enable_raw_mode()?;

    let mut stdout = io::stdout();

    if let Err(error) = execute!(stdout, EnterAlternateScreen) {
        disable_raw_mode()?;
        return Err(error);
    }

    let picker = ratatui_image::picker::Picker::from_query_stdio()
        .unwrap_or_else(|_| ratatui_image::picker::Picker::halfblocks());
    let backend = CrosstermBackend::new(stdout);

    let mut terminal = match Terminal::new(backend) {
        Ok(terminal) => terminal,
        Err(error) => {
            disable_raw_mode()?;
            let mut stdout = io::stdout();
            let _ = execute!(stdout, LeaveAlternateScreen);
            return Err(error);
        }
    };

    let result = run(&mut terminal, &songs, picker);

    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();

    result
}

// Start a track and remember where it belongs in its album.
fn start_track(app: &mut App, audio: &mut player::AudioPlayer, song: &library::Song, index: usize) {
    match audio.play(&song.path) {
        Ok(()) => {
            audio.set_duration(song.duration);
            app.now_playing = Some(format!("{}\n{}", song.artist, song.title));
            app.playing_track = Some(PlayingTrack {
                artist: song.artist.clone(),
                album: song.album.clone(),
                index,
            });
            app.status = "Playing".into();
        }
        Err(error) => {
            app.status = format!("Playback error: {error}");
            app.now_playing = None;
            app.playing_track = None;
        }
    }
}

// Resolve a queued entry against the already-sorted library.
fn queued_song<'a>(music: &'a MusicLibrary<'_>, entry: &PlayingTrack) -> Option<&'a library::Song> {
    music
        .get(&entry.artist)?
        .get(&entry.album)?
        .get(entry.index)
        .copied()
}

// Queue takes priority over album auto-next. Repeat Song applies only when
// the queue is empty, so manually queued songs are never starved.
fn advance(app: &mut App, audio: &mut player::AudioPlayer, music: &MusicLibrary<'_>) {
    while let Some(next) = app.queue.pop_front() {
        if let Some(song) = queued_song(music, &next) {
            start_track(app, audio, song, next.index);
            return;
        }
    }

    // Manual queue wins; playlist sequence comes next, then normal album/shuffle.
    while let Some(next) = app.playlist_up_next.pop_front() {
        if let Some(song) = queued_song(music, &next) {
            start_track(app, audio, song, next.index);
            return;
        }
    }

    if app.playlist_playing {
        app.playlist_playing = false;
        app.playing_track = None;
        app.now_playing = None;
        app.status = "Playlist finished".into();
        return;
    }

    let Some(playing) = app.playing_track.take() else {
        app.now_playing = None;
        app.status = "Queue finished".into();
        return;
    };
    let Some(tracks) = music
        .get(&playing.artist)
        .and_then(|a| a.get(&playing.album))
    else {
        app.now_playing = None;
        app.status = "Album unavailable".into();
        return;
    };
    // Explicitly queued tracks always win. Repeat Song wins over shuffle.
    if !matches!(app.repeat_mode, RepeatMode::Song) {
        let shuffled = match app.shuffle_mode {
            ShuffleMode::Off => None,
            ShuffleMode::Album => {
                if tracks.len() < 2 {
                    None
                } else {
                    let offset = 1 + random_index(tracks.len() - 1);
                    Some(PlayingTrack {
                        artist: playing.artist.clone(),
                        album: playing.album.clone(),
                        index: (playing.index + offset) % tracks.len(),
                    })
                }
            }
            ShuffleMode::Library => {
                let all: Vec<PlayingTrack> = music
                    .iter()
                    .flat_map(|(artist, albums)| {
                        albums.iter().flat_map(move |(album, tracks)| {
                            (0..tracks.len()).map(move |index| PlayingTrack {
                                artist: artist.clone(),
                                album: album.clone(),
                                index,
                            })
                        })
                    })
                    .filter(|candidate| {
                        candidate.artist != playing.artist
                            || candidate.album != playing.album
                            || candidate.index != playing.index
                    })
                    .collect();
                if all.is_empty() {
                    None
                } else {
                    Some(all[random_index(all.len())].clone())
                }
            }
        };
        if let Some(next) = shuffled {
            if let Some(song) = queued_song(music, &next) {
                start_track(app, audio, song, next.index);
                return;
            }
        }
    }
    let next_index = match app.repeat_mode {
        RepeatMode::Song => Some(playing.index),
        RepeatMode::Album if !tracks.is_empty() => Some((playing.index + 1) % tracks.len()),
        _ => Some(playing.index + 1),
    };
    if let Some((index, song)) = next_index.and_then(|i| tracks.get(i).map(|song| (i, *song))) {
        start_track(app, audio, song, index);
    } else {
        app.now_playing = None;
        app.status = "Album finished".into();
    }
}

// M3U8 playlists are portable UTF-8 files with absolute music paths.
fn playlist_directory() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
        .join("Music")
        .join("Playlists")
}

fn valid_playlist_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\n', '\r'])
        && !name.chars().any(|c| c.is_control())
}

fn read_playlists(dir: &Path) -> io::Result<BTreeMap<String, Vec<PathBuf>>> {
    let mut playlists = BTreeMap::new();
    fs::create_dir_all(dir)?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|x| x.to_str()) != Some("m3u8") {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|x| x.to_str()) else {
            continue;
        };
        let contents = fs::read_to_string(&path)?;
        let tracks = contents
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| {
                let p = PathBuf::from(line);
                if p.is_absolute() { p } else { dir.join(p) }
            })
            .collect();
        playlists.insert(name.to_owned(), tracks);
    }
    Ok(playlists)
}

fn save_playlist(dir: &Path, name: &str, paths: &[PathBuf]) -> io::Result<()> {
    if !valid_playlist_name(name) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid playlist name",
        ));
    }
    fs::create_dir_all(dir)?;
    let mut contents = String::from("#EXTM3U\n");
    for path in paths {
        contents.push_str(&path.to_string_lossy());
        contents.push('\n');
    }
    fs::write(dir.join(format!("{name}.m3u8")), contents)
}

// Import a playlist without changing its source or touching any audio files.
// Existing playlist names are protected by create_new(true), even under races.
fn import_playlist(source: &Path) -> io::Result<()> {
    let extension = source.extension().and_then(|ext| ext.to_str());
    if !matches!(extension, Some(ext) if ext.eq_ignore_ascii_case("m3u") || ext.eq_ignore_ascii_case("m3u8"))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected an .m3u or .m3u8 file",
        ));
    }

    let source = fs::canonicalize(source)?;
    if !source.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Playlist source is not a regular file",
        ));
    }
    let name = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| valid_playlist_name(stem))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Invalid playlist filename"))?;
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("Playlist has no parent directory"))?;
    let content = fs::read_to_string(&source)?;
    let mut paths = Vec::new();
    let mut missing = Vec::new();

    for (index, raw_line) in content.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Remote playlists are not supported by AUDRUNE's local library.
        if line.contains("://") {
            eprintln!(
                "Warning: skipping remote entry at line {}: {}",
                index + 1,
                line
            );
            continue;
        }
        let entry = Path::new(line);
        let candidate = if entry.is_absolute() {
            entry.to_path_buf()
        } else {
            parent.join(entry)
        };
        match fs::canonicalize(&candidate) {
            Ok(resolved) if resolved.is_file() => paths.push(resolved),
            _ => missing.push((index + 1, candidate)),
        }
    }
    if paths.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Playlist contains no existing local tracks",
        ));
    }

    let destination_dir = playlist_directory();
    fs::create_dir_all(&destination_dir)?;
    let destination = destination_dir.join(format!("{name}.m3u8"));
    use std::io::Write;
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destination)?;
    let write_result = (|| -> io::Result<()> {
        output.write_all(b"#EXTM3U\n")?;
        for path in &paths {
            output.write_all(path.to_string_lossy().as_bytes())?;
            output.write_all(b"\n")?;
        }
        output.flush()?;
        Ok(())
    })();
    if let Err(error) = write_result {
        drop(output);
        let _ = fs::remove_file(&destination);
        return Err(error);
    }
    println!(
        "Imported '{}' ({} tracks) to {}",
        name,
        paths.len(),
        destination.display()
    );
    for (line, path) in &missing {
        eprintln!(
            "Warning: missing or unreadable track at line {}: {}",
            line,
            path.display()
        );
    }
    if !missing.is_empty() {
        eprintln!(
            "Skipped {} missing track(s). Original playlist was not modified.",
            missing.len()
        );
    }
    Ok(())
}

fn resolve_path(music: &MusicLibrary<'_>, path: &Path) -> Option<PlayingTrack> {
    for (artist, albums) in music {
        for (album, songs) in albums {
            for (index, song) in songs.iter().enumerate() {
                if song.path.as_path() == path {
                    return Some(PlayingTrack {
                        artist: artist.clone(),
                        album: album.clone(),
                        index,
                    });
                }
            }
        }
    }
    None
}

fn play_playlist_from(
    app: &mut App,
    audio: &mut player::AudioPlayer,
    music: &MusicLibrary<'_>,
    name: &str,
    from: usize,
) {
    let Some(paths) = app.playlists.get(name) else {
        return;
    };
    let tracks: Vec<PlayingTrack> = paths
        .iter()
        .skip(from)
        .filter_map(|path| resolve_path(music, path))
        .collect();
    let mut iter = tracks.into_iter();
    let Some(first) = iter.next() else {
        app.status = "Playlist has no available tracks".into();
        return;
    };
    app.playlist_up_next = iter.collect();
    app.playlist_playing = true;
    if let Some(song) = queued_song(music, &first) {
        start_track(app, audio, song, first.index);
    }
}

fn build_music(songs: &[library::Song]) -> MusicLibrary<'_> {
    // Organize music by artist, album, and track.
    let mut music: MusicLibrary = BTreeMap::new();

    for song in songs {
        music
            .entry(song.artist.clone())
            .or_default()
            .entry(song.album.clone())
            .or_default()
            .push(song);
    }

    for albums in music.values_mut() {
        for tracks in albums.values_mut() {
            tracks.sort_by(|a, b| {
                a.track
                    .unwrap_or(u32::MAX)
                    .cmp(&b.track.unwrap_or(u32::MAX))
                    .then_with(|| a.title.cmp(&b.title))
            });
        }
    }

    music
}

fn run(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    songs: &[library::Song],
    picker: ratatui_image::picker::Picker,
) -> io::Result<()> {
    let mut artwork_path: Option<PathBuf> = None;
    let mut artwork_album: Option<(String, String)> = None;
    let mut cover = None;
    let mut online = artwork::online_enabled();
    let mut art_job = None::<(
        (String, String),
        std::sync::mpsc::Receiver<Result<Option<image::DynamicImage>, ()>>,
    )>;
    let mut failures = 0u32;
    let mut cooldown = std::time::Instant::now();
    let mut retry_after = std::collections::HashMap::<(String, String), std::time::Instant>::new();
    let mut needs_online = false;
    let mut media_art_track: Option<PathBuf> = None;
    let mut media_art_url: Option<String> = None;
    let mut media_art_refresh = true;
    let mut songs = songs.to_vec();
    let mut music = build_music(&songs);
    let mut app = App::new();
    let mut theme_index = themes::load();
    let mut show_themes = false;
    let mut pending_import: Option<PathBuf> = None;
    let mut pending_delete: Option<(PathBuf, fs::Metadata, usize, usize)> = None;
    let mut import_job = None::<(
        PathBuf,
        Option<fs::Metadata>,
        std::sync::mpsc::Receiver<io::Result<importer::ImportResult>>,
    )>;
    let mut seen_imports = std::collections::HashSet::new();
    let mut next_import_scan = std::time::Instant::now();
    let mut manager: Option<manager::Manager> = None;
    let playlist_dir = playlist_directory();
    match read_playlists(&playlist_dir) {
        Ok(saved) => app.playlists = saved,
        Err(err) => app.status = format!("Playlist load error: {err}"),
    }

    let mut audio =
        player::AudioPlayer::new().map_err(|error| io::Error::other(error.to_string()))?;

    macro_rules! refresh_library {
        () => {{
            match locations::load() {
                Ok(roots) => {
                    let playing = app
                        .playing_track
                        .as_ref()
                        .and_then(|t| queued_song(&music, t))
                        .map(|s| s.path.clone());
                    let queue: Vec<_> = app
                        .queue
                        .iter()
                        .filter_map(|t| queued_song(&music, t).map(|s| s.path.clone()))
                        .collect();
                    let next: Vec<_> = app
                        .playlist_up_next
                        .iter()
                        .filter_map(|t| queued_song(&music, t).map(|s| s.path.clone()))
                        .collect();
                    drop(music);
                    songs = library::scan_music(&roots);
                    music = build_music(&songs);
                    app.playing_track = playing.as_ref().and_then(|p| resolve_path(&music, p));
                    if playing.is_some() && app.playing_track.is_none() {
                        audio.stop();
                        app.now_playing = None;
                    }
                    app.queue = queue
                        .iter()
                        .filter_map(|p| resolve_path(&music, p))
                        .collect();
                    app.playlist_up_next = next
                        .iter()
                        .filter_map(|p| resolve_path(&music, p))
                        .collect();
                    app.view = View::Artists;
                    app.selected = 0;
                    app.status = format!("Library refreshed: {} tracks", songs.len());
                }
                Err(e) => app.status = format!("Library refresh failed: {e}"),
            }
        }};
    }

    let (media_state, media_rx) = mpris::start();
    loop {
        for cmd in media_rx.try_iter() {
            use mpris::Command::*;
            match cmd {
                Next => advance(&mut app, &mut audio, &music),
                Previous => {
                    if let Some(current) = app.playing_track.clone() {
                        if audio.position() > Duration::from_secs(3) {
                            let _ = audio.seek_to(Duration::ZERO);
                        } else if current.index > 0 {
                            if let Some(song) = music
                                .get(&current.artist)
                                .and_then(|a| a.get(&current.album))
                                .and_then(|tracks| tracks.get(current.index - 1))
                            {
                                start_track(&mut app, &mut audio, song, current.index - 1);
                            }
                        } else {
                            let _ = audio.seek_to(Duration::ZERO);
                        }
                    }
                }
                Stop => {
                    audio.stop();
                    app.now_playing = None;
                    app.playing_track = None;
                    app.playlist_up_next.clear();
                    app.playlist_playing = false;
                    app.status = "Stopped".into();
                }
                Play if app.now_playing.is_some() && audio.is_paused() => audio.toggle_pause(),
                Pause if app.now_playing.is_some() && !audio.is_paused() => audio.toggle_pause(),
                Toggle if app.now_playing.is_some() => audio.toggle_pause(),
                Seek(delta) => {
                    let pos = audio.position().as_micros() as i64;
                    let max = audio
                        .duration()
                        .map(|d| d.as_micros() as i64)
                        .unwrap_or(i64::MAX);
                    let _ = audio.seek_to(Duration::from_micros(
                        pos.saturating_add(delta).clamp(0, max) as u64,
                    ));
                }
                Position(id, pos) => {
                    if app
                        .playing_track
                        .as_ref()
                        .and_then(|t| queued_song(&music, t))
                        .is_some_and(|s| mpris::track_id(&s.path.to_string_lossy()) == id)
                    {
                        let max = audio
                            .duration()
                            .map(|d| d.as_micros() as i64)
                            .unwrap_or(i64::MAX);
                        let _ = audio.seek_to(Duration::from_micros(pos.clamp(0, max) as u64));
                    }
                }
                _ => {}
            }
        }
        if let Some((_, _, rx)) = &import_job {
            let completed = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some(Err(io::Error::other("Import worker stopped")))
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            };
            if let Some(completed) = completed {
                let (path, original, _) = import_job.take().unwrap();
                app.status = match completed {
                    Ok(result) => {
                        let n = result.imported;
                        let duplicates = result.duplicates;
                        if n + duplicates > 0 && result.retained_entries == 0 {
                            if let Some(meta) = original.filter(|m| m.is_file()) {
                                pending_delete = Some((path.clone(), meta, n, duplicates));
                            }
                        }
                        if n > 0 {
                            refresh_library!();
                        }
                        format!(
                            "Imported {n}; skipped {duplicates} duplicates.{}",
                            if result.retained_entries > 0 {
                                " Original retained: archive contains other files."
                            } else {
                                ""
                            }
                        )
                    }
                    Err(e) => format!("Import error: {e}"),
                };
                seen_imports.insert(path);
            }
        }
        if next_import_scan <= std::time::Instant::now()
            && import_job.is_none()
            && pending_import.is_none()
            && pending_delete.is_none()
            && manager.is_none()
            && !show_themes
            && !app.show_help
            && app.naming_playlist.is_none()
            && app.pending_playlist_action.is_none()
        {
            next_import_scan = std::time::Instant::now() + Duration::from_secs(5);
            if let Some(home) = std::env::var_os("HOME") {
                if let Ok(paths) = importer::candidates(&PathBuf::from(home).join("Downloads")) {
                    pending_import = paths
                        .into_iter()
                        .find(|p| !seen_imports.contains(p) && !importer::ignored(p));
                }
            }
        }
        // Advance automatically when the decoder finishes.
        if app.playing_track.is_some() && audio.is_finished() {
            advance(&mut app, &mut audio, &music);
        }

        // Build the current library view.
        let (heading, entries): (String, Vec<String>) = match &app.view {
            View::Artists => ("ARTISTS".into(), music.keys().cloned().collect()),
            View::Albums(artist) => (
                format!("ALBUMS / {artist}"),
                music[artist].keys().cloned().collect(),
            ),
            View::Songs(artist, album) => (
                format!("{artist} / {album}"),
                music[artist][album]
                    .iter()
                    .map(|song| format!("{:02}. {}", song.track.unwrap_or(0), song.title))
                    .collect(),
            ),
            View::Playlists => ("PLAYLISTS".into(), app.playlists.keys().cloned().collect()),
            View::PlaylistSongs(name) => (
                format!("PLAYLIST / {name}"),
                app.playlists
                    .get(name)
                    .into_iter()
                    .flatten()
                    .map(|path| {
                        resolve_path(&music, path)
                            .and_then(|track| queued_song(&music, &track))
                            .map(|song| format!("{} — {}", song.artist, song.title))
                            .unwrap_or_else(|| format!("[Missing] {}", path.display()))
                    })
                    .collect(),
            ),
        };

        // Playback information.
        let position = audio.position();
        let duration = audio.duration();

        let progress = duration
            .filter(|total| !total.is_zero())
            .map(|total| (position.as_secs_f64() / total.as_secs_f64()).clamp(0.0, 1.0))
            .unwrap_or(0.0);

        let elapsed_label = format_time(position);

        let duration_label = duration.map(format_time).unwrap_or_else(|| "--:--".into());

        let playback_status = if app.now_playing.is_none() {
            app.status.clone()
        } else if audio.is_finished() {
            "Finished".into()
        } else if audio.is_paused() {
            "Paused".into()
        } else {
            "Playing".into()
        };

        let song = app
            .playing_track
            .as_ref()
            .and_then(|track| queued_song(&music, track));
        let current_art_track = song.map(|s| s.path.clone());
        if current_art_track != media_art_track || media_art_refresh {
            media_art_url = song.and_then(|s| artwork::mpris_art_url(&s.path, &s.artist, &s.album));
            media_art_track = current_art_track;
            media_art_refresh = false;
        }
        *media_state.lock().unwrap() = mpris::State {
            track: song.map(|s| {
                (
                    s.path.to_string_lossy().into_owned(),
                    s.artist.clone(),
                    s.album.clone(),
                    s.title.clone(),
                    duration.unwrap_or(s.duration).as_micros() as i64,
                )
            }),
            playing: !audio.is_paused() && !audio.is_finished(),
            position: position.as_micros() as i64,
            art_url: media_art_url.clone(),
        };
        let track_path = song.map(|s| s.path.clone());
        if track_path != artwork_path {
            let album_key = song.map(|s| {
                (
                    s.artist.trim().to_lowercase(),
                    s.album.trim().to_lowercase(),
                )
            });
            let retain = album_key.is_some()
                && album_key == artwork_album
                && !needs_online
                && cover.is_some()
                && artwork_path.is_some();
            if let Some(s) = song {
                let demo = s.path.file_name().is_some_and(|n| n == "audrune-demo.flac");
                let local = artwork::resolve(&s.path).or_else(|| {
                    if demo {
                        artwork::demo_cover()
                    } else {
                        artwork::cached(&s.artist, &s.album)
                    }
                });
                if let Some(img) = local {
                    cover = Some(picker.new_resize_protocol(img));
                    needs_online = false;
                } else if !retain {
                    cover = artwork::fallback().map(|img| picker.new_resize_protocol(img));
                    needs_online = !demo;
                }
            } else {
                cover = None;
                needs_online = false;
            }
            artwork_album = album_key;
            artwork_path = track_path.clone();
        }
        if let Some((key, rx)) = &art_job {
            let result = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(())),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                if online {
                    let now = std::time::Instant::now();
                    if result.is_err() {
                        failures = failures.saturating_add(1);
                        cooldown = now + Duration::from_secs(30 * (1u64 << failures.min(5)));
                        artwork::diagnostic(&format!(
                            "Failure {failures}; retry in {}s",
                            cooldown.duration_since(now).as_secs()
                        ));
                    } else {
                        failures = 0;
                        cooldown = now;
                        retry_after.insert(key.clone(), now + Duration::from_secs(3600));
                    }
                    if needs_online
                        && song.is_some_and(|s| (&s.artist, &s.album) == (&key.0, &key.1))
                    {
                        if let Ok(Some(img)) = result {
                            cover = Some(picker.new_resize_protocol(img));
                            needs_online = false;
                            media_art_refresh = true;
                        }
                    }
                }
                art_job = None;
            }
        }
        let art_error = online && needs_online && std::time::Instant::now() < cooldown;
        if online && needs_online && art_job.is_none() {
            if let Some(s) = song {
                let key = (s.artist.clone(), s.album.clone());
                if let Some(img) = artwork::cached(&s.artist, &s.album) {
                    cover = Some(picker.new_resize_protocol(img));
                    needs_online = false;
                    media_art_refresh = true;
                } else if retry_after
                    .get(&key)
                    .is_none_or(|until| std::time::Instant::now() >= *until)
                    && std::time::Instant::now() >= cooldown
                {
                    let (tx, rx) = std::sync::mpsc::channel();
                    art_job = Some((key.clone(), rx));
                    std::thread::spawn(move || {
                        let result = artwork::fetch(&key.0, &key.1);
                        std::thread::sleep(std::time::Duration::from_millis(1100));
                        let _ = tx.send(result);
                    });
                }
            }
        }
        let theme = themes::THEMES[theme_index];
        terminal.draw(|frame| {
            if theme.name == "Audrune" {
                frame.render_widget(Block::default().style(Style::default().bg(ratatui::style::Color::Rgb(11, 11, 13))), frame.area());
            }
            let sections = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(5),
                    Constraint::Length(3),
                ])
                .split(frame.area());

            // Header.
            let header = Paragraph::new("◆ AUDRUNE / LOCAL MUSIC")
                .style(
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                )
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(theme.border)),
                );

            frame.render_widget(header, sections[0]);

            // Stack panels on narrow terminals; keep side-by-side on wide ones.
            let stacked = sections[1].width < 110;
            let columns = if stacked {
                Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Percentage(35), Constraint::Percentage(65)])
                    .split(sections[1])
            } else {
                Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
                    .split(sections[1])
            };

            // Library list.
            let items: Vec<ListItem> = entries
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let prefix = if i == app.selected { "▸ " } else { "  " };

                    let style = if i == app.selected {
                        Style::default()
                            .fg(theme.accent)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(theme.text)
                    };

                    ListItem::new(format!("{prefix}{name}")).style(style)
                })
                .collect();

            let list = List::new(items).block(
                Block::default()
                    .title(format!(" {heading} "))
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(theme.border)),
            );

            let mut list_state =
                ListState::default().with_selected((!entries.is_empty()).then_some(app.selected));

            frame.render_stateful_widget(list, columns[0], &mut list_state);

            // Player information.
            let album_count: usize = music.values().map(|albums| albums.len()).sum();

            let playing = app.now_playing.as_deref().unwrap_or("Nothing playing");
            let visualizer_levels = audio.visualizer_bars(48);

            let player_sections = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(8), Constraint::Length(3)])
                .split(columns[1]);

            // Prioritize the title when vertical space is limited. Wrapped titles
            // need room; statistics are secondary and can disappear on short screens.
            let info = format!(
                "Repeat: {}  |  Shuffle: {}\nStatus: {}\nArt discovery: {} [Shift+O]\n\nNOW PLAYING\n{}\n\nSPECTRUM",
                app.repeat_mode.label(),
                app.shuffle_mode.label(),
                playback_status,
                if !online { "OFF".to_string() } else if !needs_online { "ON".to_string() } else if art_job.is_some() { format!("ON · attempt {} · searching", failures.saturating_add(1)) } else if art_error { format!("ON · attempt {} · in {}s", failures.saturating_add(1), cooldown.saturating_duration_since(std::time::Instant::now()).as_secs().saturating_add(1)) } else { "ON · no cover found".to_string() },
                playing,
            );

            let mut info_lines: Vec<Line> = info.lines().map(Line::from).collect();
            // Four-row vertical bars make the visualizer read like a real spectrum,
            // while retaining the active theme's accent palette.
            for row in (0..4).rev() {
                let spectrum_spans = visualizer_levels.iter().enumerate().map(|(i, level)| {
                    let color = match i % 3 {
                        0 => theme.accent,
                        1 => theme.border,
                        _ => theme.muted,
                    };
                    let height = level.saturating_sub(row * 8).min(8);
                    let glyph = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"][height as usize];
                    Span::styled(glyph, Style::default().fg(color))
                }).collect::<Vec<_>>();
                info_lines.push(Line::from(spectrum_spans));
            }
            info_lines.push(Line::from(""));
            info_lines.push(Line::from(format!("QUEUE: {} track(s)", app.queue.len())));
            for (index, queued) in app.queue.iter().take(3).enumerate() {
                if let Some(song) = queued_song(&music, queued) {
                    info_lines.push(Line::from(format!("{}. {} — {}", index + 1, song.artist, song.title)));
                }
            }
            if let Some(name) = &app.active_playlist {
                info_lines.push(Line::from(format!("ACTIVE PLAYLIST: {name}")));
            }
            if !app.playlist_up_next.is_empty() {
                info_lines.push(Line::from(format!("PLAYLIST UP NEXT: {}", app.playlist_up_next.len())));
            }
            if app.queue.len() > 3 {
                info_lines.push(Line::from(format!("... and {} more", app.queue.len() - 3)));
            }
            if player_sections[0].height >= 22 {
                info_lines.push(Line::from(""));
                info_lines.push(Line::from(format!("Artists: {}", music.len())));
                info_lines.push(Line::from(format!("Albums: {}", album_count)));
                info_lines.push(Line::from(format!("Tracks: {}", songs.len())));
            }

            let details = Paragraph::new(Text::from(info_lines))
                .wrap(ratatui::widgets::Wrap { trim: false })
                .style(Style::default().fg(theme.text))
                .block(
                    Block::default()
                        .title(" AUDRUNE PLAYER ")
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(theme.border)),
                );

            let area = player_sections[0];
            if let Some(cover) = cover.as_mut().filter(|_| {
                area.width >= 48
                    && area.height >= 12
                    && !app.show_help
                    && !show_themes
                    && manager.is_none()
                    && pending_import.is_none()
                    && pending_delete.is_none()
                    && app.naming_playlist.is_none()
                    && app.pending_playlist_action.is_none()
            }) {
                let panels =
                    Layout::horizontal([Constraint::Min(24), Constraint::Length(24)]).split(area);
                frame.render_widget(details, panels[0]);
                let border = Block::default()
                    .title(" COVER ")
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(theme.border));
                let inner = border.inner(panels[1]);
                frame.render_widget(border, panels[1]);
                frame.render_stateful_widget(ratatui_image::StatefulImage::default(), inner, cover);
            } else {
                frame.render_widget(details, area);
            }

            // Live progress bar.
            let progress_bar = Gauge::default()
                .block(
                    Block::default()
                        .title(format!(" {} / {} ", elapsed_label, duration_label))
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(theme.border)),
                )
                .gauge_style(Style::default().fg(theme.accent).bg(theme.gauge))
                .ratio(progress)
                .label("");

            frame.render_widget(progress_bar, player_sections[1]);

            // One visible line inside the bordered footer (height = 3).
            // Choose text that fits the actual available inner width.
            let footer_width = sections[2].width.saturating_sub(2) as usize;
            let footer_options = [
                " ↑↓ Browse  Enter Play  X Random  A Queue  N Next  U Shuffle  T Repeat  ? Help ",
                " Enter Play  X Random  U Shuffle  ? Help ",
                " X Random  ? Help ",
                " ? Help ",
                "?",
            ];
            let footer_text = footer_options
                .iter()
                .find(|text| text.chars().count() <= footer_width)
                .copied()
                .unwrap_or("");
            let footer = Paragraph::new(footer_text)
                .style(Style::default().fg(theme.muted))
                .block(Block::default().borders(Borders::ALL));
            frame.render_widget(footer, sections[2]);

            if let Some(name) = &app.naming_playlist {
                let area = frame.area();
                let popup = ratatui::layout::Rect {
                    x: area.x + area.width.saturating_sub(58) / 2,
                    y: area.y + area.height.saturating_sub(5) / 2,
                    width: area.width.min(58),
                    height: area.height.min(5),
                };
                frame.render_widget(Clear, popup);
                let prompt = Paragraph::new(format!(
                    "Playlist name: {name}_\nEnter to save / Esc to cancel"
                ))
                .block(
                    Block::default()
                        .title(" NEW PLAYLIST ")
                        .borders(Borders::ALL),
                )
                .style(Style::default().fg(theme.accent));
                frame.render_widget(prompt, popup);
            }

            if let Some((name, action)) = &app.pending_playlist_action {
                let area = frame.area();
                let popup = ratatui::layout::Rect {
                    x: area.x + area.width.saturating_sub(64) / 2,
                    y: area.y + area.height.saturating_sub(5) / 2,
                    width: area.width.min(64),
                    height: area.height.min(5),
                };
                frame.render_widget(Clear, popup);
                let warning = match action {
                    PlaylistAction::Clear => {
                        format!("Empty playlist '{name}'?\nY: Confirm  N/Esc: Cancel")
                    }
                    PlaylistAction::Delete => format!(
                        "Delete playlist '{name}'? (Music is safe)\nY: Confirm  N/Esc: Cancel"
                    ),
                    PlaylistAction::RemoveSong(index) => format!(
                        "Remove song {} from playlist '{name}'?\nY: Confirm  N/Esc: Cancel",
                        index + 1
                    ),
                };
                let prompt = Paragraph::new(warning)
                    .wrap(ratatui::widgets::Wrap { trim: true })
                    .block(
                        Block::default()
                            .title(" CONFIRM PLAYLIST ACTION ")
                            .borders(Borders::ALL),
                    )
                    .style(Style::default().fg(theme.accent));
                frame.render_widget(prompt, popup);
            }

            if let Some((path, _, imported, duplicates)) = &pending_delete {
                let a = frame.area();
                let w = a.width.min(76);
                let h = a.height.min(9);
                let area = ratatui::layout::Rect {
                    x: a.x + (a.width - w) / 2,
                    y: a.y + (a.height - h) / 2,
                    width: w,
                    height: h,
                };
                frame.render_widget(Clear, area);
                let message = format!(
                    "Imported: {imported} | Duplicates skipped: {duplicates}
Delete original download?
{}

Y: permanently delete | N / Esc: keep",
                    path.display()
                );
                frame.render_widget(
                    Paragraph::new(message)
                        .wrap(ratatui::widgets::Wrap { trim: false })
                        .style(Style::default().fg(theme.text))
                        .block(
                            Block::default()
                                .title(" IMPORT COMPLETE ")
                                .borders(Borders::ALL)
                                .border_style(Style::default().fg(theme.border)),
                        ),
                    area,
                );
            }
            if let Some(path) = &pending_import {
                let a = frame.area();
                let w = a.width.min(76);
                let h = a.height.min(9);
                let area = ratatui::layout::Rect {
                    x: a.x + (a.width - w) / 2,
                    y: a.y + (a.height - h) / 2,
                    width: w,
                    height: h,
                };
                frame.render_widget(Clear, area);
                let message = format!(
                    "{}
Destination: {}

Y: import | N: skip session | I: ignore forever",
                    path.display(),
                    locations::destination()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|e| e.to_string())
                );
                frame.render_widget(
                    Paragraph::new(message)
                        .wrap(ratatui::widgets::Wrap { trim: false })
                        .style(Style::default().fg(theme.text))
                        .block(
                            Block::default()
                                .title(" NEW MUSIC DETECTED ")
                                .borders(Borders::ALL)
                                .border_style(Style::default().fg(theme.border)),
                        ),
                    area,
                );
            }
            if let Some(m) = &manager {
                m.draw(frame, theme);
            }
            if show_themes {
                let area = frame.area();
                let popup = ratatui::layout::Rect {
                    x: area.x + area.width.saturating_sub(48) / 2,
                    y: area.y + area.height.saturating_sub(18) / 2,
                    width: area.width.min(48),
                    height: area.height.min(18),
                };
                frame.render_widget(Clear, popup);
                let items = themes::THEMES
                    .iter()
                    .enumerate()
                    .map(|(i, t)| {
                        ListItem::new(format!(
                            "{} {}",
                            if i == theme_index { "▸" } else { " " },
                            t.name
                        ))
                        .style(Style::default().fg(t.accent))
                    })
                    .collect::<Vec<_>>();
                let list = List::new(items).block(
                    Block::default()
                        .title(" THEMES · Enter save / Esc cancel ")
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(theme.border)),
                );
                let mut state = ListState::default().with_selected(Some(theme_index));
                frame.render_stateful_widget(list, popup, &mut state);
            }
            if app.show_help {
                let area = frame.area();
                let popup = ratatui::layout::Rect {
                    x: area.x + area.width.saturating_sub(66) / 2,
                    y: area.y + area.height.saturating_sub(28) / 2,
                    width: area.width.min(66),
                    height: area.height.min(28),
                };
                frame.render_widget(Clear, popup);
                let help = Paragraph::new(concat!(
                    "↑/↓ or J/K    Browse library\n",
                    "→/← or L/H    Open / Back\n",
                    "Enter         Play selected track\n",
                    "Space         Pause / Resume\n",
                    "F / R         Seek forward / backward 10 seconds\n",
                    "A             Add selected song to queue\n",
                    "N             Play next queued / album track\n",
                    "C             Clear queue\n",
                    "T             Repeat: Off / Song / Album\n",
                    "U             Shuffle: Off / Album / Library\n",
                    "X             Play random song from library\n",
                    "P             Toggle playlists / library\n",
                    "M             Create and name a playlist\n",
                    "G             Add selected song to active playlist\n",
                    "E             Empty selected playlist (confirm)\n",
                    "D             Delete selected playlist (confirm)\n",
                    "Z             Remove highlighted playlist song\n",
                    "Enter         Open / play playlist tracks\n",
                    "S             Stop playback\n",
                    "Shift+L       Library locations
",
                    "B             Browse themes
",
                    "Shift+O       Toggle art discovery\n",
                    "Shift+K       Clear downloaded artwork cache\n",
                    "Q             Quit AUDRUNE\n",
                    "? or Esc      Close help",
                ))
                .wrap(ratatui::widgets::Wrap { trim: false })
                .style(Style::default().fg(theme.text))
                .block(
                    Block::default()
                        .title(" AUDRUNE HELP ")
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(theme.border)),
                );
                frame.render_widget(help, popup);
            }
        })?;

        // Redraw every 100 milliseconds.
        if !event::poll(Duration::from_millis(33))? {
            continue;
        }

        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                continue;
            }

            if let Some((name, action)) = app.pending_playlist_action.take() {
                if matches!(key.code, KeyCode::Char('y') | KeyCode::Char('Y')) {
                    match action {
                        PlaylistAction::Clear => match save_playlist(&playlist_dir, &name, &[]) {
                            Ok(()) => {
                                app.playlists.insert(name.clone(), Vec::new());
                                if matches!(&app.view, View::PlaylistSongs(current) if current == &name)
                                {
                                    app.selected = 0;
                                }
                                app.status = format!("Emptied playlist: {name}");
                            }
                            Err(err) => app.status = format!("Playlist clear error: {err}"),
                        },
                        PlaylistAction::RemoveSong(index) => {
                            if let Some(paths) = app.playlists.get(&name) {
                                if index < paths.len() {
                                    let mut updated = paths.clone();
                                    updated.remove(index);
                                    match save_playlist(&playlist_dir, &name, &updated) {
                                        Ok(()) => {
                                            let remaining = updated.len();
                                            app.playlists.insert(name.clone(), updated);
                                            app.selected = if remaining == 0 {
                                                0
                                            } else {
                                                app.selected.min(remaining - 1)
                                            };
                                            app.status = format!(
                                                "Removed song from {name} (music untouched)"
                                            );
                                        }
                                        Err(err) => {
                                            app.status = format!("Playlist save error: {err}")
                                        }
                                    }
                                } else {
                                    app.status = "Song no longer exists in playlist".into();
                                }
                            }
                        }
                        PlaylistAction::Delete => {
                            match fs::remove_file(playlist_dir.join(format!("{name}.m3u8"))) {
                                Ok(()) => {
                                    app.playlists.remove(&name);
                                    if app.active_playlist.as_deref() == Some(name.as_str()) {
                                        app.active_playlist = None;
                                    }
                                    if matches!(&app.view, View::PlaylistSongs(current) if current == &name)
                                    {
                                        app.view = View::Playlists;
                                    }
                                    app.selected = 0;
                                    app.status =
                                        format!("Deleted playlist: {name} (music untouched)");
                                }
                                Err(err) => app.status = format!("Playlist delete error: {err}"),
                            }
                        }
                    }
                } else {
                    app.status = "Playlist action canceled".into();
                }
                continue;
            }

            if let Some(name) = &mut app.naming_playlist {
                match key.code {
                    KeyCode::Esc => app.naming_playlist = None,
                    KeyCode::Backspace => {
                        name.pop();
                    }
                    KeyCode::Char(ch) if !ch.is_control() => {
                        name.push(ch);
                    }
                    KeyCode::Enter => {
                        let proposed = name.trim().to_owned();
                        app.naming_playlist = None;
                        if !valid_playlist_name(&proposed) {
                            app.status = "Invalid playlist name".into();
                        } else if app.playlists.contains_key(&proposed)
                            || playlist_dir.join(format!("{proposed}.m3u8")).exists()
                        {
                            app.status = "Playlist already exists".into();
                        } else {
                            match save_playlist(&playlist_dir, &proposed, &[]) {
                                Ok(()) => {
                                    app.playlists.insert(proposed.clone(), Vec::new());
                                    app.active_playlist = Some(proposed.clone());
                                    app.status = format!("Created playlist: {proposed}");
                                }
                                Err(err) => app.status = format!("Save error: {err}"),
                            }
                        }
                    }
                    _ => {}
                }
                continue;
            }

            if let Some((path, original, _, _)) = &pending_delete {
                match key.code {
                    KeyCode::Char('y') | KeyCode::Char('Y') => {
                        use std::os::unix::fs::MetadataExt;
                        app.status = match fs::symlink_metadata(path).and_then(|now| {
                            if !now.is_file()
                                || now.dev() != original.dev()
                                || now.ino() != original.ino()
                                || now.len() != original.len()
                                || now.modified()? != original.modified()?
                            {
                                return Err(io::Error::other("Download changed; keeping original"));
                            }
                            fs::remove_file(path)
                        }) {
                            Ok(()) => "Original download deleted.".into(),
                            Err(e) => format!("Download not deleted: {e}"),
                        };
                        pending_delete = None;
                    }
                    KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Enter => {
                        pending_delete = None;
                    }
                    _ => {}
                }
                continue;
            }
            if let Some(path) = pending_import.clone() {
                match key.code {
                    KeyCode::Char('y') | KeyCode::Char('Y') => {
                        let original = fs::symlink_metadata(&path).ok();
                        let (tx, rx) = std::sync::mpsc::channel();
                        let source = path.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(
                                locations::destination()
                                    .and_then(|d| importer::import(&source, &d)),
                            );
                        });
                        import_job = Some((path.clone(), original, rx));
                        app.status = "Importing music and checking duplicates...".into();
                        pending_import = None;
                    }
                    KeyCode::Char('i') | KeyCode::Char('I') => {
                        app.status = match importer::ignore_forever(&path) {
                            Ok(()) => "Download ignored permanently".into(),
                            Err(e) => format!("Could not save ignore preference: {e}"),
                        };
                        seen_imports.insert(path);
                        pending_import = None;
                    }
                    KeyCode::Char('n') | KeyCode::Esc => {
                        seen_imports.insert(path);
                        pending_import = None;
                    }
                    _ => {}
                }
                continue;
            }
            if let Some(m) = &mut manager {
                let (close, refresh) = m.key(key.code);
                if close {
                    manager = None;
                }
                if refresh {
                    refresh_library!();
                }
                continue;
            }
            if show_themes {
                match key.code {
                    KeyCode::Up | KeyCode::Char('k') => {
                        theme_index =
                            (theme_index + themes::THEMES.len() - 1) % themes::THEMES.len()
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        theme_index = (theme_index + 1) % themes::THEMES.len()
                    }
                    KeyCode::Enter => {
                        app.status = match themes::save(theme_index) {
                            Ok(()) => format!("Theme: {}", themes::THEMES[theme_index].name),
                            Err(e) => format!("Theme save error: {e}"),
                        };
                        show_themes = false;
                    }
                    KeyCode::Esc => {
                        theme_index = themes::load();
                        show_themes = false;
                    }
                    _ => {}
                }
                continue;
            }
            if app.show_help {
                if matches!(key.code, KeyCode::Char('?') | KeyCode::Esc) {
                    app.show_help = false;
                }
                continue;
            }

            match key.code {
                KeyCode::Char('?') => app.show_help = true,
                KeyCode::Char('b') => show_themes = true,
                KeyCode::Char('K') => {
                    app.status = if online || art_job.is_some() {
                        "Disable art discovery and wait for downloads before clearing cache".into()
                    } else {
                        match artwork::clear_cache() {
                            Ok(n) => {
                                failures = 0;
                                cooldown = std::time::Instant::now();
                                retry_after.clear();
                                artwork_path = None;
                                media_art_refresh = true;
                                format!("Cleared {n} cached covers")
                            }
                            Err(e) => e.to_string(),
                        }
                    };
                }
                KeyCode::Char('O') => match artwork::set_online(!online) {
                    Ok(()) => {
                        online = !online;
                        failures = 0;
                        cooldown = std::time::Instant::now();
                        retry_after.clear();
                        app.status = if online {
                            "Art discovery enabled (MusicBrainz / Cover Art Archive)".into()
                        } else {
                            "Art discovery disabled".into()
                        };
                    }
                    Err(e) => app.status = e.to_string(),
                },
                KeyCode::Char('L') => match manager::Manager::new() {
                    Ok(m) => manager = Some(m),
                    Err(e) => app.status = e.to_string(),
                },
                KeyCode::Char('q') | KeyCode::Esc => break,

                KeyCode::Up | KeyCode::Char('k') => {
                    app.up();
                }

                KeyCode::Down | KeyCode::Char('j') => {
                    app.down(entries.len());
                }

                KeyCode::Right | KeyCode::Char('l') => {
                    app.enter(&entries);
                }

                KeyCode::Left | KeyCode::Backspace | KeyCode::Char('h') => {
                    app.back();
                }

                KeyCode::Enter => match &app.view {
                    View::Playlists => {
                        if let Some(name) = entries.get(app.selected) {
                            app.active_playlist = Some(name.clone());
                            app.view = View::PlaylistSongs(name.clone());
                            app.selected = 0;
                        }
                    }
                    View::PlaylistSongs(name) => {
                        let name = name.clone();
                        let selected = app.selected;
                        play_playlist_from(&mut app, &mut audio, &music, &name, selected);
                    }
                    View::Songs(artist, album) => {
                        let index = app.selected;
                        if let Some(song) = music[artist][album].get(index) {
                            app.playlist_up_next.clear();
                            app.playlist_playing = false;
                            start_track(&mut app, &mut audio, song, index);
                        }
                    }
                    _ => app.enter(&entries),
                },

                KeyCode::Char(' ') => {
                    if app.now_playing.is_some() && !audio.is_finished() {
                        audio.toggle_pause();
                    }
                }

                KeyCode::Char('f') => {
                    if app.now_playing.is_some() && !audio.is_finished() {
                        if let Err(error) = audio.seek_forward() {
                            app.status = format!("Seek error: {error}");
                        }
                    }
                }

                KeyCode::Char('r') => {
                    if app.now_playing.is_some() && !audio.is_finished() {
                        if let Err(error) = audio.seek_backward() {
                            app.status = format!("Seek error: {error}");
                        }
                    }
                }

                // Add the selected song to the end of the queue.
                KeyCode::Char('p') => {
                    if matches!(app.view, View::Playlists | View::PlaylistSongs(_)) {
                        app.view = View::Artists;
                    } else {
                        app.view = View::Playlists;
                    }
                    app.selected = 0;
                }

                KeyCode::Char('m') => {
                    app.naming_playlist = Some(String::new());
                }

                // E empties the saved playlist, D deletes its .m3u8 file.
                // Both actions require confirmation; neither deletes music files.
                KeyCode::Char('e') | KeyCode::Char('d') => {
                    let target = match &app.view {
                        View::PlaylistSongs(name) => Some(name.clone()),
                        View::Playlists => entries.get(app.selected).cloned(),
                        _ => None,
                    };
                    if let Some(name) = target.filter(|n| app.playlists.contains_key(n)) {
                        let action = if key.code == KeyCode::Char('e') {
                            PlaylistAction::Clear
                        } else {
                            PlaylistAction::Delete
                        };
                        app.pending_playlist_action = Some((name, action));
                    } else {
                        app.status = "Select a playlist first (press P)".into();
                    }
                }

                // Remove only the highlighted entry from a saved playlist.
                // This does not delete the audio file or change the temporary queue.
                KeyCode::Char('z') => {
                    if let View::PlaylistSongs(name) = &app.view {
                        if app
                            .playlists
                            .get(name)
                            .is_some_and(|paths| app.selected < paths.len())
                        {
                            app.pending_playlist_action =
                                Some((name.clone(), PlaylistAction::RemoveSong(app.selected)));
                        } else {
                            app.status = "No playlist song selected".into();
                        }
                    } else {
                        app.status = "Open a playlist and highlight a song first".into();
                    }
                }

                KeyCode::Char('g') => {
                    if let (Some(name), View::Songs(artist, album)) =
                        (&app.active_playlist, &app.view)
                    {
                        if let Some(song) = music
                            .get(artist)
                            .and_then(|albums| albums.get(album))
                            .and_then(|songs| songs.get(app.selected))
                        {
                            let name = name.clone();
                            if let Some(paths) = app.playlists.get(&name) {
                                let mut updated = paths.clone();
                                updated.push(song.path.clone());
                                match save_playlist(&playlist_dir, &name, &updated) {
                                    Ok(()) => {
                                        app.playlists.insert(name.clone(), updated);
                                        app.status = format!("Added to {name}");
                                    }
                                    Err(err) => app.status = format!("Save error: {err}"),
                                }
                            }
                        }
                    } else {
                        app.status = "Open a song and select/create a playlist first".into();
                    }
                }

                KeyCode::Char('a') => {
                    if let View::Songs(artist, album) = &app.view {
                        if music
                            .get(artist)
                            .and_then(|albums| albums.get(album))
                            .and_then(|tracks| tracks.get(app.selected))
                            .is_some()
                        {
                            app.queue.push_back(PlayingTrack {
                                artist: artist.clone(),
                                album: album.clone(),
                                index: app.selected,
                            });
                            app.status = format!("Queued {} track(s)", app.queue.len());
                        }
                    }
                }

                // Skip to the next queued song, or continue album playback.
                KeyCode::Char('n') => {
                    if app.playing_track.is_some()
                        || !app.queue.is_empty()
                        || !app.playlist_up_next.is_empty()
                    {
                        advance(&mut app, &mut audio, &music);
                    }
                }

                KeyCode::Char('c') => {
                    app.queue.clear();
                    app.status = "Queue cleared".into();
                }

                KeyCode::Char('t') => {
                    app.repeat_mode = app.repeat_mode.next();
                }

                KeyCode::Char('u') => {
                    app.shuffle_mode = app.shuffle_mode.next();
                }

                // Start a random song immediately, without changing shuffle or queue.
                KeyCode::Char('x') => {
                    let all_tracks: Vec<PlayingTrack> = music
                        .iter()
                        .flat_map(|(artist, albums)| {
                            albums.iter().flat_map(move |(album, tracks)| {
                                (0..tracks.len()).map(move |index| PlayingTrack {
                                    artist: artist.clone(),
                                    album: album.clone(),
                                    index,
                                })
                            })
                        })
                        .collect();

                    if all_tracks.is_empty() {
                        app.status = "Music library is empty".into();
                    } else {
                        let selected = &all_tracks[random_index(all_tracks.len())];
                        if let Some(song) = queued_song(&music, selected) {
                            app.playlist_up_next.clear();
                            app.playlist_playing = false;
                            start_track(&mut app, &mut audio, song, selected.index);
                        }
                    }
                }

                KeyCode::Char('s') => {
                    audio.stop();
                    app.status = "Stopped".into();
                    app.now_playing = None;
                    app.playing_track = None;
                    app.playlist_up_next.clear();
                    app.playlist_playing = false;
                }

                _ => {}
            }
        }
    }

    Ok(())
}
