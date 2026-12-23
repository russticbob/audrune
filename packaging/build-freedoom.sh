#!/usr/bin/env bash
# Prepare the optional game payload from pinned upstream sources.
set -euo pipefail
revision=da8a1f68fcd1a742ef9be0d98af9c67e8ab494e1
version=0.13.0
zip_sha=3f9b264f3e3ce503b4fb7f6bdcb1f419d93c7b546f4df3e874dd878db9688f59
out=${1:?pass the output directory}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/payload" "$work/extracted"
git init -q "$work/prboom"
git -C "$work/prboom" fetch --quiet --depth 1 https://github.com/libretro/libretro-prboom.git "$revision"
git -C "$work/prboom" checkout -q --detach FETCH_HEAD
test "$(git -C "$work/prboom" rev-parse HEAD)" = "$revision"
platform=unix
core=prboom_libretro.so
if [[ "${AUDRUNE_TARGET_OS:-linux}" == windows ]]; then
    platform=win
    core=prboom_libretro.dll
    export CC=x86_64-w64-mingw32-gcc CXX=x86_64-w64-mingw32-g++ AR=x86_64-w64-mingw32-ar
fi
make -C "$work/prboom" -j"${AUDRUNE_BUILD_JOBS:-2}" CC="${CC:-cc}" CXX="${CXX:-c++}" AR="${AR:-ar}" platform="$platform" HAVE_HW_RENDER=0 HAVE_HW_GL=0 HAVE_HW_VULKAN=0 >"$work/build.log" 2>&1 || { tail -80 "$work/build.log"; exit 1; }
install -m755 "$work/prboom/$core" "$work/payload/"
install -m644 "$work/prboom/prboom.wad" "$work/payload/"
install -m644 "$work/prboom/COPYING" "$work/payload/prboom-COPYING.txt"
install -m644 "$work/prboom/AUTHORS" "$work/payload/prboom-AUTHORS.txt"
git -C "$work/prboom" archive --format=tar.gz --prefix="prboom-$revision/" -o "$work/payload/prboom-source.tar.gz" "$revision"
curl --fail --location --retry 3 --connect-timeout 20 --max-time 240 -o "$work/freedoom.zip" "https://github.com/freedoom/freedoom/releases/download/v$version/freedoom-$version.zip"
printf '%s  %s\n' "$zip_sha" "$work/freedoom.zip" | sha256sum -c -
if command -v unzip >/dev/null; then
    unzip -q "$work/freedoom.zip" -d "$work/extracted"
else
    bsdtar -xf "$work/freedoom.zip" -C "$work/extracted"
fi
data="$work/extracted/freedoom-$version"
install -m644 "$data/freedoom1.wad" "$work/payload/"
install -m644 "$data/COPYING.txt" "$work/payload/freedoom-COPYING.txt"
install -m644 "$data/CREDITS.txt" "$work/payload/freedoom-CREDITS.txt"
{
    printf 'Freedoom Phase 1 %s: https://github.com/freedoom/freedoom/releases/tag/v%s\n' "$version" "$version"
    printf 'PrBoom libretro: https://github.com/libretro/libretro-prboom/tree/%s\n' "$revision"
    printf 'PrBoom corresponding source is included as prboom-source.tar.gz. Built with make platform=%s HAVE_HW_RENDER=0 HAVE_HW_GL=0 HAVE_HW_VULKAN=0. See the included upstream license and author notices.\n' "$platform"
} >"$work/payload/THIRD-PARTY.txt"
mkdir -p "$out"
install -m755 "$work/payload/$core" "$out/"
for file in "$work/payload/"*; do
    [[ "$(basename "$file")" == "$core" ]] || install -m644 "$file" "$out/"
done
printf 'Prepared payload: %s\n' "$out"
