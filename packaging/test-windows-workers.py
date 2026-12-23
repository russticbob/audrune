#!/usr/bin/env python3
"""Exercise real game workers over Windows-compatible binary pipes."""
import os
import pathlib
import queue
import struct
import subprocess
import sys
import tempfile
import threading
import time

EXE = str(pathlib.Path(sys.argv[1]).resolve())
MODE = sys.argv[2]

class Worker:
    def __init__(self, flag, env, cwd):
        self.log = tempfile.TemporaryFile()
        self.p = subprocess.Popen([EXE, flag], cwd=cwd, env=env,
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=self.log, bufsize=0)
        self.frames = queue.Queue(maxsize=8)
        self.error = None
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()

    def exact(self, n):
        result = bytearray()
        while len(result) < n:
            data = self.p.stdout.read(n-len(result))
            if not data:
                raise EOFError("worker frame stream ended")
            result.extend(data)
        return bytes(result)

    def read(self):
        try:
            while True:
                w,h = struct.unpack("<II", self.exact(8))
                if not (0 < w <= 2048 and 0 < h <= 2048):
                    raise ValueError(f"Invalid framebuffer dimensions: {w}x{h}")
                frame = (w,h,self.exact(w*h*3))
                try:
                    self.frames.put_nowait(frame)
                except queue.Full:
                    try: self.frames.get_nowait()
                    except queue.Empty: pass
                    self.frames.put_nowait(frame)
        except Exception as e:
            self.error = e

    def frame(self, dimensions=None, timeout=25):
        deadline = time.monotonic()+timeout
        while time.monotonic() < deadline:
            try:
                w,h,pixels = self.frames.get(timeout=.25)
                if dimensions: assert (w,h)==dimensions, (w,h)
                return pixels
            except queue.Empty:
                if self.error: raise self.error
        raise TimeoutError("Worker did not produce a frame")

    def send(self, b):
        self.p.stdin.write(b)
        self.p.stdin.flush()

    def changed(self, previous, dimensions, timeout=10):
        end = time.monotonic()+timeout
        while time.monotonic() < end:
            f = self.frame(dimensions, timeout=max(.5,end-time.monotonic()))
            if f != previous: return f
        raise AssertionError("No visible change from input")

    def stop(self):
        self.p.stdin.close()
        assert self.p.wait(timeout=10)==0
        self.reader.join(timeout=2)

    def close(self):
        if self.p.poll() is None:
            if not self.p.stdin.closed: self.p.stdin.close()
            try: self.p.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.p.kill(); self.p.wait()
        self.reader.join(timeout=2)
        self.log.seek(0)
        message = self.log.read().decode(errors="replace")
        self.log.close()
        if message: print(message[-6000:])

def start(flag, env, cwd):
    worker = Worker(flag,env,cwd)
    workers.append(worker)
    return worker

def mouse(worker,x,y):
    for op in (2,3):
        worker.send(struct.pack("<BBHHBB",op,1,x,y,0,0))
        time.sleep(.08)

def key(worker,k):
    worker.send(struct.pack("<BBHHBB",5,0,k,0,0,0))

workers = []
with tempfile.TemporaryDirectory(prefix="audrune-win-worker-") as home:
    env=dict(os.environ,XDG_DATA_HOME=home,XDG_CONFIG_HOME=home,
             XDG_STATE_HOME=home,XDG_CACHE_HOME=home)
    try:
        if MODE=="freedoom":
            p=start("--freedoom-worker",env,home)
            first=p.frame()
            assert len(set(first))>16, "No actual rendered game"
            p.frame(); p.frame()
            p.stop()
        elif MODE=="mayor":
            gold = bytes([255,220,80])
            mint = bytes([104,242,190])
            def pixel(f,x,y):
                i=(y*320+x)*3
                return f[i:i+3]
            def region(f,x,y,w,h=7):
                return b"".join(f[(row*320+x)*3:(row*320+x+w)*3] for row in range(y,y+h))
            def until(worker,predicate):
                deadline = time.monotonic()+15
                while time.monotonic()<deadline:
                    f=worker.frame((320,284), timeout=max(.5,deadline-time.monotonic()))
                    if predicate(f): return f
                raise AssertionError("Mayor menu did not respond")
            expected_tax = expected_road = None
            for iteration in range(2):
                p=start("--mayor-worker",env,home)
                first=p.frame((320,284))
                assert len(set(first))>16
                p.send(b"m")
                hall=until(p,lambda f: pixel(f,5,24)==mint and pixel(f,14,68)==gold)
                p.send(b" ")
                budget=until(p,lambda f: pixel(f,12,89)==gold)
                old_tax=region(budget,103,89,24)
                if iteration==0:
                    p.send(b"l")
                    changed=until(p,lambda f: pixel(f,12,89)==gold and region(f,103,89,24)!=old_tax)
                    expected_tax=region(changed,103,89,24)
                    p.send(b"j")
                    funded=until(p,lambda f: pixel(f,12,111)==gold)
                    old_road=region(funded,103,111,24)
                    p.send(b"h")
                    changed=until(p,lambda f: pixel(f,12,111)==gold and region(f,103,111,24)!=old_road)
                    expected_road=region(changed,103,111,24)
                else:
                    assert region(budget,103,89,24)==expected_tax, "Tax rate did not persist"
                    p.send(b"j")
                    funded=until(p,lambda f: pixel(f,12,111)==gold)
                    assert region(funded,103,111,24)==expected_road, "Road funding did not persist"
                p.send(b"\x1bj ")
                until(p,lambda f: pixel(f,5,24)==mint and region(f,12,32,138)!=region(hall,12,32,138) and pixel(f,12,111)!=gold)
                p.send(b"m")
                until(p,lambda f: pixel(f,5,24)!=mint)
                p.send(b"lvvvs")
                p.changed(first,(320,284))
                p.stop()
                assert (pathlib.Path(home)/"audrune/mayor/city.cty").stat().st_size>20000
        elif MODE=="choochoo":
            p=start("--choochoo-worker",env,home)
            first=p.frame((640,480),timeout=35)
            assert len(set(first))>16, "No actual OpenTTD pixels"
            # New Game has a stable toolbar button in the center of the title
            # menu; background animated pixels outside it cannot satisfy this.
            def menu_region(f):
                return b"".join(f[(y*640+270)*3:(y*640+370)*3] for y in range(108,126))
            initial=menu_region(first)
            mouse(p,320,118)
            end=time.monotonic()+20
            while time.monotonic()<end:
                if menu_region(p.frame((640,480)))!=initial: break
            else:
                raise AssertionError("OpenTTD did not react to the New Game click")
            p.stop()
        elif MODE=="goingup":
            p=start("--goingup-worker",env,home)
            first=p.frame((640,480))
            assert len(set(first))>8
            mouse(p,215,264)
            game=p.changed(first,(640,480))
            key(p,ord("b"))
            p.changed(game,(640,480))
            p.stop()
            assert (pathlib.Path(home)/"audrune/goingup/tower.json").stat().st_size>100
            p=start("--goingup-worker",env,home)
            first=p.frame((640,480))
            key(p,ord("c"))
            p.changed(first,(640,480))
            p.stop()
        else:
            raise ValueError(MODE)
        print(f"Game worker {MODE}: frame/input/exit smoke passed")
    finally:
        for p in workers: p.close()
