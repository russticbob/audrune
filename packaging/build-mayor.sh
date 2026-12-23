#!/usr/bin/env bash
# The original GPL engine, tile sheet, and all corresponding source are bundled.
set -euo pipefail
revision=c1ba672d6d9afbba50658fbc33da7f2d59ad0d29
out=${1:?pass the output directory}
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
repo="$work/upstream"
git init -q "$repo"
git -C "$repo" fetch --quiet --depth 1 --filter=blob:none https://github.com/SimHacker/micropolis.git "$revision"
git -C "$repo" sparse-checkout init --cone
git -C "$repo" sparse-checkout set MicropolisCore/src/MicropolisEngine/src MicropolisCore/src/images/micropolisEngine
git -C "$repo" checkout -q --detach FETCH_HEAD
test "$(git -C "$repo" rev-parse HEAD)" = "$revision"
p="$repo/MicropolisCore/src/MicropolisEngine/src"
mkdir -p "$out"
if [[ "${AUDRUNE_TARGET_OS:-linux}" == windows ]]; then
    x86_64-w64-mingw32-g++ -std=c++11 -O2 -shared -static-libgcc -static-libstdc++ -Wl,--export-all-symbols -include "$root/packaging/mayor-windows-compat.h" -I"$p" "$root/packaging/mayor-bridge.cpp" "$p"/*.cpp -o "$out/mayor_core.dll"
else
    "${CXX:-g++}" -std=c++11 -O2 -fPIC -shared -I"$p" "$root/packaging/mayor-bridge.cpp" "$p"/*.cpp -o "$out/mayor_core.so"
fi
install -m644 "$repo/MicropolisCore/src/images/micropolisEngine/tiles.png" "$out/tiles.png"
git -C "$repo" show HEAD:micropolis-activity/COPYING > "$out/COPYING.txt"
install -m644 "$repo/MicropolisPublicNameLicense.md" "$out/MicropolisPublicNameLicense.md"
mkdir -p "$work/source"
cp -a "$p" "$work/source/engine"
cp "$root/packaging/mayor-bridge.cpp" "$root/packaging/build-mayor.sh" "$root/packaging/mayor-windows-compat.h" "$work/source/"
cp "$out/tiles.png" "$out/COPYING.txt" "$out/MicropolisPublicNameLicense.md" "$work/source/"
tar -C "$work/source" -czf "$out/mayor-source.tar.gz" .
cat > "$out/THIRD-PARTY.txt" <<NOTICE
Audrune Mayor mode: an independent terminal frontend to the Micropolis engine.
Micropolis is a registered trademark of Micropolis Corporation (Micropolis GmbH) and is licensed here as a courtesy of the owner.
https://micropolis.com
Original engine and assets: Copyright (C) 1989-2007 Electronic Arts Inc., GPL-3.0-or-later with additional terms in the source.
Upstream: https://github.com/SimHacker/micropolis/tree/$revision
The bundled source archive includes the unmodified engine, tile sheet, adapter and build script. No affiliation or endorsement is claimed.
NOTICE
