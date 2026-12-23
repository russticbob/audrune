#!/usr/bin/env python3
"""Private display, visible menu, and click-through smoke test."""
import os, pathlib, select, struct, subprocess, sys, tempfile, time

exe = str(pathlib.Path(sys.argv[1]).resolve())
def exact(pipe, n):
    data = bytearray()
    deadline = time.monotonic() + 20
    while len(data) < n:
        if not select.select([pipe], [], [], max(0, deadline - time.monotonic()))[0]:
            raise AssertionError("OpenTTD frame timeout")
        chunk = os.read(pipe.fileno(), n - len(data))
        if not chunk:
            raise AssertionError("OpenTTD worker closed its frame stream")
        data.extend(chunk)
    return bytes(data)

def frame(p):
    w, h = struct.unpack("<II", exact(p.stdout, 8))
    assert (w, h) == (640, 480), (w, h)
    return exact(p.stdout, w*h*3)

def frames_for(p, seconds, latest=None):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if select.select([p.stdout], [], [], min(.2, max(0, deadline-time.monotonic())))[0]:
            latest = frame(p)
    return latest

def pointer(p, op, x, y):
    p.stdin.write(struct.pack("<BBHHBB", op, 1 if op != 1 else 0, x, y, 0, 0))

def new_game_button(img):
    # Find the New Game button using the actual menu layout rather than a
    # fixed y coordinate. Match the OpenGFX orange palette with tolerance
    # for different SDL surface formats, and require a stack of wide rows.
    rows = []
    for y in range(35, 285):
        stripe = img[(y*640+230)*3:(y*640+410)*3]
        count = sum(1 for r,g,b in zip(stripe[::3], stripe[1::3], stripe[2::3])
                    if 235 <= r <= 255 and 157 <= g <= 195 and 30 <= b <= 70)
        if count >= 45:
            rows.append(y)
    runs = []
    for y in rows:
        if not runs or y - runs[-1][-1] > 3:
            runs.append([y])
        else:
            runs[-1].append(y)
    buttons = [r for r in runs if len(r) >= 6]
    for first, second in zip(buttons, buttons[1:]):
        if len(first) >= 10 and 12 <= second[0]-first[0] <= 55:
            return 320, (first[0]+first[-1])//2
    return None


def verify_window_fitter(p, latest):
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
    assert args, "No private display for OpenTTD"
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
                    match = b"OpenTTD" in title.value
                    free(c.cast(title, D))
                    if match:
                        window = child
                        break
        finally:
            if children: free(c.cast(children,D))
        assert window, "OpenTTD top-level window missing"
        def rect():
            pos_x,pos_y,w,h,border,depth=I(),I(),U(),U(),U(),U()
            assert geometry(display,window,c.byref(root),c.byref(pos_x),c.byref(pos_y),c.byref(w),c.byref(h),c.byref(border),c.byref(depth))
            return pos_x.value,pos_y.value,w.value,h.value
        expected = (0,0,640,480)
        assert rect() == expected, f"Private window initially outside capture: {rect()}"
        move(display,window,160,100,800,600); sync(display,0)
        # Continue consuming frames so the worker can process the X resize.
        latest = frames_for(p,1.8,latest)
        assert rect() == expected, f"Worker did not restore displaced window: {rect()}"
        return latest
    finally:
        close(display)

with tempfile.TemporaryDirectory(prefix="audrune-choochoo-test-") as home:
    # Pin the visual scale and language of the disposable test profile only.
    state = pathlib.Path(home)/"audrune/choochoo"
    state.mkdir(parents=True)
    (state/"openttd.cfg").write_text("[misc]\ngui_scale = 100\nlanguage = english.lng\n")
    env = dict(os.environ, HOME=home, XDG_DATA_HOME=home, XDG_CONFIG_HOME=home, LANG="C.UTF-8")
    with tempfile.TemporaryFile() as log:
        p = subprocess.Popen([exe, "--choochoo-worker"], env=env, stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE, stderr=log, bufsize=0)
        try:
            # The worker can emit the blank Xvfb root before SDL has mapped its
            # title window. Wait for the real title/menu, not an arbitrary delay.
            before = frame(p)
            deadline = time.monotonic() + 30
            button = None
            while time.monotonic() < deadline:
                if len(set(before)) > 100:
                    button = new_game_button(before)
                    if button is not None:
                        break
                if p.poll() is not None:
                    raise AssertionError(f"OpenTTD worker exited during startup ({p.returncode})")
                before = frames_for(p, .5, before)
            assert button is not None, f"No rendered OpenTTD menu after 30s ({len(set(before))} distinct channel values)"
            assert "participate_survey = no" in (state/"private.cfg").read_text()
            config = (state/"openttd.cfg").read_text()
            assert "participate_survey = no" in config, "Legacy config ignores private survey setting"
            assert "fullscreen = false" in config, "Worker must control the private window geometry"
            before = verify_window_fitter(p, before)
            button = new_game_button(before)
            assert button is not None, "Menu did not recover after private window resize"
            x, y = button
            pointer(p, 1, x, y)
            before = frames_for(p, .35, before)
            pointer(p, 2, x, y)
            before_release = frames_for(p, .15, before)
            pointer(p, 3, x, y)
            after = frames_for(p, 3, before_release)
            start, end = 130*640*3, 370*640*3
            delta = sum(a != b for a, b in zip(before[start:end], after[start:end]))
            assert delta > 30000, f"Click did not open world-generation UI ({delta} changed bytes at {x},{y})"
            p.stdin.close()
            p.stdout.read()
            assert p.wait(timeout=10) == 0
        except Exception:
            # Preserve the real failed frame for CI diagnosis; no fake frames or
            # skipped checks. A screenshot is invaluable for backend/layout bugs.
            diagnostics = os.environ.get("AUDRUNE_SMOKE_DIAGNOSTICS")
            if diagnostics:
                from PIL import Image
                dest = pathlib.Path(diagnostics)
                for name in ("before", "after"):
                    img = locals().get(name)
                    if img is not None:
                        Image.frombytes("RGB", (640,480), img).save(dest/f"openttd-{name}-{p.pid}.png")
                for game_log in pathlib.Path(home).rglob("openttd.log"):
                    print(game_log.read_text(errors="replace")[-8000:], file=sys.stderr)
            log.seek(0)
            print(log.read().decode(errors="replace"), file=sys.stderr)
            raise
        finally:
            if p.poll() is None:
                if not p.stdin.closed:
                    p.stdin.close()
                try:
                    p.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    p.kill()
                    p.wait()
print("OpenTTD frame and mouse-click smoke passed")
