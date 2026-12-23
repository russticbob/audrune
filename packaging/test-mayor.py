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

def pixel(f, x, y):
    i = (y * 320 + x) * 3
    return f[i:i+3]

def region(f, x, y, w, h=7):
    return b"".join(f[(row*320+x)*3:(row*320+x+w)*3] for row in range(y,y+h))

def until(proc, predicate):
    for _ in range(24):
        f = frame(proc)
        if predicate(f): return f
    raise AssertionError("Mayor menu did not respond")

GOLD = bytes([255,220,80])
MINT = bytes([104,242,190])

with tempfile.TemporaryDirectory(prefix="audrune-mayor-test-") as home:
    env = dict(os.environ, HOME=home, XDG_DATA_HOME=home)
    save = pathlib.Path(home)/"audrune/mayor/city.cty"
    expected_tax = expected_road = None
    for iteration in range(2):
        p = subprocess.Popen([exe,"--mayor-worker"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
        try:
            first = frame(p)
            assert len(set(first))>16
            p.stdin.write(b"m")
            hall = until(p, lambda f: pixel(f,5,24)==MINT and pixel(f,14,68)==GOLD)
            p.stdin.write(b" ")
            budget = until(p, lambda f: pixel(f,12,89)==GOLD)
            original_tax = region(budget,103,89,24)
            if iteration == 0:
                p.stdin.write(b"l")
                taxed = until(p, lambda f: pixel(f,12,89)==GOLD and region(f,103,89,24)!=original_tax)
                expected_tax = region(taxed,103,89,24)
                p.stdin.write(b"j")
                funded = until(p, lambda f: pixel(f,12,111)==GOLD)
                original_road = region(funded,103,111,24)
                p.stdin.write(b"h")
                edited = until(p, lambda f: pixel(f,12,111)==GOLD and region(f,103,111,24)!=original_road)
                expected_road = region(edited,103,111,24)
            else:
                assert region(budget,103,89,24)==expected_tax, "Tax rate did not persist"
                p.stdin.write(b"j")
                funded = until(p, lambda f: pixel(f,12,111)==GOLD)
                assert region(funded,103,111,24)==expected_road, "Road funding did not persist"
            p.stdin.write(b"\x1bj ")
            report = until(p, lambda f: pixel(f,5,24)==MINT and region(f,12,32,138)!=region(hall,12,32,138) and pixel(f,12,111)!=GOLD)
            p.stdin.write(b"m")
            until(p, lambda f: pixel(f,5,24)!=MINT)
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
