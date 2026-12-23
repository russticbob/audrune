#!/usr/bin/env bash
set -euo pipefail
format=$1
mode=${2:-}
if [[ -n "$mode" && "$mode" != --package-only ]]; then exit 2; fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
base=${version%%-*}
pre=""
arch_version="$base"
deb_version="$base"
deb_file_version="$base"
rpm_release=1
if [[ "$version" == *-* ]]; then
  pre=${version#*-}
  arch_version="$base$pre"
  deb_version="$base~$pre"
  deb_file_version="$base.$pre"
  rpm_release="0.1.$pre"
fi
mkdir -p "${AUDRUNE_PACKAGE_DIR:-dist-ci}"
out=$(realpath "${AUDRUNE_PACKAGE_DIR:-dist-ci}")
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
install -Dm755 target/release/audrune "$root/usr/bin/audrune"
install -Dm644 docs/audrune.1 "$root/usr/share/man/man1/audrune.1"
for f in assets/demo/*; do install -Dm644 "$f" "$root/usr/share/audrune/demo/$(basename "$f")"; done
for f in prboom_libretro.so prboom.wad freedoom1.wad prboom-source.tar.gz prboom-COPYING.txt prboom-AUTHORS.txt freedoom-COPYING.txt freedoom-CREDITS.txt THIRD-PARTY.txt; do
  test -s "assets/freedoom/$f" || { echo "Incomplete optional payload: run packaging/build-freedoom.sh assets/freedoom" >&2; exit 1; }
done
cp -a assets/freedoom "$root/usr/share/audrune/"
for f in mayor_core.so tiles.png mayor-source.tar.gz COPYING.txt MicropolisPublicNameLicense.md THIRD-PARTY.txt; do
  test -s "assets/mayor/$f" || { echo "Incomplete optional payload: run packaging/build-mayor.sh assets/mayor" >&2; exit 1; }
done
cp -a assets/mayor "$root/usr/share/audrune/"
for f in openttd capture.so baseset/opengfx-7.1/opengfx.obg openttd-source.tar.xz opengfx-source.tar.xz THIRD-PARTY.txt; do
  test -s "assets/choochoo/$f" || { echo "Incomplete optional payload: run packaging/build-choochoo.sh assets/choochoo" >&2; exit 1; }
done
cp -a assets/choochoo "$root/usr/share/audrune/"
for f in bin/freeciv-gtk3.22 bin/freeciv-server lib/libfreeciv.so share/freeciv/amplio2.tilespec capture.so freeciv-source.tar.xz COPYING THIRD-PARTY.txt; do
  test -s "assets/onemoreturn/$f" || { echo "Incomplete optional payload: run packaging/build-onemoreturn.sh assets/onemoreturn" >&2; exit 1; }
done
cp -a assets/onemoreturn "$root/usr/share/audrune/"
for f in tower tower-source.tar.gz LICENSE FONT-LICENSE GO-LICENSE UPSTREAM-COMMIT THIRD-PARTY.txt; do
  test -s "assets/goingup/$f" || { echo "Incomplete optional payload: run packaging/build-goingup.sh assets/goingup" >&2; exit 1; }
done
cp -a assets/goingup "$root/usr/share/audrune/"
for f in flare capture.so flare-engine-v1.14.tar.gz ENGINE-COPYING GAME-LICENSE CREDITS.txt THIRD-PARTY.txt mods/fantasycore/settings.txt mods/empyrean_campaign/settings.txt; do
  test -s "assets/lootgoblin/$f" || { echo "Incomplete optional payload: run packaging/build-lootgoblin.sh assets/lootgoblin" >&2; exit 1; }
done
cp -a assets/lootgoblin "$root/usr/share/audrune/"
bash packaging/check-payload.sh create assets "$root/usr/share/audrune"
bash packaging/check-payload.sh verify "$root/usr/share/audrune"

for f in README.md CHANGELOG.md LICENSE; do install -Dm644 "$f" "$root/usr/share/doc/audrune/$f"; done
case "$format" in
 deb)
  mkdir -p "$root/DEBIAN"
  printf 'Package: audrune\nVersion: %s\nArchitecture: amd64\nMaintainer: Audrune contributors\nDepends: libasound2t64 | libasound2, libc6 (>= 2.39), libgcc-s1, libstdc++6, xvfb, libx11-6, libxtst6, libsdl2-2.0-0, libsdl2-image-2.0-0, libsdl2-mixer-2.0-0, libsdl2-ttf-2.0-0, zlib1g, liblzma5, liblzo2-2, libpng16-16t64, libgtk-3-0t64, libcurl4t64, libsqlite3-0, libicu74, libbz2-1.0, libzstd1, fonts-dejavu-core\nDescription: Terminal music player written in Rust\n' "$deb_version" > "$root/DEBIAN/control"
  dpkg-deb --root-owner-group --build "$root" "$out/audrune_${deb_file_version}_amd64.deb"
  if [[ "$mode" != --package-only ]]; then
    dpkg -i "$out/"*.deb
    audrune --version
    test -s /usr/share/man/man1/audrune.1 || test -s /usr/share/man/man1/audrune.1.gz
    bash packaging/check-payload.sh verify /usr/share/audrune
    python3 packaging/test-freedoom.py "$(command -v audrune)"
    python3 packaging/test-mayor.py "$(command -v audrune)"
    python3 packaging/test-choochoo.py "$(command -v audrune)"
    python3 packaging/test-onemoreturn.py "$(command -v audrune)"
    python3 packaging/test-goingup.py "$(command -v audrune)"
    python3 packaging/test-lootgoblin.py "$(command -v audrune)"
    dpkg -r audrune
  fi
  portable="audrune-v${version}-linux-x86_64"
  mkdir -p "$root/$portable/assets/demo"
  cp target/release/audrune README.md CHANGELOG.md LICENSE "$root/$portable/"
  install -Dm644 docs/audrune.1 "$root/$portable/man/man1/audrune.1"
  cp assets/demo/* "$root/$portable/assets/demo/"
  cp -a assets/freedoom assets/mayor assets/choochoo assets/onemoreturn assets/goingup assets/lootgoblin "$root/$portable/assets/"
  bash packaging/check-payload.sh create assets "$root/$portable/assets"
  bash packaging/check-payload.sh verify "$root/$portable/assets"
  tar -C "$root" -czf "$out/$portable.tar.gz" "$portable"
  if [[ "$mode" != --package-only ]]; then
    mkdir -p "$root/extracted"
    tar -xzf "$out/$portable.tar.gz" -C "$root/extracted"
    extracted="$root/extracted/$portable"
    bash packaging/check-payload.sh verify "$extracted/assets"
    test -s "$extracted/man/man1/audrune.1"
    for game in freedoom mayor choochoo onemoreturn goingup lootgoblin; do
      python3 "packaging/test-$game.py" "$extracted/audrune"
    done
  fi
  ;;
 rpm)
  mkdir -p "$root/rpmbuild"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}
  cat > "$root/rpmbuild/SPECS/audrune.spec" <<SPEC
Name: audrune
Version: $base
Release: $rpm_release
Summary: Terminal music player written in Rust
License: GPL-3.0-only AND GPL-3.0-or-later AND GPL-2.0-only AND GPL-2.0-or-later AND BSD-3-Clause AND MIT AND CC-BY-SA-3.0
Requires: xorg-x11-server-Xvfb, gtk3, dejavu-sans-fonts
URL: https://github.com/russticbob/audrune
%description
Local-first terminal music player.
%install
mkdir -p %{buildroot}
cp -a $root/usr %{buildroot}/
%files
/usr/bin/audrune
/usr/share/audrune
/usr/share/doc/audrune
/usr/share/man/man1/audrune.1*
SPEC
  rpmbuild -bb --define "_topdir $root/rpmbuild" "$root/rpmbuild/SPECS/audrune.spec"
  cp "$root"/rpmbuild/RPMS/x86_64/*.rpm "$out/"
  if [[ "$mode" != --package-only ]]; then
    rpm -i "$out/"*.rpm
    audrune --version
    test -s /usr/share/man/man1/audrune.1 || test -s /usr/share/man/man1/audrune.1.gz
    bash packaging/check-payload.sh verify /usr/share/audrune
    python3 packaging/test-freedoom.py "$(command -v audrune)"
    python3 packaging/test-mayor.py "$(command -v audrune)"
    python3 packaging/test-choochoo.py "$(command -v audrune)"
    python3 packaging/test-onemoreturn.py "$(command -v audrune)"
    python3 packaging/test-goingup.py "$(command -v audrune)"
    python3 packaging/test-lootgoblin.py "$(command -v audrune)"
    rpm -e audrune
  fi
  ;;
 arch)
  install -Dm644 LICENSE "$root/usr/share/licenses/audrune/LICENSE"
  printf 'pkgname = audrune\npkgver = %s-1\npkgdesc = Terminal music player written in Rust\nurl = https://github.com/russticbob/audrune\nbuilddate = %s\npackager = Audrune contributors\nsize = %s\narch = x86_64\nlicense = GPL-3.0-only\nlicense = GPL-3.0-or-later\nlicense = GPL-2.0-or-later\nlicense = BSD-3-Clause\nlicense = MIT\nlicense = CC-BY-SA-3.0\ndepend = alsa-lib\ndepend = glibc\ndepend = gcc-libs\ndepend = xorg-server-xvfb\ndepend = libx11\ndepend = libxtst\ndepend = sdl2-compat\ndepend = sdl2_image\ndepend = sdl2_mixer\ndepend = sdl2_ttf\ndepend = zlib\ndepend = xz\ndepend = lzo\ndepend = libpng\ndepend = gtk3\ndepend = curl\ndepend = sqlite\ndepend = icu\ndepend = bzip2\ndepend = zstd\ndepend = ttf-dejavu\n' "$arch_version" "$(date +%s)" "$(du -sb "$root/usr" | cut -f1)" > "$root/.PKGINFO"
  bsdtar --uid 0 --gid 0 -C "$root" -cf - .PKGINFO usr | zstd -T0 -o "$out/audrune-${arch_version}-1-x86_64.pkg.tar.zst"
  if [[ "$mode" != --package-only ]]; then
    pacman -U --noconfirm "$out/"*.pkg.tar.zst
    audrune --version
    test -s /usr/share/man/man1/audrune.1 || test -s /usr/share/man/man1/audrune.1.gz
    bash packaging/check-payload.sh verify /usr/share/audrune
    python3 packaging/test-freedoom.py "$(command -v audrune)"
    python3 packaging/test-mayor.py "$(command -v audrune)"
    python3 packaging/test-choochoo.py "$(command -v audrune)"
    python3 packaging/test-onemoreturn.py "$(command -v audrune)"
    python3 packaging/test-goingup.py "$(command -v audrune)"
    python3 packaging/test-lootgoblin.py "$(command -v audrune)"
    pacman -R --noconfirm audrune
  fi
  ;;
 *) exit 1;;
esac
cd "$out"
for f in *; do [[ "$f" == *.sha256 ]] || sha256sum "$f" > "$f.sha256"; done
