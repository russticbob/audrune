mod artwork;
mod choochoo;
mod equalizer;
mod freedoom;
mod goingup;
mod importer;
mod library;
mod locations;
mod manager;
mod mayor;
mod mpris;
mod platform;
mod player;
mod roast;
mod themes;

use clap::Parser;

#[derive(Debug, Parser)]
#[command(name = "audrune", version, about = "A terminal music player")]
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
    #[arg(long, hide = true, value_parser = ["me"], conflicts_with_all = ["import", "add_library", "remove_library", "list_libraries", "hurtmeplenty", "freedoom_worker", "mayor", "mayor_worker", "choochoo", "choochoo_worker", "onemoreturn", "onemoreturn_worker", "goingup", "goingup_worker", "lootgoblin", "lootgoblin_worker"])]
    roast: Option<String>,
    #[arg(long, hide = true)]
    hurtmeplenty: bool,
    #[arg(long, hide = true)]
    freedoom_worker: bool,
    #[arg(long, hide = true, conflicts_with_all = ["hurtmeplenty", "freedoom_worker", "mayor_worker", "import", "add_library", "remove_library", "list_libraries"])]
    mayor: bool,
    #[arg(long, hide = true)]
    mayor_worker: bool,
    #[arg(long, hide = true, conflicts_with_all = ["hurtmeplenty", "freedoom_worker", "mayor", "mayor_worker", "choochoo_worker", "import", "add_library", "remove_library", "list_libraries"])]
    choochoo: bool,
    #[arg(long, hide = true)]
    choochoo_worker: bool,
    #[arg(long, hide = true, conflicts_with_all = ["hurtmeplenty", "freedoom_worker", "mayor", "mayor_worker", "choochoo", "choochoo_worker", "onemoreturn_worker", "import", "add_library", "remove_library", "list_libraries"])]
    onemoreturn: bool,
    #[arg(long, hide = true)]
    onemoreturn_worker: bool,
    #[arg(long, hide = true, conflicts_with_all = ["hurtmeplenty", "freedoom_worker", "mayor", "mayor_worker", "choochoo", "choochoo_worker", "onemoreturn", "onemoreturn_worker", "goingup_worker", "import", "add_library", "remove_library", "list_libraries"])]
    goingup: bool,
    #[arg(long, hide = true)]
    goingup_worker: bool,
    #[arg(long, hide = true, conflicts_with_all = ["hurtmeplenty", "freedoom_worker", "mayor", "mayor_worker", "choochoo", "choochoo_worker", "onemoreturn", "onemoreturn_worker", "goingup", "goingup_worker", "lootgoblin_worker", "import", "add_library", "remove_library", "list_libraries"])]
    lootgoblin: bool,
    #[arg(long, hide = true)]
    lootgoblin_worker: bool,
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
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Clear, Gauge, List, ListItem, ListState, Paragraph},
};

const SPECTRUM_BANDS: usize = 48;

// Use shared layout geometry for the spectrum, cover and game frame.
fn library_player_areas(area: Rect, expanded_game: bool) -> (Rect, Rect) {
    let (direction, library_percent) = if area.width < 110 {
        (Direction::Vertical, if expanded_game { 20 } else { 35 })
    } else {
        (Direction::Horizontal, if expanded_game { 30 } else { 60 })
    };
    let panels = Layout::default().direction(direction)
        .constraints([Constraint::Percentage(library_percent), Constraint::Percentage(100 - library_percent)])
        .split(area);
    (panels[0], panels[1])
}

fn player_panel_areas(area: Rect, show_cover: bool, expanded_game: bool) -> (Rect, Option<Rect>) {
    if show_cover {
        let width = if expanded_game {
            ((u32::from(area.width) * 70 / 100) as u16)
                .max(24).min(area.width.saturating_sub(24))
        } else { 24 };
        let panels = Layout::horizontal([Constraint::Min(24), Constraint::Length(width)]).split(area);
        (panels[0], Some(panels[1]))
    } else {
        (area, None)
    }
}

// Keep the FFT and smoothing at a fixed resolution. Combine neighboring
// frequency bands into display columns when the pane is too narrow.
fn fit_spectrum(levels: &[u8], inner_width: u16) -> Vec<u8> {
    let columns = levels.len().min(usize::from(inner_width));
    (0..columns)
        .map(|i| {
            let start = i * levels.len() / columns;
            let end = (i + 1) * levels.len() / columns;
            levels[start..end].iter().copied().max().unwrap_or(0)
        })
        .collect()
}

#[cfg(test)]
mod spectrum_layout_tests {
    use super::*;

    #[test]
    fn spectrum_fits_player_pane_with_or_without_cover() {
        let levels = vec![16; SPECTRUM_BANDS];
        for terminal_width in [40, 80, 109, 110, 120, 140, 160, 180, 240, 300] {
            let area = Rect::new(0, 0, terminal_width, 32);
            let (_, player) = library_player_areas(area, false);
            for cover in [false, true] {
                let (details, artwork) = player_panel_areas(player, cover && player.width >= 48, false);
                let inner = Block::default().borders(Borders::ALL).inner(details);
                let bars = fit_spectrum(&levels, inner.width);
                assert_eq!(bars.len(), SPECTRUM_BANDS.min(usize::from(inner.width)));
                assert!(bars.iter().all(|&level| level == 16));
                if let Some(artwork) = artwork {
                    assert_eq!(artwork.width, 24);
                    assert_eq!(details.width + artwork.width, player.width);
                }
            }
        }
    }

    #[test]
    fn expanded_game_uses_more_space_without_wrapping_spectrum() {
        for width in [60, 80, 109, 110, 120, 160, 240, 300] {
            let area = Rect::new(0, 0, width, 32);
            let (_, compact) = library_player_areas(area, false);
            let (_, expanded) = library_player_areas(area, true);
            let (details, artwork) = player_panel_areas(expanded, expanded.width >= 48, true);
            let artwork = artwork.unwrap();
            assert!(artwork.width >= 24 && details.width >= 24);
            assert_eq!(details.width + artwork.width, expanded.width);
            if compact.width >= 48 && expanded.width > 48 { assert!(artwork.width > 24); }
            let inner = Block::default().borders(Borders::ALL).inner(details);
            assert!(fit_spectrum(&[16; SPECTRUM_BANDS], inner.width).len() <= usize::from(inner.width));
        }
    }

    #[test]
    fn spectrum_preserves_frequency_peaks_when_compacted() {
        let mut levels = vec![0; SPECTRUM_BANDS];
        levels[0] = 21;
        levels[23] = 29;
        levels[47] = 32;
        let bars = fit_spectrum(&levels, 13);
        assert_eq!(bars.len(), 13);
        assert_eq!(bars[0], 21);
        assert!(bars.contains(&29));
        assert_eq!(bars[12], 32);
        assert_eq!(fit_spectrum(&levels, 80), levels);
        assert!(fit_spectrum(&levels, 0).is_empty());
        assert!(fit_spectrum(&[], 10).is_empty());
    }
}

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
    if cli.choochoo_worker { return choochoo::worker(freedoom::GameKind::Train); }
    if cli.onemoreturn_worker { return choochoo::worker(freedoom::GameKind::Civ); }
    if cli.goingup_worker { return goingup::worker(); }
    if cli.lootgoblin_worker { return choochoo::worker(freedoom::GameKind::Flare); }
    if cli.mayor_worker { return mayor::worker(); }
    if cli.freedoom_worker {
        return freedoom::worker();
    }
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
    let (songs, user_count) = library::scan_music_with_user_count(&roots);
    let roast_requested = cli.roast.is_some();
    // Preserve text output for scripts and pipes. Interactive invocations
    // get a startup screen and then enter the regular player.
    if roast_requested {
        use std::io::IsTerminal;
        if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            roast::print(&songs[..user_count]);
            return Ok(());
        }
    }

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

    let result = (|| {
        if roast_requested {
            roast::show(&mut terminal, &songs[..user_count])?;
            terminal.clear()?;
        }
        run(&mut terminal, &songs, picker, if cli.lootgoblin { Some(freedoom::GameKind::Flare) } else if cli.goingup { Some(freedoom::GameKind::Tower) } else if cli.onemoreturn { Some(freedoom::GameKind::Civ) } else if cli.choochoo { Some(freedoom::GameKind::Train) } else if cli.mayor { Some(freedoom::GameKind::Mayor) } else if cli.hurtmeplenty { Some(freedoom::GameKind::Doom) } else { None })
    })();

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
    platform::music_dir().unwrap_or_else(|| PathBuf::from("Music"))
        .join("Playlists")
}

fn valid_playlist_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\n', '\r'])
        && platform::valid_filename(name)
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

type AlbumKey = (String, String);
type ArtResult = Result<Option<image::DynamicImage>, artwork::FetchError>;

#[derive(Clone, Copy)]
enum ArtRetryKind {
    Transient,
    Provider,
    Missing,
}

struct ArtRetry {
    failures: u32,
    until: std::time::Instant,
    kind: ArtRetryKind,
}

impl ArtRetry {
    fn after_error(previous: Option<&Self>, error: artwork::FetchError, now: std::time::Instant) -> Self {
        let failures = previous.map_or(0, |r| r.failures);
        let (failures, delay, kind) = match error {
            artwork::FetchError::Transient => {
                let failures = failures.saturating_add(1);
                let delay = Duration::from_secs(10 * (1u64 << failures.saturating_sub(1).min(4)));
                (failures, delay, ArtRetryKind::Transient)
            }
            artwork::FetchError::Deferred(delay) => (failures, delay, ArtRetryKind::Provider),
        };
        Self { failures, until: now.checked_add(delay).unwrap_or(now), kind }
    }

    fn missing(now: std::time::Instant) -> Self {
        Self { failures: 0, until: now + Duration::from_secs(3600), kind: ArtRetryKind::Missing }
    }
}

#[cfg(test)]
mod art_retry_tests {
    use super::*;

    #[test]
    fn transient_backoff_is_short_and_bounded() {
        let now = std::time::Instant::now();
        let mut previous = None;
        for delay in [10, 20, 40, 80, 160, 160] {
            let retry = ArtRetry::after_error(previous.as_ref(), artwork::FetchError::Transient, now);
            assert_eq!(retry.until.duration_since(now).as_secs(), delay);
            previous = Some(retry);
        }
    }

    #[test]
    fn provider_deferral_does_not_inflate_album_failure_count() {
        let now = std::time::Instant::now();
        let failed = ArtRetry::after_error(None, artwork::FetchError::Transient, now);
        let deferred = ArtRetry::after_error(Some(&failed), artwork::FetchError::Deferred(Duration::from_secs(60)), now);
        assert_eq!(deferred.failures, 1);
        assert_eq!(deferred.until.duration_since(now).as_secs(), 60);
        assert_eq!(ArtRetry::missing(now).until.duration_since(now).as_secs(), 3600);
        let fresh_album = ArtRetry::after_error(None, artwork::FetchError::Transient, now);
        assert_eq!(fresh_album.failures, 1);
    }
}

fn run(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    songs: &[library::Song],
    picker: ratatui_image::picker::Picker,
    game_kind: Option<freedoom::GameKind>,
) -> io::Result<()> {
    let game_name = game_kind.map_or("Game", |kind| kind.title());
    let game_graphics_supported = freedoom::supports_graphics(picker.protocol_type());
    let native_kitty_video = matches!(picker.protocol_type(), ratatui_image::picker::ProtocolType::Kitty)
        && !picker.tmux_detected();
    let native_sixel_video = cfg!(windows)
        && matches!(picker.protocol_type(), ratatui_image::picker::ProtocolType::Sixel)
        && !picker.tmux_detected();
    let pixel_mouse = !picker.tmux_detected() && (native_kitty_video || std::env::var("TERM").is_ok_and(|term|term.starts_with("foot")));
    let mut kitty_video = freedoom::KittyVideo::default();
    let mut game = None;
    let mut game_focused = false;
    let mut game_expanded = game_kind.is_some_and(freedoom::GameKind::is_mouse);
    let mut game_warning = false;
    let mut game_keyboard = freedoom::GameKeyboard::default();
    let mut game_input: Option<freedoom::GameInput> = None;
    let mut game_error: Option<String> = None;
    let mut game_image: Option<ratatui_image::protocol::StatefulProtocol> = None;
    let mut game_frame: Option<image::DynamicImage> = None;
    let mut game_frame_dirty = false;
    let mut game_image_area: Option<(Rect, bool)> = None;
    if let Some(kind) = game_kind {
        if !game_graphics_supported {
            game_error = Some("This terminal does not report Kitty or Sixel graphics support. Try Kitty or foot with graphics enabled. Music playback remains available.".into());
            game_warning = true;
        } else {
            match freedoom::Game::start(kind) {
                Ok(started) => { game = Some(started); game_focused = true; }
                Err(error) => { game_error = Some(error.to_string()); game_warning = true; }
            }
        }
    }
    let mut artwork_path: Option<PathBuf> = None;
    let mut artwork_album: Option<(String, String)> = None;
    let mut cover = None;
    let mut online = artwork::online_enabled();
    let artwork_client = std::sync::Arc::new(artwork::ArtworkClient::new());
    let mut art_jobs = std::collections::HashMap::<AlbumKey, std::sync::mpsc::Receiver<ArtResult>>::new();
    let mut retry_after = std::collections::HashMap::<AlbumKey, ArtRetry>::new();
    let mut needs_online = false;
    let mut media_art_track: Option<PathBuf> = None;
    let mut media_art_url: Option<String> = None;
    let mut media_art_refresh = true;
    let mut songs = songs.to_vec();
    let mut music = build_music(&songs);
    let mut app = App::new();
    let mut theme_index = themes::load();
    let mut show_themes = false;
    let mut show_eq = false;
    let mut eq_selected = 0;
    let mut pending_import: Option<PathBuf> = None;
    let mut pending_delete: Option<(PathBuf, platform::OriginalDownload, importer::ImportResult)> = None;
    let mut import_job = None::<(
        PathBuf,
        Option<platform::OriginalDownload>,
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

    let mut eq_settings = audio.eq_settings();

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
                        let extras = result.preserved_entries;
                        let retained = result.retained_entries;
                        if result.has_processed_audio() {
                            if let Some(meta) = original {
                                pending_delete = Some((path.clone(), meta, result));
                            }
                        }
                        if n > 0 {
                            refresh_library!();
                        }
                        format!("Imported {n}; skipped {duplicates} duplicates; preserved {extras} extras; {retained} unprocessed.")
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
            && !show_eq
            && !game_focused
            && !game_warning
            && !app.show_help
            && app.naming_playlist.is_none()
            && app.pending_playlist_action.is_none()
        {
            next_import_scan = std::time::Instant::now() + Duration::from_secs(5);
            if let Some(downloads) = platform::downloads_dir() {
                if let Ok(paths) = importer::candidates(&downloads) {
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

        let playback_status = if let Some(notice) = audio.stream_notice() {
            notice.to_owned()
        } else if app.now_playing.is_none() {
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
        // An album is submitted at most once at a time. A second worker lets
        // a newly selected album use MusicBrainz while the previous one waits
        // for the archive, without creating an unbounded request queue.
        let completed: Vec<_> = art_jobs.iter().filter_map(|(key, rx)| {
            match rx.try_recv() {
                Ok(result) => Some((key.clone(), result)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) =>
                    Some((key.clone(), Err(artwork::FetchError::Transient))),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            }
        }).collect();
        for (key, result) in completed {
            art_jobs.remove(&key);
            if !online {
                continue;
            }
            let now = std::time::Instant::now();
            match result {
                Ok(Some(img)) => {
                    retry_after.remove(&key);
                    if needs_online && artwork_album.as_ref() == Some(&key) {
                        cover = Some(picker.new_resize_protocol(img));
                        needs_online = false;
                        media_art_refresh = true;
                    }
                }
                Ok(None) => {
                    retry_after.insert(key, ArtRetry::missing(now));
                }
                Err(error) => {
                    let retry = ArtRetry::after_error(retry_after.get(&key), error, now);
                    artwork::diagnostic(&format!("Album retry in {}s", retry.until.saturating_duration_since(now).as_secs()));
                    retry_after.insert(key, retry);
                }
            }
        }
        if online && needs_online && art_jobs.len() < 2 {
            if let (Some(s), Some(key)) = (song, artwork_album.as_ref()) {
                if !art_jobs.contains_key(key) && retry_after.get(key)
                    .is_none_or(|retry| std::time::Instant::now() >= retry.until)
                {
                    let (tx, rx) = std::sync::mpsc::channel();
                    art_jobs.insert(key.clone(), rx);
                    let client = artwork_client.clone();
                    let artist = s.artist.clone();
                    let album = s.album.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(client.fetch(&artist, &album));
                    });
                }
            }
        }
        let art_status = if !online {
            "OFF".to_string()
        } else if !needs_online {
            "ON".to_string()
        } else if let Some(key) = artwork_album.as_ref() {
            let retry = retry_after.get(key);
            let attempt = retry.map_or(1, |r| r.failures.saturating_add(1));
            if art_jobs.contains_key(key) {
                format!("ON · attempt {attempt} · searching")
            } else if let Some(retry) = retry.filter(|r| r.until > std::time::Instant::now()) {
                let seconds = retry.until.saturating_duration_since(std::time::Instant::now()).as_secs().saturating_add(1);
                match retry.kind {
                    ArtRetryKind::Transient => format!("ON · attempt {attempt} · in {seconds}s"),
                    ArtRetryKind::Provider => format!("ON · provider busy · retry in {seconds}s"),
                    ArtRetryKind::Missing => "ON · no cover found".to_string(),
                }
            } else {
                "ON · queued".to_string()
            }
        } else {
            "ON".to_string()
        };
        if let Some(action) = game_input.as_ref().and_then(|input| input.action()) {
            match action {
                freedoom::GameAction::ToggleSize => game_expanded = !game_expanded,
                freedoom::GameAction::Music => {
                    game_input = None;
                    game_focused = false;
                }
                freedoom::GameAction::Close => {
                    game_input = None;
                    game_focused = false;
                    game_expanded = false;
                    game = None;
                    game_image = None;
                    game_frame = None;
                    game_image_area = None;
                }
            }
        }
        if game.as_ref().is_some_and(|g| g.ended()) {
            game_input = None;
            game = None;
            game_image = None;
            game_frame = None;
            game_image_area = None;
            game_focused = false;
            game_expanded = false;
            game_error = Some(format!("{game_name} stopped (engine exited)"));
        }
        if let Some(img) = game.as_ref().and_then(|g| g.frame()) {
            // Correct the original 320x200 pixel aspect ratio to 4:3.
            let img = if game_kind == Some(freedoom::GameKind::Doom) && img.width() * 5 == img.height() * 8 {
                image::imageops::resize(&img, img.width(), img.height() * 6 / 5, image::imageops::FilterType::Nearest)
            } else { img };
            game_frame = Some(image::DynamicImage::ImageRgb8(img));
            game_frame_dirty = true;
        }
        let game_controls = game.is_some() && game_focused
            && pending_import.is_none() && pending_delete.is_none()
            && manager.is_none() && !show_themes && !show_eq && !app.show_help
            && app.naming_playlist.is_none() && app.pending_playlist_action.is_none();
        if !game_controls {
            game_input = None;
        }
        // Do not pop/push the terminal keyboard protocol when Tab switches
        // focus. Held Tab then keeps its repeat/release semantics on Kitty.
        let game_keyboard_active = game_controls || (game.is_some() && game_kind.is_some_and(freedoom::GameKind::is_mouse));
        if game_keyboard.set_active(game_keyboard_active) {
            if let Some(game) = game.as_ref() { game.clear_keys(); }
        }
        if game_controls && game_input.is_none() {
            if let Some(game) = game.as_ref() {
                game_input = Some(game.start_input(game_keyboard.enhanced(),pixel_mouse));
            }
        }
        let theme = themes::THEMES[theme_index];
        let mut kitty_video_area = None;
        let mut game_mouse_area = None;
        terminal.draw(|frame| {
            if let Some(background) = theme.background() {
                frame.render_widget(Block::default().style(Style::default().bg(background)), frame.area());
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

            let expanded_game = game.is_some() && game_expanded;
            let (library_area, player_area) = library_player_areas(sections[1], expanded_game);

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

            frame.render_stateful_widget(list, library_area, &mut list_state);

            // Player information.
            let album_count: usize = music.values().map(|albums| albums.len()).sum();

            let playing = app.now_playing.as_deref().unwrap_or("Nothing playing");

            let player_sections = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(8), Constraint::Length(3)])
                .split(player_area);

            let area = player_sections[0];
            let show_cover = (cover.is_some() || game.is_some())
                && area.width >= 48
                && area.height >= 12
                && !game_warning
                && !app.show_help
                && !show_themes
                && !show_eq
                && manager.is_none()
                && pending_import.is_none()
                && pending_delete.is_none()
                && app.naming_playlist.is_none()
                && app.pending_playlist_action.is_none();
            let (details_area, artwork_area) = player_panel_areas(area, show_cover, expanded_game);
            let details_block = Block::default()
                .title(" AUDRUNE PLAYER ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(theme.border));
            let visualizer_levels = fit_spectrum(
                &audio.visualizer_bars(SPECTRUM_BANDS),
                details_block.inner(details_area).width,
            );

            // Prioritize the title when vertical space is limited. Wrapped titles
            // need room; statistics are secondary and can disappear on short screens.
            let info = format!(
                "Repeat: {}  |  Shuffle: {}\nStatus: {}\nArt discovery: {} [Shift+O]\n\nNOW PLAYING\n{}\n\nSPECTRUM",
                app.repeat_mode.label(),
                app.shuffle_mode.label(),
                playback_status,
                art_status,
                playing,
            );

            let mut info_lines: Vec<Line> = info.lines().map(Line::from).collect();
            if let Some(error) = &game_error {
                info_lines.insert(2, Line::from(format!("{game_name}: {error}")));
            } else if game.is_some() && !show_cover {
                info_lines.insert(2, Line::from(format!("{game_name}: {} enlarge · Tab music", freedoom::GAME_SIZE_KEY_LABEL)));
            } else if game_controls && game_kind == Some(freedoom::GameKind::Doom) && !game_keyboard.enhanced() {
                info_lines.insert(2, Line::from("Freedoom: limited keyboard support (try Kitty or foot)"));
            }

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
                .block(details_block);
            frame.render_widget(details, details_area);

            if let Some(artwork_area) = artwork_area {
                let border = Block::default()
                    .title(if game.is_some() {
                        format!(" {} · {} ", game_name.to_uppercase(), if game_expanded { format!("{} SHRINK", freedoom::GAME_SIZE_KEY_LABEL) } else if game_focused { format!("{} ENLARGE", freedoom::GAME_SIZE_KEY_LABEL) } else { "TAB".into() })
                    } else { " COVER ".to_string() })
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(if game_focused { theme.accent } else { theme.border }));
                let inner = border.inner(artwork_area);
                frame.render_widget(border, artwork_area);
                if game.is_some() {
                    if native_kitty_video {
                        if let Some(source) = &game_frame {
                            let resize = if game_expanded { ratatui_image::Resize::Scale(None) } else { ratatui_image::Resize::Fit(None) };
                            let size = resize.size_for(source, picker.font_size(), inner.into());
                            if size.width > 0 && size.height > 0 {
                                kitty_video_area = Some(Rect::new(
                                    inner.x + inner.width.saturating_sub(size.width) / 2,
                                    inner.y + inner.height.saturating_sub(size.height) / 2,
                                    size.width, size.height,
                                ));
                                game_mouse_area=kitty_video_area;
                            }
                        } else {
                            frame.render_widget(Paragraph::new(format!("Starting {game_name}…")).style(Style::default().fg(theme.text)), inner);
                        }
                    } else {
                    let geometry_changed = game_image_area != Some((inner, game_expanded));
                    let resize = if game_expanded { ratatui_image::Resize::Scale(None) } else { ratatui_image::Resize::Fit(None) };
                    if let Some(source) = &game_frame {
                        let size = resize.size_for(source, picker.font_size(), inner.into());
                        if size.width>0 && size.height>0 { game_mouse_area=Some(Rect::new(inner.x,inner.y,size.width,size.height)); }
                        if geometry_changed || game_frame_dirty || game_image.is_none() {
                            // Kitty virtual placements cache their dimensions. Reuse an ID only
                            // for video frames with the same geometry; a pane resize needs a
                            // fresh placement so subsequent rows are not clipped or skipped.
                            game_image = Some(if geometry_changed {
                                picker.new_resize_protocol(source.clone())
                            } else if let Some(previous) = game_image.take() {
                                ratatui_image::protocol::StatefulProtocol::new(
                                    source.clone(), picker.font_size(), Some(image::Rgba([0,0,0,255])),
                                    previous.protocol_type_owned(),
                                )
                            } else {
                                picker.new_resize_protocol(source.clone())
                            });
                            game_frame_dirty = false;
                            game_image_area = Some((inner, game_expanded));
                        }
                    }
                    if let Some(image) = &mut game_image {
                        if geometry_changed && std::env::var_os("AUDRUNE_GAME_DEBUG").is_some() {
                            freedoom::ui_debug(format_args!("[game display] pane={:?}, image={:?}, font={:?}, expanded={game_expanded}", inner, image.size_for(resize.clone(), inner.into()), picker.font_size()));
                        }
                        frame.render_stateful_widget(ratatui_image::StatefulImage::default().resize(resize), inner, image);
                        if native_sixel_video && !geometry_changed {
                            // Keep the previous opaque game image visible until the next
                            // Sixel DCS replaces it. Still images and pane changes retain
                            // the library's normal clearing behaviour.
                            if let Some(cell) = frame.buffer_mut().cell_mut((inner.x, inner.y)) {
                                if let Some(payload) = freedoom::sixel_video_payload(cell.symbol()).map(str::to_owned) {
                                    cell.set_symbol(&payload);
                                }
                            }
                        }
                        if let Some(Err(error)) = image.last_encoding_result() {
                            freedoom::ui_debug(format_args!("[game display] encode failed: {error}"));
                        }
                    } else {
                        frame.render_widget(Paragraph::new(format!("Starting {game_name}…")).style(Style::default().fg(theme.text)), inner);
                    }
                    }
                } else if let Some(cover) = cover.as_mut() {
                    frame.render_stateful_widget(ratatui_image::StatefulImage::default(), inner, cover);
                }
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
                " ↑↓ Browse  Enter Play  X Random  A Queue  N Next  U Shuffle  T Repeat  Shift+E EQ  ? Help ",
                " Enter Play  X Random  Shift+E EQ  ? Help ",
                " X Random  ? Help ",
                " ? Help ",
                "?",
            ];
            let game_options = if game_focused && game_kind == Some(freedoom::GameKind::Flare) {
                [" Hold Mouse Move/Attack  Esc Menu  F11 Size  Tab Music  F12 Close ", " Hold Mouse  Esc Menu  F11 Size  Tab Music  F12 Close ", " Mouse · F11 Size · Tab · F12 ", " F11 Tab F12 "]
            } else if game_focused && game_kind == Some(freedoom::GameKind::Tower) {
                [" Mouse Click/Drag  B Build  Shift+Tab Game Focus  F11 Size  Tab Music  F12 Close ", " Mouse  B Build  Shift+Tab Focus  F11 Size  Tab Music  F12 Close ", " Mouse  B Build  F11 Size  Tab Music  F12 Close ", " F11 Tab F12 "]
            } else if game_focused && game_kind.is_some_and(freedoom::GameKind::is_mouse) {
                [" Mouse Click / Drag / Scroll  F11 Size  Tab Music  F12 Close ", " Mouse Click/Drag  F11 Size  Tab Music  F12 Close ", " Mouse · F11 Size · Tab · F12 ", " F11 Tab F12 "]
            } else if game_focused && game_kind == Some(freedoom::GameKind::Mayor) {
                [" ↑↓←→ Move  Space Build  [ ] Tool  M Menu  V Speed  Z Zoom  S Save  F11 Size  Tab Music  F12 Close ",
                 " Arrows Move  Space Build  [ ] Tool  M Menu  V Speed  Z Zoom  S Save  F11 Size  Tab  F12 ",
                 " Arrows Move  Space Build  [ ] Tool  M Menu  F11 Size  Tab  F12 ",
                 " Arrows  Space  M Menu  F11  Tab  F12 "]
            } else if game_focused {
                [ " WASD Move  ←→ Turn  Space Fire  E Use  M Menu  [ ] Weapon  F11 Size  Tab Music  F12 Close ", " WASD Move  ←→ Turn  Space Fire  E Use  M Menu  [ ] Weapon  F11 Size  Tab  F12 ", " M Menu  [ ] Weapon  F11 Size  Tab Music  F12 Close ", " M Menu  [ ] Weapon  F12 " ]
            } else {
                [ " ↑↓ Browse  Enter Play  Space Pause  F11 Size  Tab Game  Shift+D Close ", " F11 Size  Tab Game  Shift+D Close ", " Tab Game  Shift+D Close ", " Tab " ]
            };
            let footer_options: &[&str] = if game.is_some() { &game_options } else { &footer_options };
            let footer_text = footer_options
                .iter()
                .map(|&text| {
                    if cfg!(windows) && game.is_some() {
                        std::borrow::Cow::Owned(text.replace("F11", freedoom::GAME_SIZE_KEY_LABEL))
                    } else {
                        std::borrow::Cow::Borrowed(text)
                    }
                })
                .find(|text| text.chars().count() <= footer_width)
                .unwrap_or_default();
            let footer = Paragraph::new(footer_text.as_ref())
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

            if let Some((path, _, result)) = &pending_delete {
                let a = frame.area();
                let w = a.width.min(76);
                let h = a.height.min(12);
                let area = ratatui::layout::Rect {
                    x: a.x + (a.width - w) / 2,
                    y: a.y + (a.height - h) / 2,
                    width: w,
                    height: h,
                };
                frame.render_widget(Clear, area);
                let warning = if result.retained_entries > 0 {
                    format!("WARNING: {} entries were not imported and will be lost if you delete the original. Keep it to preserve them.\n", result.retained_entries)
                } else {
                    String::new()
                };
                let message = format!(
                    "Imported: {} | Duplicates: {} | Extras preserved: {}\n{}\nDelete original download?\n{}\nY: permanently delete | N / Enter / Esc: keep",
                    result.imported, result.duplicates, result.preserved_entries,
                    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy(),
                    warning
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
                let popup_height = (themes::THEMES.len() as u16).saturating_add(2);
                let popup = ratatui::layout::Rect {
                    x: area.x + area.width.saturating_sub(48) / 2,
                    y: area.y + area.height.saturating_sub(popup_height) / 2,
                    width: area.width.min(48),
                    height: area.height.min(popup_height),
                };
                frame.render_widget(Clear, popup);
                if let Some(background) = theme.background() {
                    frame.render_widget(Block::default().style(Style::default().bg(background)), popup);
                }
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
            if show_eq {
                equalizer::draw(frame, theme, eq_settings, eq_selected);
            }
            if app.show_help {
                let area = frame.area();
                let popup = ratatui::layout::Rect {
                    x: area.x + area.width.saturating_sub(66) / 2,
                    y: area.y + area.height.saturating_sub(29) / 2,
                    width: area.width.min(66),
                    height: area.height.min(29),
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
                    "Shift+E       Equalizer\n",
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
            if game_warning {
                let a = frame.area();
                let w = a.width.min(64);
                let h = a.height.min(10);
                let popup = Rect::new(a.x + (a.width - w)/2, a.y + (a.height - h)/2, w, h);
                frame.render_widget(Clear, popup);
                let message = format!("{}\n\nEnter / Esc: continue to music", game_error.as_deref().unwrap_or("Game unavailable."));
                frame.render_widget(
                    Paragraph::new(message)
                        .wrap(ratatui::widgets::Wrap { trim: true })
                        .style(Style::default().fg(theme.text))
                        .block(Block::default().title(format!(" {} UNAVAILABLE ", game_name.to_uppercase())).borders(Borders::ALL).border_style(Style::default().fg(theme.accent))),
                    popup,
                );
            }
        })?;

        // Draw native Kitty video only after the TUI has painted its borders.
        // A real placement does not need per-cell Unicode image placeholders.
        if native_kitty_video {
            if let Some((area, rgb)) = kitty_video_area.zip(game_frame.as_ref().and_then(|frame| frame.as_rgb8())) {
                kitty_video.show(rgb, area, game_frame_dirty)?;
                game_frame_dirty = false;
            } else {
                kitty_video.clear()?;
            }
        }

        if let Some(game)=game.as_ref() {
            game.set_viewport(game_mouse_area.map(|rect|choochoo::Viewport { rect, cell_width:picker.font_size().width, cell_height:picker.font_size().height, width: game_kind.map(choochoo::dimensions).unwrap_or((640,480)).0, height: game_kind.map(choochoo::dimensions).unwrap_or((640,480)).1 }));
        }
        // The dedicated game input thread owns terminal reads while focused.
        // The renderer can wait without delaying key dispatch to the core.
        if game_input.is_some() {
            std::thread::sleep(Duration::from_millis(16));
            continue;
        }
        if !event::poll(Duration::from_millis(33))? {
            continue;
        }

        let event = event::read()?;
        if matches!(event, Event::FocusLost) {
            if let Some(game) = game.as_mut() { game.clear_keys(); }
            continue;
        }
        if let Event::Key(key) = event {
            if key.kind == KeyEventKind::Release && (freedoom::is_resize_key(key.code) || key.code == KeyCode::Char('+')) {
                if let Some(game) = game.as_ref() { let _ = game.request_resize(key); }
            }
            if key.code == KeyCode::Tab && key.kind == KeyEventKind::Repeat {
                if let Some(game)=game.as_ref() { let _=game.request_focus_toggle(); }
                continue;
            }
            if key.kind != KeyEventKind::Press &&
                !(key.kind == KeyEventKind::Repeat && matches!(key.code,KeyCode::Up|KeyCode::Down|KeyCode::Left|KeyCode::Right|KeyCode::Backspace)) {
                continue;
            }

            if game_warning {
                if matches!(key.code, KeyCode::Enter | KeyCode::Esc) {
                    game_warning = false;
                    game_error = None;
                }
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

            if let Some((path, original, _)) = &pending_delete {
                match key.code {
                    KeyCode::Char('y') | KeyCode::Char('Y') => {
                        app.status = match original.remove_if_unchanged(path) {
                            Ok(()) => "Original download deleted.".into(),
                            Err(e) => format!("Download not deleted: {e}"),
                        };
                        pending_delete = None;
                    }
                    KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Enter => {
                        pending_delete = None;
                        app.status = "Original download kept.".into();
                    }
                    _ => {}
                }
                continue;
            }
            if let Some(path) = pending_import.clone() {
                match key.code {
                    KeyCode::Char('y') | KeyCode::Char('Y') => {
                        let original = platform::OriginalDownload::capture(&path).ok();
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
            if show_eq {
                match equalizer::key(&mut eq_settings, &mut eq_selected, key.code) {
                    equalizer::KeyAction::Close => show_eq = false,
                    equalizer::KeyAction::Changed => {
                        audio.set_eq(eq_settings);
                        if let Err(e) = eq_settings.save() {
                            app.status = format!("EQ settings not saved: {e}");
                        }
                    }
                    equalizer::KeyAction::None => {}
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
                KeyCode::Char('E') => show_eq = true,
                KeyCode::Tab if game.is_some() => {
                    if game.as_ref().is_some_and(|g|g.request_focus_toggle()) {game_focused=true;}
                },
                code if (freedoom::is_resize_key(code) || code == KeyCode::Char('+')) && game.is_some() => {
                    if game.as_ref().is_some_and(|g| g.request_resize(key)) { game_expanded = !game_expanded; }
                },
                KeyCode::Char('D') if game_kind.is_some() => {
                    game_error = None;
                    if game.is_some() {
                        game = None;
                        game_image = None;
                    game_frame = None;
                    game_image_area = None;
                        game_focused = false;
                        game_expanded = false;
                    } else if !game_graphics_supported {
                        game_error = Some("This terminal does not report Kitty or Sixel graphics support. Try Kitty or foot with graphics enabled. Music playback remains available.".into());
                        game_warning = true;
                    } else {
                        match freedoom::Game::start(game_kind.unwrap()) {
                            Ok(started) => { game = Some(started); game_focused = true; game_expanded = false; }
                            Err(error) => { game_error = Some(error.to_string()); game_warning = true; }
                        }
                    }
                },
                KeyCode::Char('K') => {
                    app.status = if online || !art_jobs.is_empty() {
                        "Disable art discovery and wait for downloads before clearing cache".into()
                    } else {
                        match artwork::clear_cache() {
                            Ok(n) => {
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
