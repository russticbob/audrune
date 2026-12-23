//! Optional Freedoom integration via the upstream PrBoom libretro core.
//! The game executes in an isolated child process, not in the audio player.
use crossterm::{
    event::{
        self, DisableFocusChange, EnableFocusChange, Event, KeyCode, KeyEvent, KeyEventKind,
        KeyboardEnhancementFlags, ModifierKeyCode, PopKeyboardEnhancementFlags,
        PushKeyboardEnhancementFlags,
    },
    execute,
};
use image::RgbImage;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ffi::{CStr, CString, c_char, c_void},
    fs::File,
    io::{self, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub fn supports_graphics(protocol: ratatui_image::picker::ProtocolType) -> bool {
    use ratatui_image::picker::ProtocolType;
    matches!(protocol, ProtocolType::Kitty | ProtocolType::Sixel)
}

// ratatui-image prefixes Sixel with a row-by-row erase for transparent
// still images. Opaque game frames replace their own pixels; erasing the
// live frame before the next one arrives causes visible flashing.
pub fn sixel_video_payload(packet: &str) -> Option<&str> {
    let start = packet.find("\x1bP")?;
    let payload = &packet[start..];
    if payload.ends_with("\x1b\\") { Some(payload) } else { None }
}

#[cfg(test)]
mod sixel_video_tests {
    use super::sixel_video_payload;

    #[test]
    fn video_retains_dcs_but_drops_row_erase() {
        let dcs = "\x1bP0;0;0q#0;2;0;0;0~\x1b\\";
        let packet = format!("\x1b[20X\x1b[1B\x1b[20X\x1b[1B\x1b[2A{dcs}");
        assert_eq!(sixel_video_payload(&packet), Some(dcs));
        assert_eq!(sixel_video_payload(dcs), Some(dcs));
        assert_eq!(sixel_video_payload("text"), None);
        assert_eq!(sixel_video_payload("\x1bPbroken"), None);
    }
}

// Use a real Kitty graphics placement for video rather than the virtual
// Unicode placeholders used for cover art. The terminal scales the source
// to the entire target rectangle, including after a live pane resize.
pub struct KittyVideo {
    id: u32,
    area: Option<ratatui::layout::Rect>,
}

impl Default for KittyVideo {
    fn default() -> Self {
        Self {
            id: 0xAD000000 ^ std::process::id(),
            area: None,
        }
    }
}

// Upload to the non-displayed image ID first. Reusing an on-screen image ID
// deletes its placements, exposing the terminal background between frames.
fn kitty_frame_packet(
    id: u32,
    previous: Option<u32>,
    image: &RgbImage,
    area: ratatui::layout::Rect,
) -> io::Result<Vec<u8>> {
    use base64::Engine as _;
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(image.as_raw())?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(encoder.finish()?);
    let mut packet = Vec::with_capacity(encoded.len() + 256);
    // The old image remains visible while the new image is transferred.
    let chunks = encoded.as_bytes().chunks(4096);
    let total = chunks.len();
    for (index, chunk) in chunks.enumerate() {
        let more = u8::from(index + 1 < total);
        if index == 0 {
            write!(
                packet,
                "\x1b_Ga=t,t=d,f=24,o=z,s={},v={},i={id},q=2,m={more};",
                image.width(), image.height(),
            )?;
        } else {
            write!(packet, "\x1b_Gm={more},q=2;")?;
        }
        packet.extend_from_slice(chunk);
        packet.extend_from_slice(b"\x1b\\");
    }
    // Synchronized update covers only the fast placement swap, not the upload.
    // Save/restore the cursor so Ratatui's tracked cursor is unchanged.
    write!(packet, "\x1b[?2026h\x1b7\x1b[{};{}H", area.y + 1, area.x + 1)?;
    write!(packet, "\x1b_Ga=p,i={id},p=1,c={},r={},C=1,q=2;\x1b\\", area.width, area.height)?;
    if let Some(old) = previous {
        write!(packet, "\x1b_Ga=d,d=I,i={old},q=2;\x1b\\")?;
    }
    packet.extend_from_slice(b"\x1b8\x1b[?2026l");
    Ok(packet)
}

impl KittyVideo {
    pub fn show(
        &mut self,
        image: &RgbImage,
        area: ratatui::layout::Rect,
        new_frame: bool,
    ) -> io::Result<()> {
        if !new_frame && self.area == Some(area) {
            return Ok(());
        }
        if self.area != Some(area) && std::env::var_os("AUDRUNE_GAME_DEBUG").is_some() {
            ui_debug(format_args!("[game kitty video] placement={area:?}"));
        }
        let previous = self.area.map(|_| self.id);
        let next = if previous.is_some() { self.id ^ 0x00800000 } else { self.id };
        let packet = kitty_frame_packet(next, previous, image, area)?;
        let mut stdout = io::stdout().lock();
        stdout.write_all(&packet)?;
        stdout.flush()?;
        self.id = next;
        self.area = Some(area);
        Ok(())
    }

    pub fn clear(&mut self) -> io::Result<()> {
        if self.area.take().is_some() {
            let mut stdout = io::stdout().lock();
            write!(stdout, "\x1b_Ga=d,d=I,i={},q=2;\x1b\\", self.id)?;
            stdout.flush()?;
        }
        Ok(())
    }
}

impl Drop for KittyVideo {
    fn drop(&mut self) {
        let _ = self.clear();
    }
}

fn data_dir() -> io::Result<PathBuf> {
    let base = crate::platform::data_base()
        .ok_or_else(|| io::Error::other("No data directory"))?;
    Ok(base.join("audrune/freedoom"))
}
const GAME_FILES: [&str; 3] = [crate::platform::PRBOOM_LIBRARY, "prboom.wad", "freedoom1.wad"];

struct GamePaths {
    assets: PathBuf,
    state: PathBuf,
}

// Prefer the installed immutable payload, then the portable/development
// payload. Keep the old user-installed files as a compatibility fallback.
// Never load a native library based on the caller's working directory.
fn asset_dir(exe: &std::path::Path, state: &std::path::Path) -> io::Result<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(bin) = exe.parent() {
        candidates.push(bin.join("assets/freedoom"));
        if let Some(prefix) = bin.parent() {
            candidates.push(prefix.join("share/audrune/freedoom"));
            if prefix.file_name().is_some_and(|name| name == "target")
                && let Some(project) = prefix.parent()
            {
                candidates.push(project.join("assets/freedoom"));
            }
        }
    }
    candidates.push(state.to_path_buf());
    candidates.into_iter()
        .find(|dir| GAME_FILES.iter().all(|name| dir.join(name).is_file()))
        .ok_or_else(|| io::Error::other("Optional game data is missing. Reinstall the complete Audrune package."))?
        .canonicalize()
}

fn game_paths() -> io::Result<GamePaths> {
    let state = data_dir()?;
    let assets = asset_dir(&std::env::current_exe()?, &state)?;
    std::fs::create_dir_all(&state)?;
    Ok(GamePaths { assets, state: state.canonicalize()? })
}

// Enable true press/release reporting only while the game has keyboard focus.
// The guard restores the terminal even if the player exits with an error.
#[derive(Default)]
pub struct GameKeyboard {
    active: bool,
    supported: Option<bool>,
    enhanced: bool,
}
impl GameKeyboard {
    pub fn set_active(&mut self, active: bool) -> bool {
        if active == self.active {
            return false;
        }
        self.active = active;
        let mut stdout = io::stdout();
        if active {
            let supported = *self.supported.get_or_insert_with(|| {
                crossterm::terminal::supports_keyboard_enhancement().unwrap_or(false)
            });
            // Crossterm's Windows backend reads Win32 KEY_EVENT records,
            // including key-up, independently of Kitty keyboard negotiation.
            // The progressive-protocol probe always returns false on Windows.
            if cfg!(windows) {
                self.enhanced = true;
            } else if supported {
                let flags = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                    | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
                    | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES;
                self.enhanced = execute!(stdout, PushKeyboardEnhancementFlags(flags)).is_ok();
            }
            let _ = execute!(stdout, EnableFocusChange);
        } else {
            if self.enhanced && !cfg!(windows) {
                let _ = execute!(stdout, PopKeyboardEnhancementFlags);
            }
            let _ = execute!(stdout, DisableFocusChange);
            self.enhanced = false;
        }
        true
    }
    pub fn enhanced(&self) -> bool {
        self.enhanced
    }
}
impl Drop for GameKeyboard {
    fn drop(&mut self) {
        self.set_active(false);
    }
}

fn normalized_key(key: KeyCode) -> KeyCode {
    match key {
        KeyCode::Char(c) => KeyCode::Char(c.to_ascii_lowercase()),
        other => other,
    }
}

// PrBoom classic layout (verified against upstream libretro.c):
// X fires, A uses/selects, B is strafe/cancel. WASD strafes;
// arrows (or Q/R) turn, giving independently held move/turn/fire.
fn button_for(key: KeyCode) -> Option<u8> {
    Some(match normalized_key(key) {
        KeyCode::Up | KeyCode::Char('w') => 4,
        KeyCode::Down | KeyCode::Char('s') => 5,
        KeyCode::Left | KeyCode::Char('q') => 6,
        KeyCode::Right | KeyCode::Char('r') => 7,
        KeyCode::Char('a' | 'z') => 10,
        KeyCode::Char('d' | 'c') => 11,
        KeyCode::Char(' ' | 'f') => 9,
        KeyCode::Char('e') | KeyCode::Enter => 8,
        KeyCode::Backspace => 0,
        KeyCode::Char('m') | KeyCode::Esc => 3,
        KeyCode::Modifier(ModifierKeyCode::LeftShift | ModifierKeyCode::RightShift) => 1,
        KeyCode::Char('[') => 12,
        KeyCode::Char(']') => 13,
        _ => return None,
    })
}

/// Translate native press/release events to the worker's held input protocol.
/// Terminals without real releases retain the short-pulse fallback.
#[derive(Default)]
struct DoomKeys {
    pressed: HashSet<KeyCode>,
}
impl DoomKeys {
    fn clear(&mut self) {
        self.pressed.clear();
    }
    fn event(&mut self, key: KeyEvent, enhanced: bool) -> Option<u8> {
        let code = normalized_key(key.code);
        let button = button_for(code)?;
        if !enhanced {
            return matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat)
                .then_some(0x40 | button);
        }
        match key.kind {
            KeyEventKind::Press | KeyEventKind::Repeat => {
                self.pressed.insert(code).then_some(button)
            }
            KeyEventKind::Release => {
                // Releasing one alias (W, Up) must not release the other.
                let was_pressed = self.pressed.remove(&code);
                (was_pressed && !self.pressed.iter().any(|key| button_for(*key) == Some(button)))
                    .then_some(0x80 | button)
            }
        }
    }
}

pub const GAME_SIZE_KEY_LABEL: &str = if cfg!(windows) { "F9" } else { "F11" };
pub fn is_resize_key(code: KeyCode) -> bool {
    code == KeyCode::F(11) || (cfg!(windows) && code == KeyCode::F(9))
}

// Win32 autorepeat arrives as another Press, not Repeat. Track resize keys
// across focus transitions so holding F9 never oscillates the pane size.
#[derive(Default)]
struct ResizeGate {
    held: HashSet<KeyCode>,
}
impl ResizeGate {
    fn clear(&mut self) {
        self.held.clear();
    }
    fn event(&mut self, key: KeyEvent, native_releases: bool) -> bool {
        if !native_releases {
            return key.kind == KeyEventKind::Press;
        }
        match key.kind {
            KeyEventKind::Press => self.held.insert(key.code),
            KeyEventKind::Repeat => false,
            KeyEventKind::Release => {
                self.held.remove(&key.code);
                false
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameKind { Doom, Mayor, Train, Civ, Tower, Flare }
impl GameKind {
    pub fn is_mouse(self) -> bool { matches!(self, Self::Train | Self::Civ | Self::Tower | Self::Flare) }
    pub fn title(self) -> &'static str {
        match self { Self::Doom => "Freedoom", Self::Mayor => "Mayor", Self::Train => "OpenTTD", Self::Civ => "Freeciv", Self::Tower => "Tower", Self::Flare => "Flare" }
    }
}
// Repeated Tab events can cross the music/game input ownership boundary.
 // A quiet interval makes autorepeat a single focus transition even on terminals
 // that report repeats as ordinary presses instead of KeyEventKind::Repeat.
#[derive(Default)]
struct FocusGate(Option<Instant>);
impl FocusGate {
    fn accept(&mut self, now: Instant) -> bool {
        let allowed = self.0.is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_millis(350));
        self.0 = Some(now);
        allowed
    }
}
pub(crate) fn ui_debug(message: std::fmt::Arguments<'_>) {
    if std::env::var_os("AUDRUNE_GAME_DEBUG").is_none() { return; }
    let base = crate::platform::state_base();
    if let Some(base)=base {
        let dir=base.join("audrune");
        if std::fs::create_dir_all(&dir).is_ok() {
            if let Ok(mut file)=std::fs::OpenOptions::new().create(true).append(true).open(dir.join("game-ui.log")) {
                let _=writeln!(file,"{message}");
            }
        }
    }
}
pub struct Game {
    focus_gate: Arc<Mutex<FocusGate>>,
    resize_gate: Arc<Mutex<ResizeGate>>,
    kind: GameKind,
    viewport: Arc<Mutex<Option<crate::choochoo::Viewport>>>,
    child: Child,
    input: Arc<Mutex<Option<ChildStdin>>>,
    latest: Arc<Mutex<Option<RgbImage>>>,
    ended: Arc<AtomicBool>,
}
// The native core writes directly to stdout/stderr. The worker reserves
// stdout for frames and redirects engine stdout to stderr, so stderr must
// never inherit the interactive player's terminal.
fn configure_worker_stdio(
    command: &mut Command,
    dir: &std::path::Path,
    debug: bool,
) -> io::Result<()> {
    let stderr = if debug {
        Stdio::from(File::create(dir.join("worker.log"))?)
    } else {
        Stdio::null()
    };
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(stderr);
    Ok(())
}

impl Game {
    pub fn start(kind: GameKind) -> io::Result<Self> {
        let (state, flag) = match kind {
            GameKind::Doom => (game_paths()?.state, "--freedoom-worker"),
            GameKind::Mayor => (crate::mayor::paths()?.1, "--mayor-worker"),
            GameKind::Train => { #[cfg(unix)] crate::choochoo::xvfb()?; (crate::choochoo::paths(kind)?.1, "--choochoo-worker") },
            GameKind::Civ => { #[cfg(unix)] crate::choochoo::xvfb()?; (crate::choochoo::paths(kind)?.1, "--onemoreturn-worker") },
            GameKind::Tower => (crate::goingup::paths()?.1, "--goingup-worker"),
            GameKind::Flare => { #[cfg(unix)] crate::choochoo::xvfb()?; (crate::choochoo::paths(kind)?.1, "--lootgoblin-worker") },
        };
        let mut command = if cfg!(windows) && kind == GameKind::Tower {
            let (assets, _) = crate::goingup::paths()?;
            let mut cmd = Command::new(assets.join(crate::platform::TOWER_BINARY));
            cmd.arg(&state);
            cmd
        } else {
            let mut cmd = Command::new(std::env::current_exe()?);
            cmd.arg(flag);
            cmd
        };
        command.current_dir(&state);
        configure_worker_stdio(
            &mut command,
            &state,
            std::env::var_os("AUDRUNE_GAME_DEBUG").is_some(),
        )?;
        let mut child = command.spawn()?;
        let input = Arc::new(Mutex::new(child.stdin.take()));
        let mut output = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("No game frame pipe"))?;
        let latest = Arc::new(Mutex::new(None));
        let frames = latest.clone();
        let ended = Arc::new(AtomicBool::new(false));
        let end = ended.clone();
        thread::spawn(move || {
            while let Ok(frame) = read_frame(&mut output) {
                *frames.lock().unwrap_or_else(|e| e.into_inner()) = Some(frame);
            }
            end.store(true, Ordering::Release);
        });
        Ok(Self {
            focus_gate: Arc::new(Mutex::new(FocusGate::default())),
            resize_gate: Arc::new(Mutex::new(ResizeGate::default())),
            kind,
            viewport: Arc::new(Mutex::new(None)),
            child,
            input,
            latest,
            ended,
        })
    }
    pub fn frame(&self) -> Option<RgbImage> {
        self.latest.try_lock().ok()?.take()
    }
    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }
    pub fn clear_keys(&self) {
        reset_input(&self.input, self.kind);
        self.resize_gate.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    pub fn set_viewport(&self, viewport: Option<crate::choochoo::Viewport>) {
        *self.viewport.lock().unwrap_or_else(|e|e.into_inner())=viewport;
    }
    pub fn request_focus_toggle(&self) -> bool {
        self.focus_gate.lock().unwrap_or_else(|e|e.into_inner()).accept(Instant::now())
    }
    pub fn request_resize(&self, key: KeyEvent) -> bool {
        self.resize_gate.lock().unwrap_or_else(|e| e.into_inner()).event(key, cfg!(windows))
    }
    pub fn start_input(&self, enhanced: bool, pixel_mouse: bool) -> GameInput {
        GameInput::start(self.input.clone(), enhanced, self.kind, self.viewport.clone(), pixel_mouse, self.focus_gate.clone(), self.resize_gate.clone())
    }
}
impl Drop for Game {
    fn drop(&mut self) {
        self.input.lock().unwrap_or_else(|e| e.into_inner()).take();
        let deadline = Instant::now() + Duration::from_millis(if self.kind == GameKind::Tower { 1200 } else { 300 });
        while Instant::now() < deadline {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn send_packet(input: &Mutex<Option<ChildStdin>>, bytes: &[u8]) {
    if let Some(input) = &mut *input.lock().unwrap_or_else(|e| e.into_inner()) {
        let _ = input.write_all(bytes);
    }
}
fn send_button(input: &Mutex<Option<ChildStdin>>, byte: u8) { send_packet(input, &[byte]); }
fn reset_input(input: &Mutex<Option<ChildStdin>>, kind: GameKind) {
    if kind.is_mouse() { send_packet(input,&crate::choochoo::RESET); }
    else { send_button(input,0xff); }
}
pub enum GameAction {
    Music,
    Close,
    ToggleSize,
}

/// While the game owns focus, the input reader is the sole consumer of
/// terminal events. It dispatches key changes without waiting for a draw.
pub struct GameInput {
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
    actions: mpsc::Receiver<GameAction>,
    mouse: bool,
    pixel_mouse: bool,
}
impl GameInput {
    fn start(input: Arc<Mutex<Option<ChildStdin>>>, enhanced: bool, kind: GameKind, viewport: Arc<Mutex<Option<crate::choochoo::Viewport>>>, pixel_mouse: bool, focus_gate: Arc<Mutex<FocusGate>>, resize_gate: Arc<Mutex<ResizeGate>>) -> Self {
        let mouse = kind.is_mouse();
        let pixel_mouse = mouse && pixel_mouse;
        if mouse {
            let mut stdout=io::stdout();
            let _=execute!(stdout,event::EnableMouseCapture);
            if pixel_mouse { let _=write!(stdout,"\x1b[?1016h"); let _=stdout.flush(); }
        }
        let stop = Arc::new(AtomicBool::new(false));
        let should_stop = stop.clone();
        let (tx, actions) = mpsc::channel();
        let handle = thread::spawn(move || {
            let debug = std::env::var_os("AUDRUNE_GAME_DEBUG").is_some();
            if debug {
                ui_debug(format_args!("[game input] keyboard mode: {}", if enhanced { "held/released" } else { "pulse fallback" }));
            }
            let mut doom_keys = DoomKeys::default();
            while !should_stop.load(Ordering::Acquire) {
                match event::poll(Duration::from_millis(10)) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(_) => {
                        let _ = tx.send(GameAction::Music);
                        break;
                    }
                }
                if should_stop.load(Ordering::Acquire) {
                    break;
                }
                match event::read() {
                    Ok(Event::FocusLost) => {
                        doom_keys.clear();
                        resize_gate.lock().unwrap_or_else(|e| e.into_inner()).clear();
                        reset_input(&input, kind);
                    }
                    Ok(Event::Mouse(mouse)) if kind.is_mouse() => {
                        let area=*viewport.lock().unwrap_or_else(|e|e.into_inner());
                        if let Some(packet)=crate::choochoo::mouse(mouse,area,pixel_mouse) { send_packet(&input,&packet); }
                    }
                    Ok(Event::Key(key)) => {
                        if kind == GameKind::Tower && matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat)
                            && (key.code == KeyCode::BackTab || (key.code == KeyCode::Tab && key.modifiers.contains(crossterm::event::KeyModifiers::SHIFT))) {
                            send_packet(&input, &[5,0,9,255,0,0,0,0]);
                            continue;
                        }
                        match (key.code, key.kind) {
                            (KeyCode::Tab, KeyEventKind::Press | KeyEventKind::Repeat) => {
                                let allowed=focus_gate.lock().unwrap_or_else(|e|e.into_inner()).accept(Instant::now());
                                if key.kind == KeyEventKind::Press && allowed {
                                    let _ = tx.send(GameAction::Music);
                                    break;
                                }
                                continue;
                            }
                            (KeyCode::F(12), KeyEventKind::Press) => {
                                let _ = tx.send(GameAction::Close);
                                break;
                            }
                            _ => {}
                        }
                        if is_resize_key(key.code) || (key.code == KeyCode::Char('+') && !kind.is_mouse()) {
                            if resize_gate.lock().unwrap_or_else(|e| e.into_inner()).event(key, cfg!(windows)) {
                                let _ = tx.send(GameAction::ToggleSize);
                            }
                            continue;
                        }
                        if kind == GameKind::Flare {
                            if let Some(packet)=crate::choochoo::flare_key(key,enhanced) { send_packet(&input,&packet); }
                            continue;
                        }
                        if kind.is_mouse() {
                            if let Some(packet)=crate::choochoo::key(key) { send_packet(&input,&packet); }
                            continue;
                        }
                        if kind == GameKind::Mayor {
                            if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                                if let Some(byte) = crate::mayor::command(key.code) { send_button(&input, byte); }
                            }
                            continue;
                        }
                        let button = button_for(key.code).unwrap_or(0);
                        let message = doom_keys.event(key, enhanced);
                        if let Some(byte) = message {
                            send_button(&input, byte);
                            if debug {
                                ui_debug(format_args!("[game input] button {button} {:?} code={byte:02x}", key.kind));
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(_) => {
                        let _ = tx.send(GameAction::Music);
                        break;
                    }
                }
            }
            reset_input(&input, kind);
        });
        Self {
            stop,
            thread: Some(handle),
            actions,
            mouse,
            pixel_mouse,
        }
    }
    pub fn action(&self) -> Option<GameAction> {
        match self.actions.try_recv() {
            Ok(action) => Some(action),
            Err(mpsc::TryRecvError::Disconnected) => Some(GameAction::Music),
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }
}
impl Drop for GameInput {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        if self.mouse {
            let mut stdout=io::stdout();
            if self.pixel_mouse { let _=write!(stdout,"\x1b[?1016l"); }
            let _=execute!(stdout,event::DisableMouseCapture);
        }
    }
}

struct Buttons {
    held: u16,
    pulse_until: [Instant; 16],
}
impl Buttons {
    fn new(now: Instant) -> Self {
        Self {
            held: 0,
            pulse_until: [now; 16],
        }
    }
    fn event(&mut self, byte: u8, now: Instant) {
        if byte == 0xff {
            *self = Self::new(now);
            return;
        }
        let button = (byte & 15) as usize;
        match byte & 0xf0 {
            0x00 => {
                self.held |= 1 << button;
                self.pulse_until[button] = now + Duration::from_millis(80);
            }
            0x40 => self.pulse_until[button] = now + Duration::from_millis(220),
            0x80 => self.held &= !(1 << button),
            _ => {}
        }
    }
    fn mask(&self, now: Instant) -> u16 {
        self.pulse_until
            .iter()
            .enumerate()
            .fold(
                self.held,
                |mask, (i, t)| {
                    if *t > now { mask | (1 << i) } else { mask }
                },
            )
    }
}

fn read_frame(mut reader: impl Read) -> io::Result<RgbImage> {
    let mut header = [0u8; 8];
    reader.read_exact(&mut header)?;
    let w = u32::from_le_bytes(header[..4].try_into().unwrap());
    let h = u32::from_le_bytes(header[4..].try_into().unwrap());
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return Err(io::Error::other("Invalid game frame dimensions"));
    }
    let mut bytes = vec![0; w as usize * h as usize * 3];
    reader.read_exact(&mut bytes)?;
    RgbImage::from_raw(w, h, bytes).ok_or_else(|| io::Error::other("Invalid game frame"))
}

pub(crate) fn write_frame(mut out: impl Write, frame: &RgbImage) -> io::Result<()> {
    out.write_all(&frame.width().to_le_bytes())?;
    out.write_all(&frame.height().to_le_bytes())?;
    out.write_all(frame.as_raw())?;
    out.flush()
}

// libretro ABI, from upstream libretro.h. Only the software-video and
// joypad portions are used; game audio is muted to preserve music playback.
#[repr(C)]
struct RetroGameInfo {
    path: *const c_char,
    data: *const c_void,
    size: usize,
    meta: *const c_char,
}
#[repr(C)]
#[derive(Default)]
struct Geometry {
    base_width: u32,
    base_height: u32,
    max_width: u32,
    max_height: u32,
    aspect_ratio: f32,
}
#[repr(C)]
#[derive(Default)]
struct Timing {
    fps: f64,
    sample_rate: f64,
}
#[repr(C)]
#[derive(Default)]
struct AvInfo {
    geometry: Geometry,
    timing: Timing,
}
#[repr(C)]
struct Variable {
    key: *const c_char,
    value: *const c_char,
}

struct Host {
    assets_directory: CString,
    save_directory: CString,
    core_path: CString,
    options: HashMap<Vec<u8>, CString>,
    pixel_format: u32,
    frame: Option<RgbImage>,
    capture: bool,
    buttons: u16,
    shutdown: bool,
}
thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}
type RetroLog = unsafe extern "C" fn(libc::c_int, *const c_char, ...);
unsafe extern "C" {
    fn audrune_retro_log(level: libc::c_int, format: *const c_char, ...);
}
unsafe extern "C" fn environment(cmd: u32, data: *mut c_void) -> bool {
    HOST.with(|host| {
        let Ok(mut host) = host.try_borrow_mut() else {
            return false;
        };
        let Some(host) = host.as_mut() else {
            return false;
        };
        if cmd == 7 {
            host.shutdown = true;
            return true;
        }
        if data.is_null() {
            return false;
        }
        // SAFETY: libretro defines the pointer type for each environment command.
        unsafe {
            match cmd {
                3 => {
                    *data.cast::<bool>() = true;
                    true
                } // can duplicate frames
                9 | 30 => {
                    *data.cast::<*const c_char>() = host.assets_directory.as_ptr();
                    true
                }
                31 => {
                    *data.cast::<*const c_char>() = host.save_directory.as_ptr();
                    true
                }
                19 => {
                    *data.cast::<*const c_char>() = host.core_path.as_ptr();
                    true
                }
                10 => {
                    let value = *data.cast::<u32>();
                    if value <= 2 {
                        host.pixel_format = value;
                        true
                    } else {
                        false
                    }
                }
                11 | 18 | 32 | 35 | 37 => true, // descriptors, no-game, AV, controller info, geometry
                15 => {
                    let variable = &mut *data.cast::<Variable>();
                    if variable.key.is_null() {
                        return false;
                    }
                    let key = CStr::from_ptr(variable.key).to_bytes();
                    variable.value = host
                        .options
                        .get(key)
                        .map_or(std::ptr::null(), |v| v.as_ptr());
                    !variable.value.is_null()
                }
                16 => {
                    let variables = data.cast::<Variable>();
                    for i in 0..512 {
                        let v = &*variables.add(i);
                        if v.key.is_null() {
                            break;
                        }
                        if v.value.is_null() {
                            continue;
                        }
                        let key = CStr::from_ptr(v.key).to_bytes().to_vec();
                        let text = CStr::from_ptr(v.value).to_string_lossy();
                        if let Some((_, choices)) = text.split_once(';') {
                            let default = choices.trim().split('|').next().unwrap_or("").trim();
                            let default = match key.as_slice() {
                                b"prboom-find_recursive_on" => "disabled",
                                // The core can combine classic D-pad controls and mouse input.
                                b"prboom-mouse_on" => "enabled",
                                _ => default,
                            };
                            if let Ok(value) = CString::new(default) {
                                host.options.entry(key).or_insert(value);
                            }
                        }
                    }
                    true
                }
                17 => {
                    *data.cast::<bool>() = false;
                    true
                }
                27 => {
                    *data.cast::<RetroLog>() = audrune_retro_log;
                    true
                }
                24 => {
                    *data.cast::<u64>() = 1 << 1;
                    true
                } // joypad
                39 => {
                    *data.cast::<u32>() = 0;
                    true
                } // English
                51 => true, // joypad bitmask input
                52 => {
                    *data.cast::<u32>() = 0;
                    true
                } // legacy core options API
                _ => false,
            }
        }
    })
}
unsafe extern "C" fn video(data: *const c_void, w: u32, h: u32, pitch: usize) {
    if data.is_null() || data as usize == usize::MAX || w == 0 || h == 0 || w > 1024 || h > 1024 {
        return;
    }
    HOST.with(|host| {
        let Ok(mut host) = host.try_borrow_mut() else {
            return;
        };
        let Some(host) = host.as_mut() else {
            return;
        };
        if !host.capture {
            return;
        }
        let bpp = if host.pixel_format == 1 { 4 } else { 2 };
        if pitch < w as usize * bpp || pitch > 1024 * 16 {
            return;
        }
        let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
        for y in 0..h as usize {
            // SAFETY: the core provides pitch bytes per row for this callback.
            let row = unsafe {
                std::slice::from_raw_parts(data.cast::<u8>().add(y * pitch), w as usize * bpp)
            };
            for p in row.chunks_exact(bpp) {
                let (r, g, b) = if bpp == 4 {
                    let v = u32::from_ne_bytes([p[0], p[1], p[2], p[3]]);
                    ((v >> 16) as u8, (v >> 8) as u8, v as u8)
                } else {
                    let v = u16::from_ne_bytes([p[0], p[1]]);
                    let five = |x: u16| ((x * 255) / 31) as u8;
                    if host.pixel_format == 2 {
                        (
                            five((v >> 11) & 31),
                            (((v >> 5) & 63) * 255 / 63) as u8,
                            five(v & 31),
                        )
                    } else {
                        (five((v >> 10) & 31), five((v >> 5) & 31), five(v & 31))
                    }
                };
                rgb.extend_from_slice(&[r, g, b]);
            }
        }
        host.frame = RgbImage::from_raw(w, h, rgb);
    });
}
unsafe extern "C" fn audio_sample(_: i16, _: i16) {}
unsafe extern "C" fn audio_batch(_: *const i16, frames: usize) -> usize {
    frames
}
unsafe extern "C" fn input_poll() {}
// Supplement the classic turn keys with a modest relative horizontal mouse
// movement. Left/right cancel when held together; WASD/fire/use are unaffected.
// Windows playtesting found the classic turning a little slow.
const TURN_BOOST: i16 = if cfg!(windows) { 8 } else { 6 };
fn turn_delta(buttons: u16) -> i16 {
    let left = (buttons >> 6) & 1;
    let right = (buttons >> 7) & 1;
    (right as i16 - left as i16) * TURN_BOOST
}
unsafe extern "C" fn input_state(port: u32, device: u32, _: u32, id: u32) -> i16 {
    if port != 0 {
        return 0;
    }
    HOST.with(|host| {
        let Ok(host) = host.try_borrow() else {
            return 0;
        };
        let buttons = host.as_ref().map_or(0, |h| h.buttons);
        match device & 255 {
            1 if id == 256 => buttons as i16, // joypad bitmask
            1 if id < 16 => ((buttons >> id) & 1) as i16,
            2 if id == 0 => turn_delta(buttons), // relative mouse X
            _ => 0,
        }
    })
}

pub fn worker() -> io::Result<()> {
    let paths = game_paths()?;
    let core_path = paths.assets.join(crate::platform::PRBOOM_LIBRARY);
    let wad_path = paths.assets.join("freedoom1.wad");
    let cpath = |path: &std::path::Path| {
        crate::platform::c_path(path)
    };
    let wad = cpath(&wad_path)?;
    let assets_directory = cpath(&paths.assets)?;
    let save_directory = cpath(&paths.state)?;
    let core = cpath(&core_path)?;
    HOST.with(|h| {
        *h.borrow_mut() = Some(Host {
            assets_directory,
            save_directory,
            core_path: core,
            options: HashMap::new(),
            pixel_format: 0,
            frame: None,
            capture: true,
            buttons: 0,
            shutdown: false,
        })
    });
    // Reserve the original stdout for binary frames. Any upstream engine
    // printf/log messages then go to stderr, never into the frame stream.
    let mut out = crate::platform::reserve_frame_stdout()?;
    let running = Arc::new(AtomicBool::new(true));
    let alive = running.clone();
    let keys = Arc::new(Mutex::new(Buttons::new(Instant::now())));
    let input = keys.clone();
    thread::spawn(move || {
        let mut stdin = io::stdin().lock();
        let mut bytes = [0u8; 128];
        while let Ok(n) = stdin.read(&mut bytes) {
            if n == 0 {
                break;
            }
            let now = Instant::now();
            let mut keys = input.lock().unwrap_or_else(|e| e.into_inner());
            for &key in &bytes[..n] {
                keys.event(key, now);
            }
        }
        alive.store(false, Ordering::Release);
    });
    // Only the game worker opens the optional native core. Function signatures
    // are the public libretro ABI and the library lives through deinit.
    unsafe {
        let lib = libloading::Library::new(&core_path).map_err(io::Error::other)?;
        macro_rules! symbol {
            ($name:literal, $ty:ty) => {
                *lib.get::<$ty>(concat!($name, "\0").as_bytes())
                    .map_err(io::Error::other)?
            };
        }
        type Env = unsafe extern "C" fn(u32, *mut c_void) -> bool;
        type Video = unsafe extern "C" fn(*const c_void, u32, u32, usize);
        type Audio = unsafe extern "C" fn(i16, i16);
        type AudioBatch = unsafe extern "C" fn(*const i16, usize) -> usize;
        type Poll = unsafe extern "C" fn();
        type Input = unsafe extern "C" fn(u32, u32, u32, u32) -> i16;
        type Void = unsafe extern "C" fn();
        let api = symbol!("retro_api_version", unsafe extern "C" fn() -> u32);
        if api() != 1 {
            return Err(io::Error::other("Unsupported libretro API"));
        }
        symbol!("retro_set_environment", unsafe extern "C" fn(Env))(environment);
        symbol!("retro_set_video_refresh", unsafe extern "C" fn(Video))(video);
        symbol!("retro_set_audio_sample", unsafe extern "C" fn(Audio))(audio_sample);
        symbol!(
            "retro_set_audio_sample_batch",
            unsafe extern "C" fn(AudioBatch)
        )(audio_batch);
        symbol!("retro_set_input_poll", unsafe extern "C" fn(Poll))(input_poll);
        symbol!("retro_set_input_state", unsafe extern "C" fn(Input))(input_state);
        let init = symbol!("retro_init", Void);
        let deinit = symbol!("retro_deinit", Void);
        let load = symbol!(
            "retro_load_game",
            unsafe extern "C" fn(*const RetroGameInfo) -> bool
        );
        let unload = symbol!("retro_unload_game", Void);
        let run = symbol!("retro_run", Void);
        let av_info = symbol!(
            "retro_get_system_av_info",
            unsafe extern "C" fn(*mut AvInfo)
        );
        let controller = symbol!(
            "retro_set_controller_port_device",
            unsafe extern "C" fn(u32, u32)
        );
        init();
        let info = RetroGameInfo {
            path: wad.as_ptr(),
            data: std::ptr::null(),
            size: 0,
            meta: std::ptr::null(),
        };
        if !load(&info) {
            deinit();
            return Err(io::Error::other("PrBoom could not load Freedoom"));
        }
        controller(0, 1);
        let mut av = AvInfo::default();
        av_info(&mut av);
        let fps = if (10. ..=120.).contains(&av.timing.fps) {
            av.timing.fps
        } else {
            35.
        };
        let interval = Duration::from_secs_f64(1. / fps);
        let mut next_frame = Instant::now();
        let mut last_sent = Instant::now() - Duration::from_secs(1);
        let debug = std::env::var_os("AUDRUNE_GAME_DEBUG").is_some();
        let mut metric_start = Instant::now();
        let mut ticks = 0u32;
        let mut frames = 0u32;
        let mut previous_mask = 0u16;
        if debug {
            eprintln!("[freedoom worker] requested engine FPS={fps:.2}");
        }

        while running.load(Ordering::Acquire) {
            let now = Instant::now();
            let mask = keys.lock().unwrap_or_else(|e| e.into_inner()).mask(now);
            if debug && mask != previous_mask {
                eprintln!("[freedoom worker] buttons={mask:04x}");
                previous_mask = mask;
            }
            let capture = last_sent.elapsed() >= Duration::from_millis(45);
            HOST.with(|h| {
                if let Some(host) = h.borrow_mut().as_mut() {
                    host.buttons = mask;
                    host.capture = capture;
                }
            });
            run();
            ticks += 1;
            let shutdown = HOST.with(|h| h.borrow().as_ref().is_some_and(|h| h.shutdown));
            if shutdown {
                break;
            }
            // Keep gameplay at core speed, but cap expensive terminal frames.
            if capture {
                let frame =
                    HOST.with(|h| h.borrow_mut().as_mut().and_then(|host| host.frame.take()));
                if let Some(frame) = frame {
                    if write_frame(&mut out, &frame).is_err() {
                        break;
                    }
                    last_sent = Instant::now();
                    frames += 1;
                }
            }
            if debug && metric_start.elapsed() >= Duration::from_secs(5) {
                let elapsed = metric_start.elapsed().as_secs_f64();
                eprintln!(
                    "[freedoom worker] {:.1} engine ticks/s, {:.1} video frames/s",
                    ticks as f64 / elapsed,
                    frames as f64 / elapsed
                );
                metric_start = Instant::now();
                ticks = 0;
                frames = 0;
            }
            next_frame += interval;
            if next_frame < Instant::now() - interval {
                next_frame = Instant::now();
            }
            thread::sleep(next_frame.saturating_duration_since(Instant::now()));
        }
        unload();
        deinit();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_held_inputs_survive_repeat_and_release_independently() {
        use crossterm::event::KeyModifiers;
        let press = |code| KeyEvent::new_with_kind(code, KeyModifiers::NONE, KeyEventKind::Press);
        let release = |code| KeyEvent::new_with_kind(code, KeyModifiers::NONE, KeyEventKind::Release);
        let mut keys = DoomKeys::default();
        let now = Instant::now();
        let mut buttons = Buttons::new(now);
        for code in [KeyCode::Char('w'), KeyCode::Right, KeyCode::Char(' ')] {
            buttons.event(keys.event(press(code), true).unwrap(), now);
            assert_eq!(keys.event(press(code), true), None);
        }
        assert_eq!(buttons.mask(now + Duration::from_secs(1)), (1 << 4) | (1 << 7) | (1 << 9));
        buttons.event(keys.event(press(KeyCode::Up), true).unwrap(), now);
        assert_eq!(keys.event(release(KeyCode::Char('w')), true), None);
        buttons.event(keys.event(release(KeyCode::Up), true).unwrap(), now);
        assert_eq!(buttons.mask(now + Duration::from_secs(1)), (1 << 7) | (1 << 9));
        buttons.event(keys.event(release(KeyCode::Right), true).unwrap(), now);
        buttons.event(keys.event(release(KeyCode::Char(' ')), true).unwrap(), now);
        assert_eq!(buttons.mask(now + Duration::from_secs(1)), 0);
        keys.clear();
        assert_eq!(keys.event(release(KeyCode::Char('w')), true), None);
        assert_eq!(keys.event(press(KeyCode::Char('w')), false), Some(0x44));
    }

    #[test]
    fn native_resize_key_toggles_once_per_physical_press() {
        use crossterm::event::KeyModifiers;
        let mut gate = ResizeGate::default();
        let press = KeyEvent::new_with_kind(KeyCode::F(9), KeyModifiers::NONE, KeyEventKind::Press);
        let release = KeyEvent::new_with_kind(KeyCode::F(9), KeyModifiers::NONE, KeyEventKind::Release);
        assert!(gate.event(press, true));
        assert!(!gate.event(press, true)); // Win32 sends repeated presses
        assert!(!gate.event(release, true));
        assert!(gate.event(press, true));
        gate.clear(); // terminal focus lost
        assert!(gate.event(press, true));
        assert_eq!(is_resize_key(KeyCode::F(9)), cfg!(windows));
        assert!(is_resize_key(KeyCode::F(11)));
        assert_eq!(GAME_SIZE_KEY_LABEL, if cfg!(windows) { "F9" } else { "F11" });
    }

    #[test]
    fn only_native_game_graphics_are_supported() {
        use ratatui_image::picker::ProtocolType;
        assert!(supports_graphics(ProtocolType::Kitty));
        assert!(supports_graphics(ProtocolType::Sixel));
        assert!(!supports_graphics(ProtocolType::Halfblocks));
        assert!(!supports_graphics(ProtocolType::Iterm2));
    }

    #[test]
    fn kitty_video_packet_places_full_rectangle_and_restores_cursor() {
        let image = RgbImage::from_pixel(320, 240, image::Rgb([42, 33, 77]));
        let area = ratatui::layout::Rect::new(28, 11, 61, 21);
        let packet = kitty_frame_packet(1234, Some(1235), &image, area).unwrap();
        let packet = String::from_utf8(packet).unwrap();
        assert!(packet.starts_with("\x1b_Ga=t,t=d,f=24,o=z,s=320,v=240,i=1234,"));
        let swap = packet.find("\x1b[?2026h\x1b7\x1b[12;29H").unwrap();
        let placed = packet.find("a=p,i=1234,p=1,c=61,r=21,C=1").unwrap();
        let deleted = packet.find("a=d,d=I,i=1235").unwrap();
        assert!(swap < placed && placed < deleted);
        assert!(packet.ends_with("\x1b\\\x1b8\x1b[?2026l"));
        assert!(packet[..swap].contains("m=0;"));
        assert!(!packet[..swap].contains("a=d"));
        let first = String::from_utf8(kitty_frame_packet(1234, None, &image, area).unwrap()).unwrap();
        assert!(!first.contains("a=d"));
    }

    #[test]
    fn turn_boost_only_changes_horizontal_turning() {
        assert_eq!(turn_delta(0), 0);
        assert_eq!(turn_delta(1 << 6), -TURN_BOOST);
        assert_eq!(turn_delta(1 << 7), TURN_BOOST);
        assert_eq!(turn_delta((1 << 6) | (1 << 7)), 0);
        assert_eq!(turn_delta((1 << 4) | (1 << 9)), 0);
        assert_eq!(turn_delta((1 << 7) | (1 << 4) | (1 << 9)), TURN_BOOST);
        assert_eq!(button_for(KeyCode::Char('m')), Some(3));
        assert_eq!(button_for(KeyCode::Char('[')), Some(12));
        assert_eq!(button_for(KeyCode::Char(']')), Some(13));
    }

    #[test]
    fn independent_held_buttons_and_focus_reset() {
        let now = Instant::now();
        let mut buttons = Buttons::new(now);
        assert_eq!(button_for(KeyCode::Char(' ')), Some(9));
        assert_eq!(button_for(KeyCode::Char('e')), Some(8));
        assert_eq!(button_for(KeyCode::Char('a')), Some(10));
        buttons.event(4, now); // W
        buttons.event(9, now); // Fire
        assert_eq!(
            buttons.mask(now + Duration::from_secs(3)),
            (1 << 4) | (1 << 9)
        );
        buttons.event(0x80 | 4, now + Duration::from_secs(3));
        assert_eq!(buttons.mask(now + Duration::from_secs(4)), 1 << 9);
        buttons.event(0xff, now + Duration::from_secs(4));
        assert_eq!(buttons.mask(now + Duration::from_secs(5)), 0);
        let later = now + Duration::from_secs(5);
        buttons.event(0x40 | 7, later);
        assert_eq!(buttons.mask(later + Duration::from_millis(100)), 1 << 7);
        assert_eq!(buttons.mask(later + Duration::from_millis(300)), 0);
    }

    #[test]
    fn bundled_assets_precede_legacy_user_files() {
        let root = std::env::temp_dir().join(format!("audrune-asset-test-{}", std::process::id()));
        let legacy = root.join("user");
        let native = root.join("usr/share/audrune/freedoom");
        let portable = root.join("portable/assets/freedoom");
        let dev = root.join("project/assets/freedoom");
        let install = |dir: &std::path::Path| {
            std::fs::create_dir_all(dir).unwrap();
            for name in GAME_FILES { std::fs::write(dir.join(name), []).unwrap(); }
        };
        install(&legacy);
        install(&native);
        install(&portable);
        install(&dev);
        for (exe, want) in [
            (root.join("usr/bin/audrune"), &native),
            (root.join("portable/audrune"), &portable),
            (root.join("project/target/release/audrune"), &dev),
            (root.join("other/audrune"), &legacy),
        ] {
            assert_eq!(asset_dir(&exe, &legacy).unwrap(), want.canonicalize().unwrap());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    fn worker_test_command() -> Command {
        #[cfg(unix)]
        {
            let mut command = Command::new("sh");
            command.args(["-c", "printf frame; printf engine-log >&2"]);
            command
        }
        #[cfg(windows)]
        {
            let mut command = Command::new("powershell.exe");
            command.args(["-NoProfile", "-NonInteractive", "-Command", "[Console]::Out.Write('frame'); [Console]::Error.Write('engine-log')"]);
            command
        }
    }

    #[test]
    fn worker_logs_never_inherit_terminal() {
        // Simulate native engine logs while preserving the binary frame pipe.
        let mut command = worker_test_command();
        configure_worker_stdio(&mut command, std::path::Path::new("."), false).unwrap();
        let output = command.output().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"frame");
        assert!(output.stderr.is_empty());

        let dir = std::env::temp_dir().join(format!(
            "audrune-worker-stdio-test-{}",
            std::process::id()
        ));
        std::fs::create_dir(&dir).unwrap();
        let mut command = worker_test_command();
        configure_worker_stdio(&mut command, &dir, true).unwrap();
        let output = command.output().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"frame");
        assert!(output.stderr.is_empty());
        assert_eq!(std::fs::read(dir.join("worker.log")).unwrap(), b"engine-log");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn frames_roundtrip_and_invalid_dimensions_rejected() {
        let frame = RgbImage::from_pixel(4, 3, image::Rgb([1, 2, 3]));
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &frame).unwrap();
        assert_eq!(read_frame(bytes.as_slice()).unwrap(), frame);
        assert!(read_frame(&[255; 8][..]).is_err());
    }
}

#[cfg(test)]
mod focus_tests {
    use super::*;
    #[test]
    fn focus_gate_requires_quiet_interval_across_input_owners() {
        let now=Instant::now();
        let mut gate=FocusGate::default();
        assert!(gate.accept(now));
        for ms in [50,100,200,300,400,500,600] {
            assert!(!gate.accept(now+Duration::from_millis(ms)));
        }
        assert!(gate.accept(now+Duration::from_millis(1000)));
    }
}
