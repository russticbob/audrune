#!/usr/bin/env python3
"""Exercise the packaged worker with no pre-existing game assets or saves."""
import os
import pathlib
import select
import struct
import subprocess
import sys
import tempfile
import time

binary = str(pathlib.Path(sys.argv[1]).resolve())
with tempfile.TemporaryDirectory(prefix="audrune-clean-home-") as temporary:
    env = dict(os.environ, HOME=temporary, XDG_DATA_HOME=temporary)
    env.pop("AUDRUNE_GAME_DEBUG", None)
    with tempfile.TemporaryFile() as logs:
        child = subprocess.Popen([binary, "--freedoom-worker"], cwd=temporary,
                                 env=env, stdin=subprocess.PIPE,
                                 stdout=subprocess.PIPE, stderr=logs)
        def read_exact(count, deadline):
            result = bytearray()
            while len(result) < count:
                if not select.select([child.stdout], [], [], max(0, deadline - time.monotonic()))[0]:
                    raise TimeoutError("No game frames")
                part = os.read(child.stdout.fileno(), count - len(result))
                if not part:
                    raise RuntimeError("Game worker exited before a full frame")
                result.extend(part)
            return result
        try:
            limit = time.monotonic() + 30
            for _ in range(3):
                width, height = struct.unpack("<II", read_exact(8, limit))
                assert 0 < width <= 1024 and 0 < height <= 1024, (width, height)
                read_exact(width * height * 3, limit)
            assert (pathlib.Path(temporary) / "audrune/freedoom").is_dir()
            print(f"Game worker smoke test: 3 frames ({width}x{height}) from bundled payload")
        except Exception:
            logs.seek(0)
            print(logs.read().decode(errors="replace"), file=sys.stderr)
            raise
        finally:
            child.stdin.close()
            child.stdin = None
            # Keep draining frames until the engine has noticed EOF.
            try:
                child.communicate(timeout=5)
            except (subprocess.TimeoutExpired, ValueError):
                child.kill()
                child.wait()
