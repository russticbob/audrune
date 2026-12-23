"""Shared regression check for private X11 game window management."""
import os, pathlib

def verify_window_fitter(p, latest, window_title, expected, frames_for):
    """Displace the real SDL window on its authenticated private X server."""
    import ctypes as c
    candidates = pathlib.Path(f"/proc/{p.pid}/task/{p.pid}/children").read_text().split()
    args = None
    for pid in candidates:
        try:
            cmd = pathlib.Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")
        except FileNotFoundError:
            continue
        if pathlib.Path(os.fsdecode(cmd[0])).name == "Xvfb":
            args = cmd
            break
    assert args, "No private display for game"
    x = c.CDLL("libX11.so.6")
    D, W, I, U = c.c_void_p, c.c_ulong, c.c_int, c.c_uint
    def function(name, result, *params):
        f = getattr(x, name); f.restype = result; f.argtypes = list(params); return f
    open_display = function("XOpenDisplay", D, c.c_char_p)
    default_root = function("XDefaultRootWindow", W, D)
    query = function("XQueryTree", I, D, W, c.POINTER(W), c.POINTER(W), c.POINTER(c.POINTER(W)), c.POINTER(U))
    name = function("XFetchName", I, D, W, c.POINTER(c.c_char_p))
    geometry = function("XGetGeometry", I, D, W, c.POINTER(W), c.POINTER(I), c.POINTER(I), c.POINTER(U), c.POINTER(U), c.POINTER(U), c.POINTER(U))
    move = function("XMoveResizeWindow", I, D, W, I, I, U, U)
    sync = function("XSync", I, D, I)
    free = function("XFree", I, D)
    close = function("XCloseDisplay", I, D)
    previous = os.environ.get("XAUTHORITY")
    os.environ["XAUTHORITY"] = os.fsdecode(args[args.index(b"-auth")+1])
    try:
        display = open_display(args[1])
    finally:
        if previous is None: os.environ.pop("XAUTHORITY", None)
        else: os.environ["XAUTHORITY"] = previous
    assert display, "Could not authenticate to test's private display"
    try:
        root, parent, children, count = W(), W(), c.POINTER(W)(), U()
        assert query(display, default_root(display), c.byref(root), c.byref(parent), c.byref(children), c.byref(count))
        window = None
        try:
            for child in children[:count.value]:
                title = c.c_char_p()
                if name(display, child, c.byref(title)) and title.value:
                    match = window_title in title.value
                    free(c.cast(title, D))
                    if match:
                        window = child
                        break
        finally:
            if children: free(c.cast(children,D))
        assert window, f"{window_title!r} top-level window missing"
        def rect():
            pos_x,pos_y,w,h,border,depth=I(),I(),U(),U(),U(),U()
            assert geometry(display,window,c.byref(root),c.byref(pos_x),c.byref(pos_y),c.byref(w),c.byref(h),c.byref(border),c.byref(depth))
            return pos_x.value,pos_y.value,w.value,h.value
        assert rect() == expected, f"Private window initially outside capture: {rect()}"
        move(display,window,160,100,expected[2]+160,expected[3]+120); sync(display,0)
        # Continue consuming frames so the worker can process the X resize.
        latest = frames_for(p,1.8,latest)
        assert rect() == expected, f"Worker did not restore displaced window: {rect()}"
        return latest
    finally:
        close(display)

