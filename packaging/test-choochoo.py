#!/usr/bin/env python3
"""Private display, visible menu, and click-through smoke test."""
import os, pathlib, select, struct, subprocess, sys, tempfile, time
exe=str(pathlib.Path(sys.argv[1]).resolve())
def exact(pipe,n):
    data=bytearray()
    deadline=time.monotonic()+15
    while len(data)<n:
        if not select.select([pipe],[],[],max(0,deadline-time.monotonic()))[0]:
            raise AssertionError("OpenTTD frame timeout")
        b=os.read(pipe.fileno(),n-len(data))
        if not b: raise AssertionError("OpenTTD worker closed its frame stream")
        data+=b
    return bytes(data)
def frame(p):
    w,h=struct.unpack("<II",exact(p.stdout,8))
    assert (w,h)==(640,480), (w,h)
    return exact(p.stdout,w*h*3)
def click(p,x,y):
    for op in (2,3):
        p.stdin.write(struct.pack("<BBHHBB",op,1,x,y,0,0))
        time.sleep(.10)
with tempfile.TemporaryDirectory(prefix="audrune-choochoo-test-") as home:
    env=dict(os.environ,HOME=home,XDG_DATA_HOME=home)
    p=subprocess.Popen([exe,"--choochoo-worker"],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,bufsize=0)
    try:
        before=next(img for img in (frame(p) for _ in range(20)) if len(set(img))>100)
        # Let the start menu settle, then forward a genuine New Game click.
        for _ in range(3): before=frame(p)
        click(p,320,118)
        after=frame(p)
        for _ in range(6): after=frame(p)
        # The central world-generation dialog changes far more than the background's moving vehicles.
        start,end=130*640*3,370*640*3
        delta=sum(a!=b for a,b in zip(before[start:end],after[start:end]))
        assert delta>30000, f"Click did not open world-generation UI ({delta} changed bytes)"
        p.stdin.close();p.stdout.read()
        assert p.wait(timeout=10)==0,p.stderr.read().decode(errors="replace")
    finally:
        if p.poll() is None: p.kill();p.wait()
print("OpenTTD frame and mouse-click smoke passed")
