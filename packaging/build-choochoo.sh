#!/usr/bin/env bash
# Build the upstream game with distribution libraries; include OpenGFX and corresponding sources.
set -euo pipefail
out=${1:?pass the output directory}
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
out=$(realpath "$out")
download() {
  curl --fail --location --retry 3 --connect-timeout 20 --max-time 240 -o "$work/$2" "$1"
  printf '%s  %s\n' "$3" "$work/$2" | sha256sum -c -
}
download https://cdn.openttd.org/openttd-releases/15.1/openttd-15.1-source.tar.xz openttd-source.tar.xz 22466afe047ca2b77f18e7d4890d3b38f1c1b27f15c795ec20cc1e7045a9b169
download https://cdn.openttd.org/opengfx-releases/7.1/opengfx-7.1-all.zip opengfx.zip 928fcf34efd0719a3560cbab6821d71ce686b6315e8825360fba87a7a94d7846
download https://cdn.openttd.org/opengfx-releases/7.1/opengfx-7.1-source.tar.xz opengfx-source.tar.xz 5322524ffd854cb65d1a4f156d84a3573c4156d08c3757aafd1b8fa3cda41f5a
tar -xf "$work/openttd-source.tar.xz" -C "$work"
# Use system SDL2 plus standard compression libraries. Audio is deliberately muted.
# Avoid embedding unrelated library binaries and their redistribution obligations.
cmake -S "$work/openttd-15.1" -B "$work/build" -DCMAKE_BUILD_TYPE=Release \
  -DOPTION_INSTALL_FHS=OFF -DOPTION_PACKAGE_DEPENDENCIES=OFF \
  -DCMAKE_DISABLE_FIND_PACKAGE_Fluidsynth=TRUE -DCMAKE_DISABLE_FIND_PACKAGE_Allegro=TRUE \
  -DCMAKE_DISABLE_FIND_PACKAGE_OpenGL=TRUE -DCMAKE_DISABLE_FIND_PACKAGE_CURL=TRUE \
  -DCMAKE_DISABLE_FIND_PACKAGE_OpusFile=TRUE -DCMAKE_DISABLE_FIND_PACKAGE_Freetype=TRUE \
  -DCMAKE_DISABLE_FIND_PACKAGE_Fontconfig=TRUE -DCMAKE_DISABLE_FIND_PACKAGE_Harfbuzz=TRUE \
  -DCMAKE_DISABLE_FIND_PACKAGE_ICU=TRUE
cmake --build "$work/build" --parallel "${AUDRUNE_BUILD_JOBS:-2}"
cmake --install "$work/build" --prefix "$out"
"$out/openttd" -h > "$work/openttd-help.txt"
grep -q 'SDL Video Driver' "$work/openttd-help.txt"
python3 -m zipfile -e "$work/opengfx.zip" "$work"
tar -xf "$work/opengfx-7.1.tar" -C "$out/baseset"
"${CC:-cc}" -O2 -fPIC -shared "$root/packaging/choochoo-x11.c" -o "$out/capture.so" $(pkg-config --cflags --libs x11 xtst)
install -m644 "$work/openttd-source.tar.xz" "$work/opengfx-source.tar.xz" "$out/"
install -m644 "$root/packaging/choochoo-x11.c" "$out/"
cat > "$out/THIRD-PARTY.txt" <<NOTICE
OpenTTD 15.1: https://www.openttd.org/ (GPL-2.0-only).
OpenGFX 7.1: https://github.com/OpenTTD/OpenGFX (see included license).
Both upstream source archives are included. The game runs in a separate process
from Audrune with its own upstream license and bundled free graphics.
The virtual display and shared X11/SDL/compression libraries are system package dependencies.
NOTICE
