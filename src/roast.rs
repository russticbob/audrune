//! Private, offline Easter egg. Read only local system and library metadata.
use crate::library::Song;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    time::{SystemTime, UNIX_EPOCH},
};

// Do not allow arbitrary metadata or environment variables to write terminal
// control sequences. Limit the amount of text emitted for any single field.
fn clean(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn env_text(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|s| clean(&s))
        .filter(|s| !s.is_empty())
}

fn os_value(contents: &str, key: &str) -> Option<String> {
    contents.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        if name != key {
            return None;
        }
        let value = clean(value.trim().trim_matches(|c| c == '"' || c == '\''));
        (!value.is_empty()).then_some(value)
    })
}

struct SystemProfile {
    distro: String,
    distro_id: String,
    desktop: String,
    terminal: String,
}

impl SystemProfile {
    fn detect() -> Self {
        if cfg!(windows) {
            return Self {
                distro: "Windows".into(), distro_id: "windows".into(), desktop: "Windows".into(),
                terminal: if env::var_os("WT_SESSION").is_some() { "Windows Terminal".into() } else { env_text("TERM_PROGRAM").unwrap_or_else(|| "Windows Console".into()) },
            };
        }
        let release = fs::read_to_string("/etc/os-release")
            .or_else(|_| fs::read_to_string("/usr/lib/os-release"))
            .unwrap_or_default();
        let distro_id = os_value(&release, "ID").unwrap_or_else(|| "unknown".into());
        let distro = os_value(&release, "PRETTY_NAME")
            .or_else(|| os_value(&release, "NAME"))
            .unwrap_or_else(|| distro_id.clone());
        let desktop = [
            "XDG_CURRENT_DESKTOP",
            "XDG_SESSION_DESKTOP",
            "DESKTOP_SESSION",
        ]
        .iter()
        .find_map(|key| env_text(key))
        .unwrap_or_else(|| "bare terminal / unknown".into());
        let term = env_text("TERM").unwrap_or_else(|| "unknown terminal".into());
        let terminal = if env::var_os("KITTY_WINDOW_ID").is_some() || term.contains("kitty") {
            "Kitty".into()
        } else if term.starts_with("foot") {
            "foot".into()
        } else if env::var_os("KONSOLE_VERSION").is_some() {
            "Konsole".into()
        } else {
            env_text("TERM_PROGRAM").unwrap_or(term)
        };
        Self {
            distro,
            distro_id,
            desktop,
            terminal,
        }
    }
}

// SplitMix64: no external randomness dependency; different launches get a
// different mix of jokes. A fixed seed allows deterministic tests.
struct Picks(u64);
impl Picks {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    fn one<'a>(&mut self, choices: &[&'a str]) -> &'a str {
        choices[(self.next() % choices.len() as u64) as usize]
    }
}

fn distro_roast(id: &str, picks: &mut Picks) -> &'static str {
    let id = id.to_ascii_lowercase();
    match id.as_str() {
        "windows" => picks.one(&[
            "You paid for an operating system and it still wants to sell you an operating system.",
            "You opened a ZIP file and Windows offered to take you on a guided tour of Microsoft 365.",
            "Your computer has two Settings apps because apparently the first one needed a sequel.",
            "Windows Update has entered the chat. Your carefully planned evening has left the chat.",
            "You installed Audrune on Windows. Somewhere, an Arch user just dropped their mechanical keyboard.",
            "Microsoft made hardware discovery automatic and somehow installing a printer is still a raid boss.",
            "You have 32 GB of RAM. Windows has seen your generous donation and thanks you for your service.",
            "Your music player starts instantly. Windows is considering whether that needs to be a security warning.",
            "Windows has more ways to ask you to sign in than you have ways to skip a bad song.",
            "The Start menu has recommendations. We recommend a chair and a deep breath.",
        ]),
        "cachyos" => picks.one(&[
            "Arch, but with extra horsepower for opening a text editor. Remarkable.",
            "An optimized kernel so your package updates can interrupt you in record time.",
            "You chose a performance distro. Your dotfiles have more dependencies than the music player.",
            "CachyOS: because waiting three milliseconds for a terminal was unacceptable.",
        ]),
        "arch" | "endeavouros" | "garuda" | "manjaro" => picks.one(&[
            "Built on Arch, BTW. Yes, the music player knew before you told it.",
            "A rolling release. Your music library is the only thing that hasn't broken this week.",
            "You installed a music player to reward yourself for finishing the installation of Linux.",
        ]),
        "ubuntu" | "linuxmint" | "pop" => picks.one(&[
            "A distribution with sensible defaults. Are you feeling all right?",
            "You picked something that just works. The Arch users are preparing a statement.",
            "Your operating system has a welcome screen. How civilized.",
        ]),
        "debian" => picks.one(&[
            "Debian stable. Your albums are somehow newer than your packages.",
            "A release schedule measured in geological epochs. Respect.",
            "You wanted stability. Your musical taste did not get the memo.",
        ]),
        "fedora" => picks.one(&[
            "Fedora: living just far enough ahead of everyone else to have exciting new problems.",
            "A polished operating system. Suspiciously responsible behavior from a terminal music listener.",
            "Another six-month release, another excuse to spend Saturday migrating settings.",
        ]),
        "nixos" => picks.one(&[
            "Your playlists are probably declarative. The shuffle button has been denied reproducibility.",
            "You didn't install Audrune. You declared its existence.",
            "Your configuration builds successfully. Your sleep schedule does not.",
        ]),
        "gentoo" => picks.one(&[
            "You compiled a music player so you could listen to music while compiling a music player.",
            "Your CPU has heard more fan noise than your library has heard albums.",
            "The next track will begin as soon as the dependency finishes compiling.",
        ]),
        "opensuse" | "opensuse-tumbleweed" | "opensuse-leap" => picks.one(&[
            "A distribution with snapshots. Even your questionable decisions have a rollback plan.",
            "The chameleon has changed its color. You still have eighty terminal tabs open.",
        ]),
        _ => picks.one(&[
            "An operating system. Bold move. Most people stop at a web browser.",
            "Whatever this distro is, you've probably explained its philosophy to someone unprompted.",
            "You selected Linux and now every minor inconvenience is an exciting learning opportunity.",
        ]),
    }
}

fn desktop_roast(desktop: &str, picks: &mut Picks) -> &'static str {
    let d = desktop.to_ascii_lowercase();
    if d.contains("windows") {
        picks.one(&[
            "You clicked Show more options to see the options that used to be options. Incredible innovation.",
            "Your taskbar is centered. Your relationship with File Explorer is not.",
            "The Control Panel has survived three decades of being replaced. That is commitment.",
            "Your desktop shortcut has a shortcut. No wonder you ended up in the terminal.",
            "You wanted one file. Explorer gave you Quick Access, Home, Recent and a reasonably large existential crisis.",
            "Your desktop background is lovely. Shame about the notification demanding you finish setting up your PC.",
        ])
    } else if d.contains("hyprland") {
        picks.one(&[
            "Hyprland. You spent four hours making the window rounded and six hours removing its title bar.",
            "You have nine workspaces. One is for productive work. The other eight are for screenshots.",
            "Your wallpaper has a development lifecycle, a Git repository and a release candidate.",
            "The rice is immaculate. The actual work is still in a terminal somewhere.",
        ])
    } else if d.contains("kde") || d.contains("plasma") {
        picks.one(&[
            "KDE. There is a setting to customize the settings you haven't finished customizing.",
            "A desktop with 400 options, yet you still came here to use the terminal.",
        ])
    } else if d.contains("gnome") {
        picks.one(&[
            "GNOME. You configured three extensions to recover one button.",
            "Minimalism: until the extension manager enters the chat.",
        ])
    } else if d.contains("sway") || d.contains("i3") {
        picks.one(&[
            "A tiling window manager. Because dragging a window was simply too much manual labor.",
            "You have a shortcut to open the shortcut reference.",
        ])
    } else if d.contains("xfce") {
        picks.one(&[
            "XFCE. The desktop uses less memory than one browser tab. Sensible. Disturbing.",
            "The desktop hasn't moved in fifteen years. Neither has your favorite album.",
        ])
    } else {
        picks.one(&[
            "You found the terminal. The rest of the desktop is apparently ceremonial.",
            "The desktop is an elaborate way of opening another terminal.",
        ])
    }
}

fn terminal_roast(terminal: &str, picks: &mut Picks) -> &'static str {
    let t = terminal.to_ascii_lowercase();
    if t.contains("windows terminal") || t.contains("windows console") || t.contains("powershell") {
        picks.one(&[
            "Windows Terminal: the one beautiful room in a house where every light switch opens a settings menu.",
            "PowerShell can automate your entire infrastructure. You are currently using it to play Doom.",
            "Your terminal has tabs now. The rest of the operating system is bravely catching up.",
            "Audrune runs inside your terminal. Windows would prefer it ran inside Edge, with an account.",
            "You finally got a terminal that can draw album artwork. File Explorer is filing a grievance.",
            "You escaped the Windows GUI by opening a GUI that runs a text interface. We respect the effort.",
        ])
    } else if t.contains("kitty") {
        picks.one(&[
            "GPU acceleration for displaying text. Finally, a worthy use of that graphics card.",
            "Your terminal can display album art and run Doom. It still can't help your taste in music.",
            "Kitty. Even the terminal has a better name than your shell scripts.",
        ])
    } else if t.contains("foot") {
        picks.one(&[
            "Foot. A terminal so minimalist that the name is the largest feature.",
            "You chose a terminal named after an extremity. We're not asking why.",
        ])
    } else if t.contains("alacritty") || t.contains("wezterm") {
        picks.one(&[
            "A fast terminal. Now you can read the error messages before they've even finished appearing.",
            "Hardware accelerated text. The future of typing commands incorrectly.",
        ])
    } else {
        picks.one(&[
            "A perfectly respectable terminal. It has seen things. Mostly failed commands.",
            "Your terminal has more personality than the application you were supposed to open.",
        ])
    }
}

// Embedded so packaged builds have the same offline catalog as development.
const ARTIST_ROASTS: &str = include_str!("roast_artists.tsv");

fn artist_key(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    let lower = lower.strip_prefix("the ").unwrap_or(&lower);
    let mut key = String::new();
    for c in lower.chars() {
        // Match common tag-encoding variations without adding a dependency.
        match c {
            '&' => key.push_str("and"),
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => key.push('a'),
            'ç' | 'ć' | 'č' => key.push('c'),
            'ď' | 'đ' => key.push('d'),
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => key.push('e'),
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => key.push('i'),
            'ł' => key.push('l'),
            'ñ' | 'ń' | 'ň' => key.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => key.push('o'),
            'ř' => key.push('r'),
            'ś' | 'š' | 'ş' => key.push('s'),
            'ß' => key.push_str("ss"),
            'ť' | 'ţ' => key.push('t'),
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => key.push('u'),
            'ý' | 'ÿ' => key.push('y'),
            'ź' | 'ż' | 'ž' => key.push('z'),
            _ if c.is_alphanumeric() => key.push(c),
            _ => {}
        }
    }
    match key.as_str() {
        "30secondstomars" => "thirtysecondstomars".into(),
        "yearsandyears" => "ollyalexanderyearsandyears".into(),
        "jayz" | "jazyz" => "jayz".into(),
        "thedevintownsendband" => "devintownsendband".into(),
        _ => key,
    }
}

fn catalog_rows() -> impl Iterator<Item = (u16, &'static str, &'static str)> {
    ARTIST_ROASTS.lines().filter_map(|line| {
        if line.starts_with('#') {
            return None;
        }
        let mut fields = line.splitn(3, '\t');
        Some((fields.next()?.parse().ok()?, fields.next()?, fields.next()?))
    })
}

fn artist_roasts() -> &'static BTreeMap<String, (&'static str, &'static str)> {
    use std::sync::OnceLock;
    static LOOKUP: OnceLock<BTreeMap<String, (&'static str, &'static str)>> = OnceLock::new();
    LOOKUP.get_or_init(|| {
        let mut lookup = BTreeMap::new();
        for (_, name, jab) in catalog_rows() {
            lookup.entry(artist_key(name)).or_insert((name, jab));
        }
        lookup
    })
}

// One random, distinct artist actually present in the library. More tracks
// by the same artist do not crowd out all other artists; unknown tags simply
// fall back to the normal statistical roast.
fn matched_artist_roast<'a>(
    artists: impl IntoIterator<Item = &'a str>,
    picks: &mut Picks,
) -> Option<(&'static str, &'static str)> {
    let catalog = artist_roasts();
    let keys: BTreeSet<String> = artists.into_iter().map(artist_key).collect();
    let matches: Vec<_> = keys
        .iter()
        .filter_map(|key| catalog.get(key).copied())
        .collect();
    if matches.is_empty() {
        None
    } else {
        Some(matches[(picks.next() % matches.len() as u64) as usize])
    }
}

struct LibraryRoast {
    summary: Option<String>,
    joke: String,
    artist: Option<(&'static str, &'static str)>,
}

fn library_roast(songs: &[Song], picks: &mut Picks) -> LibraryRoast {
    if songs.is_empty() {
        return LibraryRoast {
            summary: None,
            joke: picks.one(&[
                "No music found. You installed a music player to enjoy the sound of your own decisions.",
                "The library is empty. Even shuffle has given up.",
                "Zero tracks. A concept album about silence, apparently.",
            ]).into(),
            artist: None,
        };
    }
    let mut artists = BTreeMap::<&str, usize>::new();
    let mut albums = BTreeSet::new();
    let mut seconds = 0u64;
    let mut flac = 0usize;
    for song in songs {
        *artists.entry(&song.artist).or_default() += 1;
        albums.insert((&song.artist, &song.album));
        seconds = seconds.saturating_add(song.duration.as_secs());
        if song
            .path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("flac"))
        {
            flac += 1;
        }
    }
    let mut ranked: Vec<_> = artists
        .iter()
        .map(|(&name, &count)| (name, count))
        .collect();
    ranked.sort_by(|(a, ac), (b, bc)| bc.cmp(ac).then_with(|| a.cmp(b)));
    let (artist, count) = ranked[0];
    let artist = clean(artist);
    let summary = format!(
        "{} tracks, {} artists, {} albums.",
        songs.len(),
        artists.len(),
        albums.len()
    );
    let jokes = [
        format!(
            "{artist} accounts for {count} of those tracks. Shuffle is starting to suspect a conflict of interest."
        ),
        format!(
            "{artist} is your most represented artist. At this point you should be listed in the liner notes."
        ),
        format!(
            "{:.1} hours of music. That's a respectable way to postpone a software update.",
            seconds as f64 / 3600.0
        ),
        if flac > 0 {
            format!(
                "{flac} FLAC files. Because you needed to hear the producer's questionable decisions losslessly."
            )
        } else {
            format!("{artist} is doing a lot of heavy lifting for your musical diversity.")
        },
    ];
    LibraryRoast {
        summary: Some(summary),
        joke: jokes[(picks.next() % jokes.len() as u64) as usize].clone(),
        artist: matched_artist_roast(artists.keys().copied(), picks),
    }
}

// Wrap on word boundaries using real terminal cell widths. Very long names
// still fit narrow terminals; every continuation keeps the same indentation.
fn wrap_into(out: &mut String, text: &str, width: usize, indent: usize) {
    use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
    let indent = indent.min(width.saturating_sub(2));
    let padding = " ".repeat(indent);
    let available = width.saturating_sub(indent).max(2);
    let mut used = 0usize;
    out.push_str(&padding);
    for word in text.split_whitespace() {
        let word_width = word.width();
        if used > 0 {
            if used + 1 + word_width > available {
                out.push('\n');
                out.push_str(&padding);
                used = 0;
            } else {
                out.push(' ');
                used += 1;
            }
        }
        if word_width <= available {
            out.push_str(word);
            used += word_width;
        } else {
            for ch in word.chars() {
                let cells = ch.width().unwrap_or(0);
                if used > 0 && used + cells > available {
                    out.push('\n');
                    out.push_str(&padding);
                    used = 0;
                }
                out.push(ch);
                used += cells;
            }
        }
    }
    out.push('\n');
}

fn render_section(out: &mut String, heading: &str, body: &str, width: usize) {
    wrap_into(out, heading, width, 0);
    wrap_into(out, body, width, 2);
    out.push('\n');
}

fn generate(profile: &SystemProfile, songs: &[Song], seed: u64, columns: usize) -> String {
    let mut picks = Picks(seed);
    // Leave one column free to avoid terminal auto-wrap, and cap line length
    // on ultrawide displays for comfortable reading.
    let width = columns.saturating_sub(1).clamp(2, 78);
    let final_verdict = picks.one(&[
        "Verdict: technically impressive. Socially inexplicable.",
        "Verdict: your music is fine. Your operational choices are under review.",
        "Verdict: no further questions. The terminal has suffered enough.",
        if profile.distro_id == "windows" { "Verdict: Windows Update has been postponed so you can build a city." } else { "Verdict: this is why we don't give Linux users free time." },
        "Verdict: the music player respectfully declines to comment further.",
    ]);
    let mut out = String::new();
    wrap_into(&mut out, "AUDRUNE / THE ROAST", width, 0);
    out.push('\n');
    render_section(
        &mut out,
        &format!("{} / {}", if profile.distro_id == "windows" { "OS" } else { "DISTRO" }, profile.distro),
        distro_roast(&profile.distro_id, &mut picks),
        width,
    );
    render_section(
        &mut out,
        &format!("DESKTOP / {}", profile.desktop),
        desktop_roast(&profile.desktop, &mut picks),
        width,
    );
    render_section(
        &mut out,
        &format!("TERMINAL / {}", profile.terminal),
        terminal_roast(&profile.terminal, &mut picks),
        width,
    );
    let music = library_roast(songs, &mut picks);
    wrap_into(&mut out, "MUSIC LIBRARY", width, 0);
    if let Some(summary) = music.summary {
        wrap_into(&mut out, &summary, width, 2);
    }
    wrap_into(&mut out, &music.joke, width, 2);
    out.push('\n');
    if let Some((name, jab)) = music.artist {
        render_section(&mut out, &format!("ARTIST / {name}"), jab, width);
    }
    wrap_into(&mut out, final_verdict, width, 0);
    out
}

fn launch_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
        ^ u64::from(std::process::id())
}

pub fn print(songs: &[Song]) {
    use std::io::IsTerminal;
    let seed = launch_seed();
    let columns = if std::io::stdout().is_terminal() {
        crossterm::terminal::size().map_or(80, |(w, _)| usize::from(w))
    } else {
        80
    };
    print!(
        "{}",
        generate(&SystemProfile::detect(), songs, seed, columns)
    );
}

// Present a single stable roast per launch. Resizing reflows the same
// jokes, and scrollable content keeps even very small terminals usable.
pub fn show(
    terminal: &mut ratatui::Terminal<ratatui::backend::CrosstermBackend<std::io::Stdout>>,
    songs: &[Song],
) -> std::io::Result<()> {
    use crossterm::event::{self, Event, KeyCode, KeyEventKind};
    let profile = SystemProfile::detect();
    let seed = launch_seed();
    let theme = crate::themes::THEMES[crate::themes::load()];
    let mut scroll = 0u16;
    let mut max_scroll = 0u16;
    let mut page_rows = 1u16;
    let mut cached_width = 0u16;
    let mut body = String::new();
    loop {
        terminal.draw(|frame| {
            use ratatui::{
                layout::Rect,
                style::{Modifier, Style},
                widgets::{Block, Borders, Clear, Paragraph},
            };
            let area = frame.area();
            if area.width == 0 || area.height == 0 {
                return;
            }
            frame.render_widget(Clear, area);
            let width = area.width.min(84);
            let columns = width.saturating_sub(4).max(2);
            if cached_width != columns {
                let text = generate(&profile, songs, seed, usize::from(columns));
                body = text.strip_prefix("AUDRUNE / THE ROAST\n\n")
                    .unwrap_or(&text)
                    .to_owned();
                cached_width = columns;
            }
            let lines = body.lines().count().min(u16::MAX as usize) as u16;
            let height = area.height.min(lines.saturating_add(5));
            let popup = Rect::new(
                area.x + (area.width - width) / 2,
                area.y + (area.height - height) / 2,
                width,
                height,
            );
            let border = Block::default()
                .title(" AUDRUNE / THE ROAST ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(theme.accent));
            let inner = border.inner(popup);
            frame.render_widget(border, popup);
            if inner.height == 0 || inner.width == 0 {
                return;
            }
            let padding = u16::from(inner.width >= 6);
            let content_width = inner.width.saturating_sub(padding * 2);
            let content_height = inner.height.saturating_sub(2);
            let content = Rect::new(inner.x + padding, inner.y, content_width, content_height);
            page_rows = content.height.max(1);
            max_scroll = lines.saturating_sub(content.height);
            scroll = scroll.min(max_scroll);
            frame.render_widget(
                Paragraph::new(body.as_str())
                    .style(Style::default().fg(theme.text))
                    .scroll((scroll, 0)),
                content,
            );
            let footer = if inner.width >= 44 && max_scroll > 0 {
                "↑↓ Scroll · Enter / Esc: continue to music"
            } else if inner.width >= 31 {
                "Enter / Esc: continue to music"
            } else {
                "Enter: continue"
            };
            let footer_area = Rect::new(inner.x, inner.y + inner.height - 1, inner.width, 1);
            frame.render_widget(
                Paragraph::new(footer)
                    .centered()
                    .style(Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)),
                footer_area,
            );
        })?;
        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press && key.kind != KeyEventKind::Repeat {
                continue;
            }
            match key.code {
                KeyCode::Enter | KeyCode::Esc => return Ok(()),
                KeyCode::Up => scroll = scroll.saturating_sub(1),
                KeyCode::Down => scroll = scroll.saturating_add(1).min(max_scroll),
                KeyCode::PageUp => scroll = scroll.saturating_sub(page_rows),
                KeyCode::PageDown => scroll = scroll.saturating_add(page_rows).min(max_scroll),
                KeyCode::Home => scroll = 0,
                KeyCode::End => scroll = max_scroll,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_roasts_have_their_own_profile_and_variety() {
        let profile = SystemProfile {
            distro: "Windows".into(), distro_id: "windows".into(),
            desktop: "Windows".into(), terminal: "Windows Terminal".into(),
        };
        let mut variants = BTreeSet::new();
        for seed in 0..64 {
            let roast = generate(&profile, &[], seed, 80);
            assert!(roast.contains("OS / Windows"));
            assert!(!roast.contains("DISTRO /"));
            assert!(!roast.contains("You selected Linux"));
            assert!(!roast.contains("give Linux users free time"));
            variants.insert(roast);
        }
        assert!(variants.len() > 40);
    }

    use std::{path::PathBuf, time::Duration};

    fn profile() -> SystemProfile {
        SystemProfile {
            distro: "CachyOS".into(),
            distro_id: "cachyos".into(),
            desktop: "Hyprland".into(),
            terminal: "Kitty".into(),
        }
    }

    #[test]
    fn roast_uses_local_profile_and_handles_empty_library() {
        let output = generate(&profile(), &[], 4, 80);
        for text in ["CachyOS", "Hyprland", "Kitty", "MUSIC LIBRARY", "Verdict:"] {
            assert!(output.contains(text));
        }
        assert!(!output.contains('\x1b'));
        assert_eq!(output, generate(&profile(), &[], 4, 80));
        assert_ne!(output, generate(&profile(), &[], 17, 80));
    }

    #[test]
    fn roast_wraps_to_terminal_cell_width_without_stray_indentation() {
        use unicode_width::UnicodeWidthStr;
        let songs = [Song {
            artist: "Kenny G".into(),
            album: "Album".into(),
            title: "Song".into(),
            track: Some(1),
            duration: Duration::from_secs(242),
            path: PathBuf::from("test.flac"),
        }];
        for columns in [12, 24, 40, 60, 80, 100, 180] {
            let out = generate(&profile(), &songs, 1, columns);
            assert!(
                out.lines()
                    .all(|line| line.width() <= (columns - 1).min(78))
            );
            assert!(!out.contains(
                "


"
            ));
            assert!(out.lines().all(|line| !line.ends_with(' ')));
        }
        let out = generate(&profile(), &songs, 1, 80);
        assert!(out.contains(
            "ARTIST / Kenny G
  Your music library"
        ));
        let mut line = String::new();
        wrap_into(&mut line, "漢字漢字漢字漢字長いアーティスト名", 9, 2);
        assert!(line.lines().all(|line| line.width() <= 9));
    }

    #[test]
    fn artist_catalog_covers_all_1000_ranked_names() {
        let rows: Vec<_> = catalog_rows().collect();
        let ranks: Vec<_> = rows.iter().map(|r| r.0).filter(|&r| r != 0).collect();
        assert_eq!(ranks, (1..=1000).collect::<Vec<u16>>());
        assert!(rows.iter().all(|(_, name, jab)| !name.is_empty()
            && !jab.is_empty()
            && !name.chars().any(char::is_control)
            && !jab.chars().any(char::is_control)));
        assert_eq!(
            rows.len(),
            rows.iter().map(|r| r.2).collect::<BTreeSet<_>>().len()
        );
        assert_eq!(
            rows.len(),
            artist_roasts().len(),
            "normalized artist keys must be unique"
        );
        assert!(rows.len() > 1000);
    }

    #[test]
    fn artist_matching_handles_case_accents_punctuation_and_aliases() {
        let mut picks = Picks(12);
        assert_eq!(
            matched_artist_roast(["KENNY G"], &mut picks).unwrap().0,
            "Kenny G"
        );
        assert_eq!(
            matched_artist_roast(["beyonce"], &mut picks).unwrap().0,
            "Beyoncé"
        );
        assert_eq!(
            matched_artist_roast(["jay-z"], &mut picks).unwrap().0,
            "JAŸ-Z"
        );
        assert_eq!(
            matched_artist_roast(["Mars Volta"], &mut picks).unwrap().0,
            "The Mars Volta"
        );
        assert_eq!(
            matched_artist_roast(["Coheed & Cambria"], &mut picks)
                .unwrap()
                .0,
            "Coheed and Cambria"
        );
        assert_eq!(
            matched_artist_roast(["30 Seconds To Mars"], &mut picks)
                .unwrap()
                .0,
            "Thirty Seconds to Mars"
        );
        assert!(matched_artist_roast(["Unknown-artist-no-match"], &mut picks).is_none());
    }

    #[test]
    fn different_seeds_select_only_artists_in_the_library() {
        let mut selected = BTreeSet::new();
        for seed in 0..30 {
            let mut picks = Picks(seed);
            let (name, _) =
                matched_artist_roast(["Kenny G", "Devin Townsend", "Unknown"], &mut picks).unwrap();
            assert!(matches!(name, "Kenny G" | "Devin Townsend"));
            selected.insert(name);
        }
        assert_eq!(selected.len(), 2);
    }

    #[test]
    fn metadata_is_sanitized_and_library_count_is_real() {
        let song = Song {
            artist: "\x1b[2JArtist".into(),
            album: "Album".into(),
            title: "Title".into(),
            track: Some(1),
            duration: Duration::from_secs(180),
            path: PathBuf::from("test.flac"),
        };
        for seed in 0..30 {
            let output = generate(&profile(), std::slice::from_ref(&song), seed, 80);
            assert!(output.contains("1 tracks, 1 artists, 1 albums."));
            assert!(!output.contains('\x1b'));
        }
        assert_eq!(
            os_value("ID=arch\nPRETTY_NAME=\"Arch Linux\"\n", "PRETTY_NAME").as_deref(),
            Some("Arch Linux")
        );
    }
}
