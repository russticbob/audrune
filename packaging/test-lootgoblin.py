#!/usr/bin/env python3
"""Check actual Flare campaign framebuffer, play-menu click and character UI."""
import os, pathlib, select, struct, subprocess, sys, tempfile, time
from game_window_test import verify_window_fitter

exe = str(pathlib.Path(sys.argv[1]).resolve())
def exact(pipe,n):
    data=bytearray()
    deadline=time.monotonic()+20
    while len(data)<n:
        if not select.select([pipe],[],[],max(0,deadline-time.monotonic()))[0]:
            raise AssertionError("Flare framebuffer timeout")
        chunk=os.read(pipe.fileno(),n-len(data))
        if not chunk: raise AssertionError("Flare closed its framebuffer")
        data.extend(chunk)
    return bytes(data)
def frame(p):
    w,h=struct.unpack("<II",exact(p.stdout,8))
    assert (w,h)==(800,600),(w,h)
    return exact(p.stdout,w*h*3)
def frames_for(p,secs,latest=None):
    deadline=time.monotonic()+secs
    while time.monotonic()<deadline:
        if select.select([p.stdout],[],[],min(.2,max(0,deadline-time.monotonic())))[0]:
            latest=frame(p)
    return latest
def click(p,x,y):
    for op in (2,3):
        p.stdin.write(struct.pack("<BBHHBB",op,1,x,y,0,0))
        time.sleep(.12)
def change(a,b):
    assert b and sum(x!=y for x,y in zip(a,b))>10000, "Expected a visible Flare UI change"
def snapshot(img,name):
    if os.environ.get("AUDRUNE_TEST_SNAPSHOTS"):
        pathlib.Path("/tmp/audrune-flare-"+name+".ppm").write_bytes(b"P6\n800 600\n255\n"+img)
with tempfile.TemporaryDirectory(prefix="audrune-lootgoblin-test-") as home:
    env=dict(os.environ,HOME=home,XDG_DATA_HOME=home,XDG_CONFIG_HOME=home)
    with tempfile.TemporaryFile() as log:
        p=subprocess.Popen([exe,"--lootgoblin-worker"],env=env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=log,bufsize=0)
        try:
            menu=frame(p)
            menu=frames_for(p,6,menu)
            assert len(set(menu))>100, "No rendered Flare campaign title"
            menu=verify_window_fitter(p,menu,b"Flare",(0,0,800,600),frames_for)
            snapshot(menu,"menu")
            config=(pathlib.Path(home)/"audrune/lootgoblin/flare/settings.txt").read_text()
            assert "fullscreen=0" in config
            click(p,400,500)
            play=frames_for(p,2,menu)
            change(menu,play)
            snapshot(play,"play")
            click(p,560,488)
            character=frames_for(p,2,play)
            change(play,character)
            snapshot(character,"character")
            click(p,464,586)
            intro=frames_for(p,3,character)
            change(character,intro)
            p.stdin.write(struct.pack("<BBHHBB",5,0,0xff1b,0,0,0))
            world=frames_for(p,5,intro)
            change(intro,world)
            snapshot(world,"world")
            p.stdin.write(struct.pack("<BBHHBB",2,1,480,240,0,0))
            moved=frames_for(p,1.5,world)
            p.stdin.write(struct.pack("<BBHHBB",3,1,480,240,0,0))
            change(world,moved)
            snapshot(moved,"moved")
            assert list(pathlib.Path(home).rglob("*.txt")), "Missing local game profile"
            p.stdin.close()
            p.stdout.read()
            assert p.wait(timeout=10)==0
        except Exception:
            diagnostics=os.environ.get("AUDRUNE_SMOKE_DIAGNOSTICS")
            if diagnostics:
                from PIL import Image
                for stage in ("menu","play","character","intro","world","moved"):
                    img=locals().get(stage)
                    if img is not None:
                        Image.frombytes("RGB",(800,600),img).save(pathlib.Path(diagnostics)/f"flare-{stage}-{p.pid}.png")
            log.seek(0);print(log.read().decode(errors="replace"),file=sys.stderr)
            raise
        finally:
            if p.poll() is None:
                if not p.stdin.closed: p.stdin.close()
                try: p.wait(timeout=5)
                except subprocess.TimeoutExpired: p.kill();p.wait()
print("Flare campaign framebuffer, character creation, cutscene skip and held mouse input smoke passed")
