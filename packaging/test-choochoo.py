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
    # OpenGFX's orange button fill is stable across SDL backends. Find the first
    # wide button on the centered main menu rather than baking in a DPI-dependent y.
    orange = bytes((252, 176, 48))
    rows = []
    for y in range(95, 210):
        stripe = img[(y*640+230)*3:(y*640+410)*3]
        count = sum(stripe[i:i+3] == orange for i in range(0, len(stripe), 3))
        if count >= 45:
            rows.append(y)
    if not rows:
        return None
    top = rows[0]
    bottom = top
    for y in rows[1:]:
        if y - bottom > 3:
            break
        bottom = y
    return 320, (top+bottom)//2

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
            log.seek(0)
            print(log.read().decode(errors="replace"), file=sys.stderr)
            raise
        finally:
            if p.poll() is None:
                p.kill()
                p.wait()
print("OpenTTD frame and mouse-click smoke passed")
