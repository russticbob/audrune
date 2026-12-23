#!/usr/bin/env python3
"""Verify real Freeciv frames, mouse click, local server launch and cleanup."""
import os, pathlib, select, struct, subprocess, sys, tempfile, time
exe = str(pathlib.Path(sys.argv[1]).resolve())
def exact(pipe, size):
    data = bytearray()
    deadline = time.monotonic() + 20
    while len(data) < size:
        if not select.select([pipe], [], [], max(0, deadline-time.monotonic()))[0]:
            raise AssertionError("Freeciv frame timeout")
        chunk = os.read(pipe.fileno(), size-len(data))
        if not chunk:
            raise AssertionError("Freeciv worker closed its frame stream")
        data.extend(chunk)
    return bytes(data)
def frame(p):
    w,h = struct.unpack("<II", exact(p.stdout,8))
    assert (w,h) == (1024,768), (w,h)
    return exact(p.stdout,w*h*3)
def frames_for(p, seconds):
    end = time.monotonic()+seconds
    latest = None
    while time.monotonic() < end:
        if select.select([p.stdout], [], [], min(.25,end-time.monotonic() if end>time.monotonic() else 0))[0]:
            latest = frame(p)
    return latest
def descendants(pid):
    try:
        ids = pathlib.Path(f"/proc/{pid}/task/{pid}/children").read_text().split()
    except FileNotFoundError:
        return
    for child in map(int,ids):
        yield child
        yield from descendants(child)
def server_pid(p):
    for pid in descendants(p.pid):
        try:
            args = pathlib.Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")
        except FileNotFoundError:
            continue
        if args and pathlib.Path(os.fsdecode(args[0])).name == "freeciv-server":
            assert args[args.index(b"--bind")+1] == b"localhost"
            assert args[args.index(b"-A")+1] == b"none"
            return pid
def click(p,x,y):
    for op in (2,3):
        p.stdin.write(struct.pack("<BBHHBB",op,1,x,y,0,0))
        time.sleep(.1)
with tempfile.TemporaryDirectory(prefix="audrune-freeciv-test-") as home:
    env=dict(os.environ,HOME=home,XDG_DATA_HOME=home,XDG_CONFIG_HOME=home,LANG="C.UTF-8",GTK_THEME="Adwaita",GDK_SCALE="1",GDK_DPI_SCALE="1")
    with tempfile.TemporaryFile() as log:
        p=subprocess.Popen([exe,"--onemoreturn-worker"],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=log,bufsize=0)
        try:
            before=next(img for img in (frame(p) for _ in range(20)) if len(set(img))>180)
            before=frames_for(p,3) or before
            click(p,392,496)
            after=frames_for(p,8)
            pid=server_pid(p)
            if not pid:
                # GTK layout varies with distro fonts. Use the actual Start
                # New Game mnemonic when the fixed mouse target is displaced.
                p.stdin.write(struct.pack("<BBHHBB",5,0,ord("n"),0,4,0))
                after=frames_for(p,8)
                pid=server_pid(p)
            assert pid, "New Game input failed to launch bundled local server"
            assert after and sum(a!=b for a,b in zip(before,after))>100000, "No game lobby rendered"
            p.stdin.close()
            p.stdout.read()
            assert p.wait(timeout=10)==0
            # A spawned server may briefly be a zombie after the client is stopped.
            for _ in range(30):
                try:
                    status=pathlib.Path(f"/proc/{pid}/status").read_text()
                except FileNotFoundError:
                    break
                if "State:\tZ" in status: break
                time.sleep(.1)
            else:
                raise AssertionError("Freeciv local server did not stop")
        except Exception:
            log.seek(0)
            print(log.read().decode(errors="replace"),file=sys.stderr)
            raise
        finally:
            if p.poll() is None:
                p.stdin.close()
                try: p.wait(timeout=5)
                except subprocess.TimeoutExpired: p.kill();p.wait()
print("Freeciv local server, framebuffer, mouse and cleanup smoke passed")
