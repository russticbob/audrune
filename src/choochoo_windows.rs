//! Win32 GDI capture on a private, never-activated desktop. Only the game
//! window owned by our child is captured or sent input; no global input hooks.
use super::{GameKind, HEIGHT, WIDTH, prepare_train_profile};
use image::RgbImage;
use std::{
    ffi::{OsStr, c_void},
    fs,
    io::{self, Read},
    mem::size_of,
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WAIT_OBJECT_0},
    Graphics::Gdi::*,
    System::{JobObjects::*, StationsAndDesktops::*, Threading::*},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

pub fn paths(kind: GameKind) -> io::Result<(PathBuf, PathBuf)> {
    if kind != GameKind::Train {
        return Err(io::Error::other("This game does not yet have an embedded Windows payload."));
    }
    let state = crate::platform::data_base()
        .ok_or_else(|| io::Error::other("No data directory"))?
        .join("audrune/choochoo");
    let exe = std::env::current_exe()?;
    let bin = exe.parent().ok_or_else(|| io::Error::other("No executable directory"))?;
    let mut candidates = vec![bin.join("assets/choochoo")];
    if let Some(prefix) = bin.parent() {
        candidates.push(prefix.join("share/audrune/choochoo"));
        if prefix.file_name().is_some_and(|n| n == "target") {
            if let Some(project) = prefix.parent() { candidates.push(project.join("assets/choochoo")); }
        }
    }
    let assets = candidates.into_iter().find(|p|
        p.join("openttd.exe").is_file() && p.join("baseset/opengfx-7.1/opengfx.obg").is_file()
    ).ok_or_else(|| io::Error::other("OpenTTD payload missing. Reinstall the complete Audrune package."))?;
    fs::create_dir_all(&state)?;
    // The child uses ordinary native paths. No CWD-based executable search.
    Ok((assets, state))
}

struct Desktop {
    handle: HDESK,
    previous: HDESK,
    name: Vec<u16>,
}
impl Desktop {
    fn create() -> io::Result<Self> {
        let name = wide(format!("AudruneGame-{}", std::process::id()));
        unsafe {
            let previous = GetThreadDesktop(GetCurrentThreadId());
            // Read/write objects, create windows, enumerate, and access menus.
            // Never activate/switch to this isolated desktop.
            let handle = CreateDesktopW(name.as_ptr(), null(), null(), 0, 0x01ff, null());
            if handle.is_null() { return Err(io::Error::last_os_error()); }
            if SetThreadDesktop(handle) == 0 {
                let error = io::Error::last_os_error();
                CloseDesktop(handle);
                return Err(error);
            }
            Ok(Self { handle, previous, name })
        }
    }
}
impl Drop for Desktop {
    fn drop(&mut self) {
        unsafe { SetThreadDesktop(self.previous); CloseDesktop(self.handle); }
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) { if !self.0.is_null() { unsafe { CloseHandle(self.0); } } }
}
struct GameProcess { process: Handle, job: Handle, pid: u32 }
impl GameProcess {
    fn start(assets: &Path, state: &Path, desktop: &Desktop) -> io::Result<Self> {
        let exe = assets.join("openttd.exe");
        let config = state.join("openttd.cfg");
        let app = wide(&exe);
        let cwd = wide(state);
        // Windows paths cannot contain a double quote. Arguments with spaces
        // are individually quoted; no shell receives or interprets them.
        let mut command = wide(format!(
            "\"{}\" -v win32 -s null -m null -b 32bpp-optimized -r {WIDTH}x{HEIGHT} -I OpenGFX -S NoSound -M NoMusic -X -c \"{}\"",
            exe.display(), config.display()
        ));
        let mut desktop_name = desktop.name.clone();
        unsafe {
            let job = Handle(CreateJobObjectW(null(), null()));
            if job.0.is_null() { return Err(io::Error::last_os_error()); }
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(job.0, JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(), size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut si = STARTUPINFOW::default();
            si.cb = size_of::<STARTUPINFOW>() as u32;
            si.lpDesktop = desktop_name.as_mut_ptr();
            let mut pi = PROCESS_INFORMATION::default();
            if CreateProcessW(app.as_ptr(), command.as_mut_ptr(), null(), null(), 0,
                CREATE_SUSPENDED, null(), cwd.as_ptr(), &si, &mut pi) == 0 {
                return Err(io::Error::last_os_error());
            }
            let process = Handle(pi.hProcess);
            let primary_thread = Handle(pi.hThread);
            // Assign before the game can create children. If the worker dies
            // or its pipe closes, the private desktop cannot leak a game.
            if AssignProcessToJobObject(job.0, process.0) == 0 || ResumeThread(primary_thread.0) == u32::MAX {
                let error = io::Error::last_os_error();
                TerminateProcess(process.0, 1);
                return Err(error);
            }
            Ok(Self { process, job, pid: pi.dwProcessId })
        }
    }
    fn ended(&self) -> bool { unsafe { WaitForSingleObject(self.process.0, 0) == WAIT_OBJECT_0 } }
}
impl Drop for GameProcess {
    fn drop(&mut self) {
        unsafe {
            // End only this game's job, then release the desktop.
            TerminateJobObject(self.job.0, 0);
            WaitForSingleObject(self.process.0, 250);
        }
    }
}

struct FindWindow { pid: u32, hwnd: HWND }
unsafe extern "system" fn find_game_window(hwnd: HWND, param: LPARAM) -> i32 {
    let ctx = unsafe { &mut *(param as *mut FindWindow) };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid); }
    if pid != ctx.pid { return 1; }
    let mut name = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) };
    if len == 4 && name[..4] == [b'O' as u16,b'T' as u16,b'T' as u16,b'D' as u16] {
        ctx.hwnd = hwnd;
        return 0;
    }
    1
}
fn locate(desktop: &Desktop, game: &GameProcess) -> HWND {
    let mut ctx = FindWindow { pid: game.pid, hwnd: null_mut() };
    unsafe { EnumDesktopWindows(desktop.handle, Some(find_game_window), (&mut ctx as *mut FindWindow) as LPARAM); }
    ctx.hwnd
}
fn fit(hwnd: HWND) -> bool {
    unsafe {
        let mut client = RECT::default();
        let mut window = RECT::default();
        if GetClientRect(hwnd, &mut client) == 0 || GetWindowRect(hwnd, &mut window) == 0 { return false; }
        let w = client.right-client.left;
        let h = client.bottom-client.top;
        if w != WIDTH as i32 || h != HEIGHT as i32 {
            SetWindowPos(hwnd, null_mut(), 0, 0, WIDTH as i32 + window.right-window.left-w,
                HEIGHT as i32 + window.bottom-window.top-h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            return false;
        }
        true
    }
}

struct Capture {
    dc: HDC, bitmap: HBITMAP, old: HGDIOBJ, bits: *mut c_void,
}
impl Capture {
    fn new() -> io::Result<Self> {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() { return Err(io::Error::last_os_error()); }
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = WIDTH as i32;
            bmi.bmiHeader.biHeight = -(HEIGHT as i32);
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                let error = io::Error::last_os_error();
                DeleteDC(dc);
                return Err(error);
            }
            let old = SelectObject(dc, bitmap);
            if old.is_null() {
                let error = io::Error::last_os_error();
                DeleteObject(bitmap); DeleteDC(dc);
                return Err(error);
            }
            Ok(Self { dc, bitmap, old, bits })
        }
    }
    fn frame(&self, hwnd: HWND, rgb: &mut RgbImage) -> io::Result<()> {
        unsafe {
            let src = GetDC(hwnd);
            if src.is_null() { return Err(io::Error::last_os_error()); }
            let ok = BitBlt(self.dc, 0, 0, WIDTH as i32, HEIGHT as i32, src, 0, 0, SRCCOPY);
            ReleaseDC(hwnd, src);
            if ok == 0 { return Err(io::Error::last_os_error()); }
            // Synchronize the GDI writes before touching the DIB memory.
            GdiFlush();
            let pixels = std::slice::from_raw_parts(self.bits.cast::<u8>(), (WIDTH*HEIGHT*4) as usize);
            for (src, dst) in pixels.chunks_exact(4).zip(rgb.as_mut().chunks_exact_mut(3)) {
                dst.copy_from_slice(&[src[2], src[1], src[0]]);
            }
        }
        Ok(())
    }
}
impl Drop for Capture {
    fn drop(&mut self) { unsafe { SelectObject(self.dc, self.old); DeleteObject(self.bitmap); DeleteDC(self.dc); } }
}

#[derive(Default)]
struct Input { buttons: usize, x: u16, y: u16 }
impl Input {
    fn post(&mut self, hwnd: HWND, packet: [u8; 8]) {
        let x = u16::from_le_bytes([packet[2],packet[3]]);
        let y = u16::from_le_bytes([packet[4],packet[5]]);
        let modifiers = (if packet[6]&1!=0 {4} else {0}) | (if packet[6]&2!=0 {8} else {0});
        let post = |msg, w, l| { unsafe { PostMessageW(hwnd,msg,w,l); } };
        let coords = |x: u16,y: u16| ((u32::from(y)<<16)|u32::from(x)) as LPARAM;
        let mapping = [(1, WM_LBUTTONDOWN, WM_LBUTTONUP), (16, WM_MBUTTONDOWN, WM_MBUTTONUP), (2, WM_RBUTTONDOWN, WM_RBUTTONUP)];
        match packet[0] {
            0 => {
                for (bit, _, up) in mapping {
                    if self.buttons & bit != 0 {
                        self.buttons &= !bit;
                        post(up,self.buttons,coords(self.x,self.y));
                    }
                }
            }
            1..=4 => {
                self.x=x.min((WIDTH-1) as u16);
                self.y=y.min((HEIGHT-1) as u16);
                let point=coords(self.x,self.y);
                post(WM_MOUSEMOVE,self.buttons|modifiers,point);
                match packet[0] {
                    2|3 if (1..=3).contains(&packet[1]) => {
                        let (bit,down,up)=mapping[(packet[1]-1) as usize];
                        if packet[0]==2 {self.buttons |= bit;post(down,self.buttons|modifiers,point);}
                        else {self.buttons &= !bit;post(up,self.buttons|modifiers,point);}
                    }
                    4 if (4..=7).contains(&packet[1]) => {
                        let delta: i16 = if packet[1]==4 || packet[1]==7 {120} else {-120};
                        let msg=if packet[1]>=6 {WM_MOUSEHWHEEL} else {WM_MOUSEWHEEL};
                        post(msg, ((delta as u16 as usize)<<16)|self.buttons|modifiers, point);
                    }
                    _=>{}
                }
            }
            5 => {
                let symbol = u32::from(x) | (u32::from(y)<<16);
                let vk = match symbol {
                    0xff1b=>VK_ESCAPE, 0xff09=>VK_TAB, 0xff0d=>VK_RETURN, 0xff08=>VK_BACK,
                    0xff51=>VK_LEFT, 0xff52=>VK_UP, 0xff53=>VK_RIGHT, 0xff54=>VK_DOWN,
                    0xffff=>VK_DELETE, 0xff50=>VK_HOME, 0xff57=>VK_END, 0xff55=>VK_PRIOR, 0xff56=>VK_NEXT,
                    0xffbe..=0xffc7=>VK_F1+(symbol-0xffbe) as u16,
                    0x20..=0x7e => {
                        let code=unsafe { VkKeyScanW(symbol as u16) };
                        if code == -1 {return;}
                        (code as u16)&0xff
                    },
                    _=>return,
                };
                // The terminal owns sizing/Alt-Tab; don't let game hotkeys
                // change physical monitor fullscreen mode.
                if packet[6]&4!=0 {return;}
                let scan=unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) };
                let held=1|(scan<<16);
                post(WM_KEYDOWN,usize::from(vk),held as LPARAM);
                post(WM_KEYUP,usize::from(vk),(held|0xc0000000) as LPARAM);
            }
            _ => {}
        }
    }
}
pub fn worker(kind: GameKind) -> io::Result<()> {
    let (assets,state) = paths(kind)?;
    let _lock = fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0)
        .open(state.join("session.lock")).map_err(|_| io::Error::other("Another OpenTTD session is running."))?;
    prepare_train_profile(&state)?;
    let desktop=Desktop::create()?;
    let game=GameProcess::start(&assets,&state,&desktop)?;
    let deadline=Instant::now()+Duration::from_secs(20);
    let mut hwnd=loop {
        if game.ended() {return Err(io::Error::other("OpenTTD exited during startup."));}
        let hwnd=locate(&desktop,&game);
        if !hwnd.is_null() && fit(hwnd) {break hwnd;}
        if Instant::now()>=deadline {return Err(io::Error::other("Couldn't locate the private OpenTTD game window."));}
        thread::sleep(Duration::from_millis(100));
    };
    let capture=Capture::new()?;
    let (tx,rx)=mpsc::sync_channel(128);
    thread::spawn(move|| {
        let mut input=io::stdin().lock();let mut packet=[0u8;8];
        while input.read_exact(&mut packet).is_ok() {
            if tx.send(packet).is_err(){break;}
        }
    });
    let mut out=crate::platform::reserve_frame_stdout()?;
    let mut input=Input::default();
    let mut last=RgbImage::new(WIDTH,HEIGHT);
    let mut next=RgbImage::new(WIDTH,HEIGHT);
    let mut first=true;
    let mut frame_at=Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(12)) {
            Ok(p)=>input.post(hwnd,p),
            Err(mpsc::RecvTimeoutError::Disconnected)=>break,
            Err(mpsc::RecvTimeoutError::Timeout)=>{}
        }
        if game.ended(){break;}
        if Instant::now()<frame_at {continue;}
        frame_at=Instant::now()+Duration::from_millis(85);
        // Some in-game options recreate the window. Reacquire only our PID.
        if !fit(hwnd) {
            let replacement=locate(&desktop,&game);
            if !replacement.is_null(){hwnd=replacement;}
            continue;
        }
        capture.frame(hwnd,&mut next)?;
        if first || next!=last {
            crate::freedoom::write_frame(&mut out,&next)?;
            first=false;
            std::mem::swap(&mut last,&mut next);
        }
    }
    Ok(())
}
