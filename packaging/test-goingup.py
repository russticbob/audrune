#!/usr/bin/env python3
"""Real tower worker: launch, mouse-driven new game, build palette, save and reload."""
import os, pathlib, select, struct, subprocess, sys, tempfile, time

exe = str(pathlib.Path(sys.argv[1]).resolve())
def exact(pipe,n):
    data=bytearray()
    end=time.monotonic()+10
    while len(data)<n:
        if not select.select([pipe],[],[],max(0,end-time.monotonic()))[0]:
            raise AssertionError("Tower framebuffer timeout")
        chunk=os.read(pipe.fileno(),n-len(data))
        if not chunk: raise AssertionError("Tower closed its framebuffer")
        data.extend(chunk)
    return bytes(data)
def frame(p):
    w,h=struct.unpack("<II",exact(p.stdout,8))
    assert (w,h)==(640,480), (w,h)
    return exact(p.stdout,w*h*3)
def frames_for(p,secs):
    latest=None; deadline=time.monotonic()+secs
    while time.monotonic()<deadline:
        if select.select([p.stdout],[],[],min(.2,max(0,deadline-time.monotonic())))[0]:
            latest=frame(p)
    return latest
def click(p,x,y):
    for op in (2,3):
        p.stdin.write(struct.pack("<BBHHBB",op,1,x,y,0,0))
        time.sleep(.08)
def key(p,k):
    p.stdin.write(struct.pack("<BBHHBB",5,0,k,0,0,0))
def change(a,b):
    assert b and sum(x!=y for x,y in zip(a,b))>2000, "Expected a visible UI change"
def stop(p):
    p.stdin.close()
    p.stdout.read()
    assert p.wait(timeout=10)==0
with tempfile.TemporaryDirectory(prefix="audrune-goingup-test-") as home:
    env=dict(os.environ,HOME=home,XDG_DATA_HOME=home)
    save=pathlib.Path(home)/"audrune/goingup/tower.json"
    with tempfile.TemporaryFile() as log:
        def start():
            return subprocess.Popen([exe,"--goingup-worker"],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=log,bufsize=0)
        p=start()
        try:
            menu=frame(p)
            assert len(set(menu))>8, "No rendered tower menu"
            click(p,215,264)
            game=frames_for(p,1.5)
            change(menu,game)
            assert save.is_file() and save.stat().st_size>100, "New tower did not save"
            key(p,ord("b"))
            palette=frames_for(p,.7)
            change(game,palette)
            stop(p)
            p=start()
            menu=frame(p)
            key(p,ord("c"))
            resumed=frames_for(p,1.5)
            change(menu,resumed)
            stop(p)
        except Exception:
            log.seek(0);print(log.read().decode(errors="replace"),file=sys.stderr)
            raise
        finally:
            if p.poll() is None:
                if not p.stdin.closed: p.stdin.close()
                try: p.wait(timeout=5)
                except subprocess.TimeoutExpired: p.kill();p.wait()
print("Tower framebuffer, mouse, build palette, save and reload smoke passed")
