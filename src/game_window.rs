//! Keep embedded SDL games inside their private capture rectangle even when SDL reports incorrect display bounds.
use std::{
    ffi::{CStr, c_char, c_int, c_uint, c_ulong, c_void},
    io, ptr,
};

type Display = *mut c_void;
type Window = c_ulong;
type QueryTree = unsafe extern "C" fn(
    Display,
    Window,
    *mut Window,
    *mut Window,
    *mut *mut Window,
    *mut c_uint,
) -> c_int;
type Geometry = unsafe extern "C" fn(
    Display,
    Window,
    *mut Window,
    *mut c_int,
    *mut c_int,
    *mut c_uint,
    *mut c_uint,
    *mut c_uint,
    *mut c_uint,
) -> c_int;
type FetchName = unsafe extern "C" fn(Display, Window, *mut *mut c_char) -> c_int;
type MoveResize = unsafe extern "C" fn(Display, Window, c_int, c_int, c_uint, c_uint) -> c_int;
type DisplayFn = unsafe extern "C" fn(Display) -> c_int;
type Free = unsafe extern "C" fn(*mut c_void) -> c_int;

pub struct WindowFitter {
    display: Display,
    root: Window,
    query: QueryTree,
    geometry: Geometry,
    name: FetchName,
    move_resize: MoveResize,
    grab: DisplayFn,
    ungrab: DisplayFn,
    flush: DisplayFn,
    free: Free,
    close: DisplayFn,
    // Keep Xlib loaded until after XCloseDisplay.
    _lib: libloading::Library,
}
impl WindowFitter {
    pub fn open(name: &CStr) -> io::Result<Self> {
        // Only optional game workers load Xlib. The music player remains usable
        // without connecting to a desktop display.
        let lib = unsafe { libloading::Library::new("libX11.so.6") }.map_err(io::Error::other)?;
        macro_rules! symbol {
            ($name:literal, $ty:ty) => {
                unsafe {
                    *lib.get::<$ty>(concat!($name, "\0").as_bytes())
                        .map_err(io::Error::other)?
                }
            };
        }
        let open = symbol!(
            "XOpenDisplay",
            unsafe extern "C" fn(*const c_char) -> Display
        );
        let root = symbol!(
            "XDefaultRootWindow",
            unsafe extern "C" fn(Display) -> Window
        );
        let query = symbol!("XQueryTree", QueryTree);
        let geometry = symbol!("XGetGeometry", Geometry);
        let name_fn = symbol!("XFetchName", FetchName);
        let move_resize = symbol!("XMoveResizeWindow", MoveResize);
        let grab = symbol!("XGrabServer", DisplayFn);
        let ungrab = symbol!("XUngrabServer", DisplayFn);
        let flush = symbol!("XFlush", DisplayFn);
        let free = symbol!("XFree", Free);
        let close = symbol!("XCloseDisplay", DisplayFn);
        let display = unsafe { open(name.as_ptr()) };
        if display.is_null() {
            return Err(io::Error::other("Unable to connect to private game window"));
        }
        Ok(Self {
            display,
            root: unsafe { root(display) },
            query,
            geometry,
            name: name_fn,
            move_resize,
            grab,
            ungrab,
            flush,
            free,
            close,
            _lib: lib,
        })
    }
    pub fn fit(&self, title: &[u8], width: u32, height: u32) {
        unsafe {
            // This server is exclusive to the worker. Briefly grab it so a window
            // cannot disappear between tree/geometry queries and the resize request.
            (self.grab)(self.display);
            let mut root = 0;
            let mut parent = 0;
            let mut children = ptr::null_mut();
            let mut count = 0;
            if (self.query)(
                self.display,
                self.root,
                &mut root,
                &mut parent,
                &mut children,
                &mut count,
            ) != 0
                && !children.is_null()
            {
                for &window in std::slice::from_raw_parts(children, count as usize)
                    .iter()
                    .rev()
                {
                    let mut name: *mut c_char = ptr::null_mut();
                    let got_name =
                        (self.name)(self.display, window, &mut name) != 0 && !name.is_null();
                    let matches = got_name
                        && CStr::from_ptr(name)
                            .to_bytes()
                            .windows(title.len())
                            .any(|s| s == title);
                    if !name.is_null() {
                        (self.free)(name.cast());
                    }
                    if !matches {
                        continue;
                    }
                    let (mut x, mut y, mut w, mut h, mut border, mut depth) = (0, 0, 0, 0, 0, 0);
                    if (self.geometry)(
                        self.display,
                        window,
                        &mut root,
                        &mut x,
                        &mut y,
                        &mut w,
                        &mut h,
                        &mut border,
                        &mut depth,
                    ) != 0
                        && (x != 0 || y != 0 || w != width || h != height)
                    {
                        eprintln!(
                            "{} private window: {w}x{h} at {x},{y}; fitting {width}x{height} at 0,0",
                            String::from_utf8_lossy(title)
                        );
                        (self.move_resize)(self.display, window, 0, 0, width, height);
                    }
                    break;
                }
                (self.free)(children.cast());
            }
            (self.ungrab)(self.display);
            (self.flush)(self.display);
        }
    }
}
impl Drop for WindowFitter {
    fn drop(&mut self) {
        unsafe {
            (self.close)(self.display);
        }
    }
}
