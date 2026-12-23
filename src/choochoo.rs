//! Desktop game subprocesses, private virtual display, and terminal input transport.
use crate::freedoom::GameKind;
#[cfg(unix)]
#[path = "game_window.rs"]
mod game_window;
use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
#[cfg(unix)]
use image::RgbImage;
use ratatui::layout::Rect;
use std::{io, path::PathBuf};
#[cfg(unix)]
use std::{
    ffi::{CString, c_char, c_void},
    fs,
    io::{Read, Write},
    os::unix::{
        fs::{DirBuilderExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub const WIDTH: u32 = 640;
pub const HEIGHT: u32 = 480;
pub fn dimensions(kind: GameKind) -> (u32,u32) {
    match kind { GameKind::Civ => (1024,768), GameKind::Flare => (800,600), _ => (WIDTH,HEIGHT) }
}
#[cfg(unix)]
pub fn paths(kind: GameKind) -> io::Result<(PathBuf, PathBuf)> {
    let slug = match kind { GameKind::Civ => "onemoreturn", GameKind::Flare => "lootgoblin", _ => "choochoo" };
    let base = crate::platform::data_base()
        .ok_or_else(|| io::Error::other("No data directory"))?;
    let state = base.join("audrune").join(slug);
    let exe = std::env::current_exe()?;
    let bin = exe
        .parent()
        .ok_or_else(|| io::Error::other("No executable directory"))?;
    let mut candidates = vec![bin.join("assets").join(slug)];
    if let Some(p) = bin.parent() {
        candidates.push(p.join("share/audrune").join(slug));
        if p.file_name().is_some_and(|v| v == "target") {
            if let Some(project) = p.parent() {
                candidates.push(project.join("assets").join(slug));
            }
        }
    }
    let assets = candidates
        .into_iter()
        .find(|p| {
            p.join("capture.so").is_file() && if kind == GameKind::Civ {
                p.join("bin/freeciv-gtk3.22").is_file() && p.join("bin/freeciv-server").is_file()
                    && p.join("share/freeciv").is_dir()
            } else if kind == GameKind::Flare {
                p.join("flare").is_file() && p.join("mods/empyrean_campaign").is_dir() && p.join("mods/fantasycore").is_dir()
            } else {
                p.join("openttd").is_file() && p.join("baseset/opengfx-7.1/opengfx.obg").is_file()
            }
        })
        .ok_or_else(|| {
            io::Error::other(format!("{} payload missing. Reinstall the complete Audrune package.", kind.title()))
        })?;
    fs::create_dir_all(&state)?;
    Ok((assets.canonicalize()?, state.canonicalize()?))
}
#[cfg(unix)]
pub fn xvfb() -> io::Result<PathBuf> {
    if let Some(p) = std::env::var_os("AUDRUNE_CHOOCHOO_XVFB")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file())
    {
        return Ok(p);
    }
    for p in ["/usr/bin/Xvfb", "/usr/local/bin/Xvfb"] {
        if Path::new(p).is_file() {
            return Ok(p.into());
        }
    }
    Err(io::Error::other(
        "Headless display runtime is missing (Xvfb). Use the native Audrune package to install its dependencies.",
    ))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    pub rect: Rect,
    pub cell_width: u16,
    pub cell_height: u16,
    pub width: u32,
    pub height: u32,
}
impl Viewport {
    fn coords(&self, col: u16, row: u16, pixels: bool, clamp: bool) -> Option<(u16, u16)> {
        let cw = u32::from(self.cell_width.max(1));
        let ch = u32::from(self.cell_height.max(1));
        let (x, y) = if pixels {
            (u32::from(col), u32::from(row))
        } else {
            (u32::from(col) * cw + cw / 2, u32::from(row) * ch + ch / 2)
        };
        let left = u32::from(self.rect.x) * cw;
        let top = u32::from(self.rect.y) * ch;
        let w = u32::from(self.rect.width) * cw;
        let h = u32::from(self.rect.height) * ch;
        if w == 0 || h == 0 {
            return None;
        }
        if !clamp && (x < left || x >= left + w || y < top || y >= top + h) {
            return None;
        }
        Some((
            (x.saturating_sub(left).min(w - 1) * self.width / w) as u16,
            (y.saturating_sub(top).min(h - 1) * self.height / h) as u16,
        ))
    }
}
fn mods(m: KeyModifiers) -> u8 {
    u8::from(m.contains(KeyModifiers::SHIFT))
        | u8::from(m.contains(KeyModifiers::CONTROL)) * 2
        | u8::from(m.contains(KeyModifiers::ALT)) * 4
}
fn packet(op: u8, button: u8, x: u16, y: u16, m: u8) -> [u8; 8] {
    let a = x.to_le_bytes();
    let b = y.to_le_bytes();
    [op, button, a[0], a[1], b[0], b[1], m, 0]
}
pub const RESET: [u8; 8] = [0; 8];
fn button(b: MouseButton) -> u8 {
    match b {
        MouseButton::Left => 1,
        MouseButton::Middle => 2,
        MouseButton::Right => 3,
    }
}
pub fn mouse(e: MouseEvent, viewport: Option<Viewport>, pixels: bool) -> Option<[u8; 8]> {
    let (op, b, clamp) = match e.kind {
        MouseEventKind::Down(b) => (2, button(b), false),
        MouseEventKind::Up(b) => (3, button(b), true),
        MouseEventKind::Drag(_) => (1, 0, true),
        MouseEventKind::Moved => (1, 0, false),
        MouseEventKind::ScrollUp => (4, 4, false),
        MouseEventKind::ScrollDown => (4, 5, false),
        MouseEventKind::ScrollLeft => (4, 6, false),
        MouseEventKind::ScrollRight => (4, 7, false),
    };
    let Some((x, y)) = viewport.and_then(|v| v.coords(e.column, e.row, pixels, clamp)) else {
        return (op == 3).then_some(RESET);
    };
    Some(packet(op, b, x, y, mods(e.modifiers)))
}
pub fn key(e: KeyEvent) -> Option<[u8; 8]> {
    if !matches!(e.kind, KeyEventKind::Press | KeyEventKind::Repeat) { return None; }
    key_packet(e,5)
}
pub fn flare_key(e: KeyEvent, enhanced: bool) -> Option<[u8; 8]> {
    if enhanced {
        match e.kind {
            KeyEventKind::Press | KeyEventKind::Repeat => key_packet(e,6),
            KeyEventKind::Release => key_packet(e,7),
        }
    } else {
        key(e)
    }
}
fn key_packet(e: KeyEvent, op: u8) -> Option<[u8; 8]> {
    let mut m = mods(e.modifiers);
    let symbol = match e.code {
        KeyCode::Char(c) if c.is_ascii() => {
            if c.is_ascii_uppercase() {
                m |= 1;
            }
            c as u32
        }
        KeyCode::Esc => 0xff1b,
        KeyCode::Tab | KeyCode::BackTab => 0xff09,
        KeyCode::Enter => 0xff0d,
        KeyCode::Backspace => 0xff08,
        KeyCode::Left => 0xff51,
        KeyCode::Up => 0xff52,
        KeyCode::Right => 0xff53,
        KeyCode::Down => 0xff54,
        KeyCode::Delete => 0xffff,
        KeyCode::Home => 0xff50,
        KeyCode::End => 0xff57,
        KeyCode::PageUp => 0xff55,
        KeyCode::PageDown => 0xff56,
        KeyCode::F(n @ 1..=10) => 0xffbd + u32::from(n),
        _ => return None,
    };
    Some(packet(op, 0, symbol as u16, (symbol >> 16) as u16, m))
}
#[cfg(unix)]
struct Proc(Child);
#[cfg(unix)]
impl Drop for Proc {
    fn drop(&mut self) {
        // Terminate the entire private group, including any game server.
        unsafe { libc::kill(-(self.0.id() as i32), libc::SIGTERM); }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
#[cfg(unix)]
fn spawn(c: &mut Command) -> io::Result<Proc> {
    // The worker owns both processes; a crash or forced exit terminates them.
    c.process_group(0);
    unsafe {
        c.pre_exec(|| {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::getppid() == 1 {
                return Err(io::Error::other("Worker exited"));
            }
            Ok(())
        });
    }
    Ok(Proc(
        c.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()?,
    ))
}
#[cfg(unix)]
struct PrivateDir(PathBuf);
#[cfg(unix)]
impl Drop for PrivateDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[cfg(unix)]
fn private_display() -> io::Result<(PrivateDir, PathBuf, String)> {
    let mut random = [0u8; 16];
    fs::File::open("/dev/urandom")?.read_exact(&mut random)?;
    let suffix = u64::from_le_bytes(random[..8].try_into().unwrap());
    let path = std::env::temp_dir().join(format!(
        "audrune-choochoo-{}-{suffix:x}",
        std::process::id()
    ));
    fs::DirBuilder::new().mode(0o700).create(&path)?;
    let dir = PrivateDir(path);
    let auth = dir.0.join("Xauthority");
    let n = 1000 + (suffix % 50000);
    let display = format!(":{n}");
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&auth)?;
    f.write_all(&65535u16.to_be_bytes())?; // FamilyWild, private cookie restricted to this display number.
    for v in [
        b"".as_slice(),
        n.to_string().as_bytes(),
        b"MIT-MAGIC-COOKIE-1".as_slice(),
        random.as_slice(),
    ] {
        f.write_all(&(v.len() as u16).to_be_bytes())?;
        f.write_all(v)?;
    }
    Ok((dir, auth, display))
}
// Set a single INI option without discarding other OpenTTD preferences.
fn ini_option(text: &str, section: &str, key: &str, value: &str, replace: bool) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let header = format!("[{section}]");
    let setting = format!("{key} = {value}");
    if let Some(start) = lines.iter().position(|line| line.trim() == header) {
        let end = (start + 1..lines.len()).find(|&i| lines[i].trim_start().starts_with('[')).unwrap_or(lines.len());
        if let Some(index) = (start + 1..end).find(|&i| lines[i].split_once('=').is_some_and(|(k, _)| k.trim() == key)) {
            if replace { lines[index] = setting; }
        } else {
            lines.insert(end, setting);
        }
    } else {
        if !lines.is_empty() { lines.push(String::new()); }
        lines.push(header);
        lines.push(setting);
    }
    lines.join("\n") + "\n"
}
#[cfg(unix)]
fn prepare_train_profile(state: &Path) -> io::Result<()> {
    let private = state.join("private.cfg");
    let private_text = match fs::read_to_string(&private) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let updated_private = ini_option(&private_text, "network", "participate_survey", "no", false);
    if updated_private != private_text { fs::write(&private, updated_private)?; }
    let config = state.join("openttd.cfg");
    let original = match fs::read_to_string(&config) {
        Ok(text) => text,
        // 15.1 uses INI version 7. Fresh configurations must declare their
        // version or OpenTTD ignores private.cfg and shows the survey dialog.
        Err(e) if e.kind() == io::ErrorKind::NotFound => "[version]\nini_version = 7\n".into(),
        Err(e) => return Err(e),
    };
    // Also support legacy/versionless profiles: OpenTTD reads their network
    // settings from the generic config. Preserve any existing survey choice.
    let updated = ini_option(&original, "network", "participate_survey", "no", false);
    // In private Xvfb we manage window geometry ourselves. SDL fullscreen
    // can select a mode larger than the framebuffer on minimal SDL2-compat.
    let updated = ini_option(&updated, "misc", "fullscreen", "false", true);
    if updated != original || !config.exists() { fs::write(config, updated)?; }
    Ok(())
}
#[cfg(unix)]
fn prepare_flare_profile(config: &Path) -> io::Result<()> {
    let original = match fs::read_to_string(config) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => "music_volume=0\nsound_volume=0\nmouse_move=1\nrenderer=sdl\nmove_type_dimissed=1\nmax_fps=40\n".into(),
        Err(e) => return Err(e),
    };
    // Windowed mode avoids SDL_FULLSCREEN_DESKTOP selecting the container's
    // incorrect display size. Preserve all non-geometry preferences.
    let mut lines: Vec<String> = original.lines().map(str::to_owned).collect();
    for (key, value) in [("fullscreen", "0"), ("resolution_w", "800"), ("resolution_h", "600")] {
        let setting = format!("{key}={value}");
        if let Some(line) = lines.iter_mut().find(|line| line.split_once('=').is_some_and(|(k, _)| k.trim() == key)) {
            if line.trim() != setting { *line = setting; }
        } else { lines.push(setting); }
    }
    let updated = lines.join("\n") + "\n";
    if updated != original || !config.exists() { fs::write(config, updated)?; }
    Ok(())
}
#[cfg(unix)]
pub fn worker(kind: GameKind) -> io::Result<()> {
    let (assets, state) = paths(kind)?;
    let (width, height) = dimensions(kind);
    let screen = format!("{width}x{height}x24");
    let xvfb = xvfb()?;
    let _lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(state.join("session.lock"))?;
    use std::os::fd::AsRawFd;
    if unsafe { libc::flock(_lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::other(
            format!("Another {} session is already running.",kind.title()),
        ));
    }
    let (_private, auth, display) = private_display()?;
    // Only this single-purpose child process changes its Xauthority.
    unsafe {
        std::env::set_var("XAUTHORITY", &auth);
    }
    let mut server = spawn(
        Command::new(xvfb)
            .args([
                &display,
                "-screen",
                "0",
                &screen,
                "-nolisten",
                "tcp",
                "-noreset",
                "-auth",
            ])
            .arg(&auth),
    )?;
    let lib =
        unsafe { libloading::Library::new(assets.join("capture.so")) }.map_err(io::Error::other)?;
    macro_rules! sym {
        ($n:literal,$t:ty) => {
            unsafe {
                *lib.get::<$t>(concat!($n, "\0").as_bytes())
                    .map_err(io::Error::other)?
            }
        };
    }
    let open = sym!(
        "capture_open",
        unsafe extern "C" fn(*const c_char) -> *mut c_void
    );
    let close = sym!("capture_close", unsafe extern "C" fn(*mut c_void));
    let capture = sym!(
        "capture_frame",
        unsafe extern "C" fn(*mut c_void, *mut u8, i32, i32) -> i32
    );
    let event = sym!(
        "capture_event",
        unsafe extern "C" fn(*mut c_void, u32, u32, u32, u32, u32)
    );
    let display_c = CString::new(display.clone()).map_err(io::Error::other)?;
    let mut ctx = std::ptr::null_mut();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if server.0.try_wait()?.is_some() {
            return Err(io::Error::other("Virtual display exited during startup"));
        }
        ctx = unsafe { open(display_c.as_ptr()) };
        if !ctx.is_null() {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    if ctx.is_null() {
        return Err(io::Error::other("Unable to connect to private display"));
    }
    struct Context(*mut c_void, unsafe extern "C" fn(*mut c_void));
    impl Drop for Context {
        fn drop(&mut self) {
            unsafe { (self.1)(self.0) }
        }
    }
    let _ctx = Context(ctx, close);
    // All game saves and settings remain local to the optional worker.
    let mut command = if kind == GameKind::Civ {
        let mut c = Command::new(assets.join("bin/freeciv-gtk3.22"));
        let mut path = vec![assets.join("bin")];
        if let Some(p) = std::env::var_os("PATH") { path.extend(std::env::split_paths(&p)); }
        c.env("PATH", std::env::join_paths(path).map_err(io::Error::other)?)
            .env("FREECIV_DATA_PATH", assets.join("share/freeciv"))
            .env("GDK_BACKEND", "x11")
            .args(["-t", "amplio2", "-s", "localhost", "-A", "none", "-P", "none", "--", "-r", "1024x768"])
            .env("LD_LIBRARY_PATH", assets.join("lib"));
        c
    } else if kind == GameKind::Flare {
        let config = state.join("flare/settings.txt");
        fs::create_dir_all(config.parent().unwrap())?;
        prepare_flare_profile(&config)?;
        let mut c = Command::new(assets.join("flare"));
        c.arg(format!("--data-path={}",assets.display()))
            .args(["--mods=fantasycore,empyrean_campaign", "--renderer=sdl", "--no-audio"])
            .env("SDL_AUDIODRIVER", "dummy");
        // Development-only override; shipped packages use system dependency libraries.
        if let Some(dir) = std::env::var_os("AUDRUNE_FLARE_LIBDIR") {
            c.env("LD_LIBRARY_PATH",dir);
        }
        c
    } else {
        prepare_train_profile(&state)?;
        let mut c = Command::new(assets.join("openttd"));
        c
            .args([
                "-v",
                "sdl",
                "-s",
                "null",
                "-m",
                "null",
                "-b",
                "32bpp-optimized",
                "-r",
                "640x480",
                "-I",
                "OpenGFX",
                "-S",
                "NoSound",
                "-M",
                "NoMusic",
                "-X",
                "-c",
            ])
            .arg(state.join("openttd.cfg"));
        c
    };
    let mut game = spawn(command
            .current_dir(&state)
            .env("DISPLAY", &display)
            .env("XAUTHORITY", &auth)
            .env("SDL_VIDEODRIVER", "x11")
            .env_remove("WAYLAND_DISPLAY")
            .env("HOME", &state)
            .env("XDG_DATA_HOME", &state)
            .env("XDG_CONFIG_HOME", &state),
    )?;
    // The capture connection reads the fixed root framebuffer; a separate
    // private X11 connection pins SDL game windows to that rectangle.
    let window_title: Option<&[u8]> = match kind {
        GameKind::Train => Some(b"OpenTTD"),
        GameKind::Flare => Some(b"Flare"),
        _ => None,
    };
    let fitted_window = match window_title {
        Some(title) => Some((game_window::WindowFitter::open(&display_c)?, title)),
        None => None,
    };
    let mut next_fit = Instant::now();
    let (tx, rx) = mpsc::sync_channel(128);
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        let mut p = [0; 8];
        while input.read_exact(&mut p).is_ok() {
            if tx.send(p).is_err() {
                break;
            }
        }
    });
    let mut last = RgbImage::new(width, height);
    let mut next = RgbImage::new(width, height);
    let mut first = true;
    let mut deadline = Instant::now();
    let mut out = io::stdout().lock();
    // A terminal without release events gets timed pulses instead of stuck movement.
    let mut pulses = std::collections::HashMap::<(u32,u32),(Instant,u32)>::new();
    loop {
        match rx.recv_timeout(Duration::from_millis(16)) {
            Ok(p) => {
                let mut op = p[0] as u32;
                let x = u16::from_le_bytes([p[2],p[3]]) as u32;
                let y = u16::from_le_bytes([p[4],p[5]]) as u32;
                let mods = p[6] as u32;
                if kind == GameKind::Flare {
                    if op == 0 { pulses.clear(); }
                    if op == 5 {
                        op = 6;
                        pulses.insert((x,y),(Instant::now()+Duration::from_millis(150),mods));
                    }
                }
                unsafe { event(ctx,op,p[1] as u32,x,y,mods); }
            },
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if kind == GameKind::Flare {
            let now = Instant::now();
            pulses.retain(|&(x,y), &mut (until,mods)| {
                if now >= until { unsafe { event(ctx,7,0,x,y,mods); } false } else { true }
            });
        }
        if game.0.try_wait()?.is_some() {
            break;
        }
        if server.0.try_wait()?.is_some() {
            break;
        }
        if let Some((fitter, title)) = &fitted_window {
            if Instant::now() >= next_fit {
                next_fit = Instant::now() + Duration::from_millis(250);
                fitter.fit(title, width, height);
            }
        }
        if Instant::now() >= deadline {
            deadline = Instant::now() + Duration::from_millis(if kind == GameKind::Flare { 40 } else { 90 });
            if unsafe { capture(ctx, next.as_mut_ptr(), width as i32, height as i32) } == 0 {
                break;
            }
            if first || next != last {
                crate::freedoom::write_frame(&mut out, &next)?;
                first = false;
                std::mem::swap(&mut last, &mut next);
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn train_profile_preserves_preferences_and_supports_legacy_survey() {
        let old = "[misc]\ngui_scale = 100\nfullscreen = true\n\n[network]\nserver_name = Mine\n";
        let text = ini_option(old, "network", "participate_survey", "no", false);
        let text = ini_option(&text, "misc", "fullscreen", "false", true);
        assert!(text.contains("gui_scale = 100"));
        assert!(text.contains("fullscreen = false"));
        assert!(!text.contains("fullscreen = true"));
        assert!(text.contains("server_name = Mine\nparticipate_survey = no"));
        let opt_in = "[network]\nparticipate_survey = yes\n";
        assert_eq!(ini_option(opt_in, "network", "participate_survey", "no", false), opt_in);
    }
    #[test]
    fn flare_held_keys_and_fallback_pulses() {
        let mut press = KeyEvent::new(KeyCode::Char('w'), KeyModifiers::NONE);
        assert_eq!(flare_key(press,true).unwrap()[0],6);
        assert_eq!(flare_key(press,false).unwrap()[0],5);
        press.kind=KeyEventKind::Release;
        assert_eq!(flare_key(press,true).unwrap()[0],7);
        assert!(flare_key(press,false).is_none());
        assert!(key(press).is_none());
    }
    #[test]
    fn pixel_mouse_uses_actual_letterboxed_viewport() {
        let v = Viewport {
            rect: Rect::new(10, 5, 64, 24),
            cell_width: 10,
            cell_height: 20,
            width: WIDTH,
            height: HEIGHT,
        };
        assert_eq!(v.coords(100, 100, true, false), Some((0, 0)));
        assert_eq!(v.coords(420, 340, true, false), Some((320, 240)));
        assert_eq!(v.coords(740, 100, true, false), None);
        assert_eq!(v.coords(740, 600, true, true), Some((639, 479)));
        assert_eq!(v.coords(10, 5, false, false), Some((5, 10)));
    }
}

// Windows capture is a separate milestone: do not run the Linux X11 engine
// or silently launch a game in an external window.
#[cfg(windows)]
pub fn xvfb() -> io::Result<PathBuf> {
    Err(io::Error::other("This game's embedded Windows capture backend is not implemented in this development build."))
}
#[cfg(windows)]
pub fn paths(_: GameKind) -> io::Result<(PathBuf, PathBuf)> {
    xvfb()?;
    unreachable!()
}
#[cfg(windows)]
pub fn worker(_: GameKind) -> io::Result<()> {
    xvfb()?;
    unreachable!()
}
