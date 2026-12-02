use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap},
};
use std::{fs, io, path::PathBuf};
pub struct Manager {
    roots: Vec<PathBuf>,
    selected: usize,
    browsing: bool,
    shortcuts: bool,
    shortcut_labels: Vec<String>,
    dir: PathBuf,
    children: Vec<PathBuf>,
    message: String,
}
impl Manager {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            roots: crate::locations::load()?,
            selected: 0,
            browsing: false,
            shortcuts: false,
            shortcut_labels: vec![],
            dir: PathBuf::from("/"),
            children: vec![],
            message: String::new(),
        })
    }
    fn show_shortcuts(&mut self) {
        self.shortcuts = true;
        self.children.clear();
        self.shortcut_labels.clear();
        let mut drives = Vec::new();
        if let Ok(mounts) = fs::read_to_string("/proc/self/mountinfo") {
            for line in mounts.lines() {
                let fields: Vec<_> = line.split_whitespace().collect();
                if fields.len() < 6 {
                    continue;
                }
                let path = PathBuf::from(fields[4].replace("\\040", " ").replace("\\134", "\\"));
                if (path.starts_with("/mnt")
                    || path.starts_with("/media")
                    || path.starts_with("/run/media"))
                    && path.is_dir()
                    && !drives.contains(&path)
                {
                    drives.push(path);
                }
            }
        }
        drives.sort();
        for path in drives {
            self.shortcut_labels.push(format!(
                "[DRIVE] {}  ({})",
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy(),
                path.display()
            ));
            self.children.push(path);
        }
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or(PathBuf::from("/"));
        for (label, path) in [
            ("Music", home.join("Music")),
            ("Home", home.clone()),
            ("Downloads", home.join("Downloads")),
            ("Filesystem", PathBuf::from("/")),
        ] {
            if path.is_dir() {
                self.shortcut_labels.push(format!("[LOCATION] {label}"));
                self.children.push(path);
            }
        }
        self.selected = 0;
        self.message.clear();
    }
    fn browse(&mut self, dir: PathBuf) {
        match fs::read_dir(&dir) {
            Ok(entries) => {
                self.shortcuts = false;
                self.children = entries
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect();
                self.children.sort();
                self.dir = dir;
                self.selected = 0;
                self.message.clear();
            }
            Err(e) => self.message = e.to_string(),
        }
    }
    fn persist(&mut self, roots: Vec<PathBuf>) -> bool {
        match crate::locations::save(&roots) {
            Ok(()) => {
                self.roots = roots;
                self.message = "Saved. Library refreshed.".into();
                true
            }
            Err(e) => {
                self.message = e.to_string();
                false
            }
        }
    }
    // Returns (close, refresh).
    pub fn key(&mut self, key: KeyCode) -> (bool, bool) {
        let count = if self.browsing {
            self.children.len()
        } else {
            self.roots.len()
        };
        match key {
            KeyCode::Up | KeyCode::Char('k') => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => {
                self.selected = (self.selected + 1).min(count.saturating_sub(1))
            }
            KeyCode::Char('l') if self.browsing => self.show_shortcuts(),
            KeyCode::Esc if self.browsing => {
                self.browsing = false;
                self.selected = 0;
            }
            KeyCode::Esc => return (true, false),
            KeyCode::Char('r') if !self.browsing => return (true, true),
            KeyCode::Char('a') if !self.browsing => {
                self.browsing = true;
                self.show_shortcuts();
            }
            KeyCode::Left | KeyCode::Backspace if self.browsing => {
                if !self.shortcuts {
                    if let Some(p) = self.dir.parent() {
                        self.browse(p.to_path_buf());
                    } else {
                        self.show_shortcuts();
                    }
                }
            }
            KeyCode::Right | KeyCode::Enter if self.browsing => {
                if let Some(p) = self.children.get(self.selected).cloned() {
                    self.browse(p);
                }
            }
            KeyCode::Char('s') if self.browsing && !self.shortcuts => match self.dir.canonicalize()
            {
                Ok(p) => {
                    let mut roots = self.roots.clone();
                    if !roots.contains(&p) {
                        roots.push(p);
                    }
                    if self.persist(roots) {
                        self.browsing = false;
                        self.selected = 0;
                        return (false, true);
                    }
                }
                Err(e) => self.message = e.to_string(),
            },
            KeyCode::Char('d') if !self.browsing && self.selected < self.roots.len() => {
                let mut roots = self.roots.clone();
                roots.remove(self.selected);
                if self.persist(roots) {
                    self.selected = self.selected.min(self.roots.len().saturating_sub(1));
                    return (false, true);
                }
            }
            KeyCode::Char('i') if !self.browsing => {
                if let Some(p) = self.roots.get(self.selected) {
                    self.message = match crate::locations::set_destination(p) {
                        Ok(()) => "Import destination saved".into(),
                        Err(e) => e.to_string(),
                    };
                }
            }
            _ => {}
        }
        (false, false)
    }
    pub fn draw(&self, frame: &mut Frame, theme: crate::themes::Theme) {
        let a = frame.area();
        let w = a.width.min(90);
        let h = a.height.min(25);
        let area = Rect {
            x: a.x + (a.width - w) / 2,
            y: a.y + (a.height - h) / 2,
            width: w,
            height: h,
        };
        frame.render_widget(Clear, area);
        let dest = crate::locations::destination().ok();
        let paths = if self.browsing {
            &self.children
        } else {
            &self.roots
        };
        let items = paths
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let label = if self.browsing && self.shortcuts {
                    self.shortcut_labels[i].clone()
                } else if self.browsing {
                    p.file_name()
                        .unwrap_or(p.as_os_str())
                        .to_string_lossy()
                        .into_owned()
                } else {
                    format!(
                        "{}{} {}",
                        if dest.as_ref() == Some(p) {
                            "[IMPORT] "
                        } else {
                            ""
                        },
                        if p.is_dir() { "" } else { "[OFFLINE] " },
                        p.display()
                    )
                };
                ListItem::new(label).style(Style::default().fg(theme.text))
            })
            .collect::<Vec<_>>();
        let title = if self.browsing && self.shortcuts {
            " MOUNTED DRIVES / QUICK LOCATIONS ".into()
        } else if self.browsing {
            format!(" {}", self.dir.display())
        } else {
            " LIBRARY LOCATIONS ".into()
        };
        let controls = if self.browsing && self.shortcuts {
            " Enter: open | Esc: back "
        } else if self.browsing {
            " Enter: open | Left: parent | L: locations | S: select | Esc: back "
        } else {
            " A: add | D: remove | I: import destination | R: refresh | Esc: close "
        };
        let footer_height = 4.min(area.height.saturating_sub(2));
        let list_area = Rect {
            height: area.height.saturating_sub(footer_height),
            ..area
        };
        let footer = Rect {
            y: area.y + list_area.height,
            height: footer_height,
            ..area
        };
        let list = List::new(items)
            .block(
                Block::default()
                    .title(title)
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(theme.border)),
            )
            .highlight_style(
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(ratatui::style::Modifier::BOLD),
            )
            .highlight_symbol("▸ ");
        let mut state =
            ListState::default().with_selected((!paths.is_empty()).then_some(self.selected));
        frame.render_stateful_widget(list, list_area, &mut state);
        frame.render_widget(
            Paragraph::new(format!("{}\n{}", controls.trim(), self.message))
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(theme.text)),
            footer,
        );
    }
}
