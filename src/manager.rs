use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    widgets::{Block, Borders, Clear, List, ListItem, ListState},
};
use std::{fs, io, path::PathBuf};
pub struct Manager {
    roots: Vec<PathBuf>,
    selected: usize,
    browsing: bool,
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
            dir: PathBuf::from("/"),
            children: vec![],
            message: String::new(),
        })
    }
    fn browse(&mut self, dir: PathBuf) {
        match fs::read_dir(&dir) {
            Ok(entries) => {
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
    fn persist(&mut self, roots: Vec<PathBuf>) {
        match crate::locations::save(&roots) {
            Ok(()) => {
                self.roots = roots;
                self.message = "Saved. Press R in library manager to refresh.".into();
            }
            Err(e) => self.message = e.to_string(),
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
            KeyCode::Esc if self.browsing => {
                self.browsing = false;
                self.selected = 0;
            }
            KeyCode::Esc => return (true, false),
            KeyCode::Char('r') if !self.browsing => return (true, true),
            KeyCode::Char('a') if !self.browsing => {
                self.browsing = true;
                self.browse(
                    std::env::var_os("HOME")
                        .map(PathBuf::from)
                        .unwrap_or(PathBuf::from("/")),
                );
            }
            KeyCode::Left | KeyCode::Backspace if self.browsing => {
                if let Some(p) = self.dir.parent() {
                    self.browse(p.to_path_buf());
                }
            }
            KeyCode::Right | KeyCode::Enter if self.browsing => {
                if let Some(p) = self.children.get(self.selected).cloned() {
                    self.browse(p);
                }
            }
            KeyCode::Char('s') if self.browsing => match self.dir.canonicalize() {
                Ok(p) => {
                    let mut roots = self.roots.clone();
                    if !roots.contains(&p) {
                        roots.push(p);
                    }
                    self.persist(roots);
                    self.browsing = false;
                    self.selected = 0;
                }
                Err(e) => self.message = e.to_string(),
            },
            KeyCode::Char('d') if !self.browsing && self.selected < self.roots.len() => {
                let mut roots = self.roots.clone();
                roots.remove(self.selected);
                self.persist(roots);
                self.selected = self.selected.min(self.roots.len().saturating_sub(1));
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
            .map(|p| {
                let label = if self.browsing {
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
        let title = if self.browsing {
            format!(" {}", self.dir.display())
        } else {
            " LIBRARY LOCATIONS ".into()
        };
        let controls = if self.browsing {
            " Enter: open | Left: parent | S: select folder | Esc: back "
        } else {
            " A: add | D: remove | I: import destination | R: refresh | Esc: close "
        };
        let list = List::new(items)
            .block(
                Block::default()
                    .title(title)
                    .title_bottom(controls)
                    .title_bottom(self.message.as_str())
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
        frame.render_stateful_widget(list, area, &mut state);
    }
}
