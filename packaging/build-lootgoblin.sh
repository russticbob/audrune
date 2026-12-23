#!/usr/bin/env bash
# Build the official standalone Flare engine and freely licensed campaign.
set -euo pipefail
out=${1:?pass the output directory}
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
out=$(realpath "$out")
version=1.14
base="https://github.com/flareteam/flare-game/releases/download/v$version"
engine="flare-engine-v$version.tar.gz"
game="flare-game-v$version.tar.gz"
engine_hash=523935a75e41de99590d9af75a56b679a43225fb69aa1d66b05a23fe0489a5d1
game_hash=527bc2b7167e3be2e8baccb93552f02448612434dd9386439f866fe8123028fc
cd "$work"
for f in "$engine" "$game"; do
  curl --fail --location --retry 3 --connect-timeout 20 --max-time 600 "$base/$f" -o "$f"
done
printf '%s  %s\n' "$engine_hash" "$engine" "$game_hash" "$game" | sha256sum -c -
tar -xf "$engine"
tar -xf "$game"
engine_dir="$work/flare-engine-v$version"
game_dir="$work/flare-game-v$version"
cmake -S "$engine_dir" -B "$work/build" -DCMAKE_BUILD_TYPE=Release -DCMAKE_POLICY_VERSION_MINIMUM=3.10
cmake --build "$work/build" --parallel "${AUDRUNE_BUILD_JOBS:-2}"
install -m755 "$work/build/flare" "$out/flare"
mkdir -p "$out/mods"
cp -a "$engine_dir/mods/default" "$engine_dir/mods/mods.txt" "$game_dir/mods/fantasycore" "$game_dir/mods/empyrean_campaign" "$out/mods/"
install -m644 "$engine_dir/COPYING" "$out/ENGINE-COPYING"
install -m644 "$engine_dir/CREDITS.engine.txt" "$out/CREDITS.engine.txt"
install -m644 "$game_dir/LICENSE.txt" "$out/GAME-LICENSE"
install -m644 "$game_dir/CREDITS.txt" "$out/CREDITS.txt"
install -m644 "$work/$engine" "$root/packaging/choochoo-x11.c" "$out/"
"${CC:-cc}" -O2 -fPIC -shared "$root/packaging/choochoo-x11.c" -o "$out/capture.so" $(pkg-config --cflags --libs x11 xtst)
cat > "$out/THIRD-PARTY.txt" <<NOTICE
Flare engine $version: https://github.com/flareteam/flare-engine (GPL-3.0-or-later).
Flare Empyrean Campaign $version: https://github.com/flareteam/flare-game (CC BY-SA 3.0;
see included GAME-LICENSE and credits for asset-specific attributions).
Official release: $base
Engine archive SHA-256: $engine_hash
Campaign archive SHA-256: $game_hash
The unmodified engine source archive and campaign data files are included.
The game runs as a separate process. Audrune forwards input and captures its private X11 display.
SDL2 libraries and Xvfb are system package dependencies; game audio is muted.
NOTICE
