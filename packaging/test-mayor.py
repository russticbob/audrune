#!/usr/bin/env python3
"""Clean-home city worker smoke test: frame, input, save and reload."""
import os, pathlib, select, struct, subprocess, sys, tempfile, time

exe = str(pathlib.Path(sys.argv[1]).resolve())
def exact(pipe, n):
    result = bytearray()
    deadline = time.monotonic() + 12
    while len(result) < n:
        if not select.select([pipe], [], [], max(0, deadline-time.monotonic()))[0]:
            raise AssertionError("Mayor frame timeout")
        data = os.read(pipe.fileno(), n-len(result))
        if not data:
            raise AssertionError("Mayor worker closed its frame stream")
        result += data
    return bytes(result)

def frame(proc):
    w,h = struct.unpack("<II", exact(proc.stdout,8))
    assert (w,h)==(320,284), (w,h)
    return exact(proc.stdout,w*h*3)

with tempfile.TemporaryDirectory(prefix="audrune-mayor-test-") as home:
    env = dict(os.environ, HOME=home, XDG_DATA_HOME=home)
    save = pathlib.Path(home)/"audrune/mayor/city.cty"
    for iteration in range(2):
        p = subprocess.Popen([exe,"--mayor-worker"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
        try:
            first = frame(p)
            assert len(set(first))>16
            p.stdin.write(b"lvvvs")
            changed = False
            for _ in range(5):
                candidate = frame(p)
                changed |= candidate!=first
                if save.is_file(): break
            assert changed, "Game input did not change frame"
            p.stdin.close()
            # Drain possible final frame before waiting: the pipe is bounded.
            p.stdout.read()
            assert p.wait(timeout=10)==0, p.stderr.read().decode(errors="replace")
            assert save.stat().st_size>20000
        finally:
            if p.poll() is None:
                p.kill(); p.wait()
    print("Mayor clean-home frame/input/save/reload smoke passed")
