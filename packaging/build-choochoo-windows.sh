#!/usr/bin/env bash
# Upstream Win64 portable distribution plus its matching GPL sources and OpenGFX.
set -euo pipefail
out=${1:?pass the output directory}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
out=$(realpath "$out")
download() {
  curl --fail --location --retry 3 --connect-timeout 20 --max-time 240 -o "$work/$2" "$1"
  printf '%s  %s\n' "$3" "$work/$2" | sha256sum -c -
}
download https://cdn.openttd.org/openttd-releases/15.1/openttd-15.1-windows-win64.zip openttd-win64.zip d3d4b9f3c3e221e86e5d19afc7061755f9544f47ec4a87b04402d3bf3baf88d9
download https://cdn.openttd.org/openttd-releases/15.1/openttd-15.1-source.tar.xz openttd-source.tar.xz 22466afe047ca2b77f18e7d4890d3b38f1c1b27f15c795ec20cc1e7045a9b169
download https://cdn.openttd.org/opengfx-releases/7.1/opengfx-7.1-all.zip opengfx.zip 928fcf34efd0719a3560cbab6821d71ce686b6315e8825360fba87a7a94d7846
download https://cdn.openttd.org/opengfx-releases/7.1/opengfx-7.1-source.tar.xz opengfx-source.tar.xz 5322524ffd854cb65d1a4f156d84a3573c4156d08c3757aafd1b8fa3cda41f5a
python3 -m zipfile -e "$work/openttd-win64.zip" "$work"
game=$(find "$work" -type f -name openttd.exe -print -quit)
test -n "$game"
cp -a "$(dirname "$game")"/. "$out/"
python3 -m zipfile -e "$work/opengfx.zip" "$work"
tar -xf "$work/opengfx-7.1.tar" -C "$out/baseset"
install -m644 "$work/openttd-source.tar.xz" "$work/opengfx-source.tar.xz" "$out/"
test -f "$out/baseset/opengfx-7.1/opengfx.obg"
cat > "$out/THIRD-PARTY.txt" <<NOTICE
OpenTTD 15.1 official portable Windows distribution (GPL-2.0-only).
https://www.openttd.org/
OpenGFX 7.1: https://github.com/OpenTTD/OpenGFX (see included license).
Matching upstream source archives and all upstream notices are included.
Audrune captures the game's software-rendered client window on an isolated
Windows desktop and sends mouse/key messages only to that game process.
NOTICE
