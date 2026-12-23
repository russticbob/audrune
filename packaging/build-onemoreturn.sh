#!/usr/bin/env bash
# Build the actual upstream client and server against distribution libraries.
set -euo pipefail
out=${1:?pass the output directory}
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
out=$(realpath "$out")
sha=2720076d50f29db42cdc5e510e7c098f7793f7c0ac410fdf390a52bc57507917
archive="$work/freeciv-source.tar.xz"
# A verified local archive can be reused on subsequent builds.
if [[ -f "$out/freeciv-source.tar.xz" ]]; then
  cp "$out/freeciv-source.tar.xz" "$archive"
else
  curl --fail --location --retry 3 --connect-timeout 20 --max-time 300 \
    -o "$archive" https://files.freeciv.org/stable/freeciv-3.2.7.tar.xz
fi
printf '%s  %s\n' "$sha" "$archive" | sha256sum -c -
tar -xf "$archive" -C "$work"
meson setup "$work/build" "$work/freeciv-3.2.7" --prefix=/usr --libdir=lib \
  --buildtype=release -Dclients=gtk3.22 -Dfcmp= -Dtools= -Dsyslua=false \
  -Daudio=none -Dmwand=false -Dreadline=false -Dnls=false
meson compile -C "$work/build" -j "${AUDRUNE_BUILD_JOBS:-2}"
meson install -C "$work/build" --no-rebuild --destdir "$work/stage"
mkdir -p "$out/bin" "$out/lib" "$out/share/doc"
cp -a "$work/stage/usr/bin/freeciv-gtk3.22" "$work/stage/usr/bin/freeciv-server" "$out/bin/"
cp -a "$work/stage/usr/lib/libfreeciv.so"* "$out/lib/"
cp -a "$work/stage/usr/share/freeciv" "$out/share/"
cp -a "$work/stage/usr/share/doc/freeciv" "$out/share/doc/"
install -m644 "$archive" "$out/freeciv-source.tar.xz"
install -m644 "$work/freeciv-3.2.7/COPYING" "$out/COPYING"
"${CC:-cc}" -O2 -fPIC -shared "$root/packaging/choochoo-x11.c" -o "$out/capture.so" $(pkg-config --cflags --libs x11 xtst)
install -m644 "$root/packaging/choochoo-x11.c" "$out/"
cat > "$out/THIRD-PARTY.txt" <<NOTICE
Freeciv 3.2.7: https://www.freeciv.org/
The upstream source archive, COPYING, upstream documentation and data are included.
Client and server run separately from Audrune. Local games bind to localhost with
LAN announcements disabled. Audio support is disabled for uninterrupted music.
GTK3 and other shared libraries are distribution package dependencies.
NOTICE
LD_LIBRARY_PATH="$out/lib" "$out/bin/freeciv-gtk3.22" --version
