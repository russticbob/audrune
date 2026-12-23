#!/usr/bin/env bash
set -euo pipefail
format=$1
mode=${2:-}
if [[ -n "$mode" && "$mode" != --package-only ]]; then exit 2; fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
base=${version%%-*}
pre=${version#*-}
mkdir -p "${AUDRUNE_PACKAGE_DIR:-dist-ci}"
out=$(realpath "${AUDRUNE_PACKAGE_DIR:-dist-ci}")
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
install -Dm755 target/release/audrune "$root/usr/bin/audrune"
for f in assets/demo/*; do install -Dm644 "$f" "$root/usr/share/audrune/demo/$(basename "$f")"; done
for f in prboom_libretro.so prboom.wad freedoom1.wad prboom-source.tar.gz prboom-COPYING.txt prboom-AUTHORS.txt freedoom-COPYING.txt freedoom-CREDITS.txt THIRD-PARTY.txt; do
  test -s "assets/freedoom/$f" || { echo "Incomplete optional payload: run packaging/build-freedoom.sh assets/freedoom" >&2; exit 1; }
done
cp -a assets/freedoom "$root/usr/share/audrune/"

for f in README.md CHANGELOG.md LICENSE; do install -Dm644 "$f" "$root/usr/share/doc/audrune/$f"; done
case "$format" in
 deb)
  mkdir -p "$root/DEBIAN"
  printf 'Package: audrune\nVersion: %s~%s\nArchitecture: amd64\nMaintainer: Audrune contributors\nDepends: libasound2t64 | libasound2, libc6 (>= 2.39), libgcc-s1\nDescription: Terminal music player written in Rust\n' "$base" "$pre" > "$root/DEBIAN/control"
  dpkg-deb --root-owner-group --build "$root" "$out/audrune_${base}.${pre}_amd64.deb"
  if [[ "$mode" != --package-only ]]; then
    dpkg -i "$out/"*.deb
    audrune --version
    python3 packaging/test-freedoom.py "$(command -v audrune)"
    dpkg -r audrune
  fi
  portable="audrune-v${version}-linux-x86_64"
  mkdir -p "$root/$portable/assets/demo"
  cp target/release/audrune README.md CHANGELOG.md LICENSE "$root/$portable/"
  cp assets/demo/* "$root/$portable/assets/demo/"
  cp -a assets/freedoom "$root/$portable/assets/"
  if [[ "$mode" != --package-only ]]; then
    python3 packaging/test-freedoom.py "$root/$portable/audrune"
  fi
  tar -C "$root" -czf "$out/$portable.tar.gz" "$portable"
  ;;
 rpm)
  mkdir -p "$root/rpmbuild"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}
  cat > "$root/rpmbuild/SPECS/audrune.spec" <<SPEC
Name: audrune
Version: $base
Release: 0.1.$pre
Summary: Terminal music player written in Rust
License: GPL-3.0-only AND GPL-2.0-or-later AND BSD-3-Clause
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
SPEC
  rpmbuild -bb --define "_topdir $root/rpmbuild" "$root/rpmbuild/SPECS/audrune.spec"
  cp "$root"/rpmbuild/RPMS/x86_64/*.rpm "$out/"
  if [[ "$mode" != --package-only ]]; then
    rpm -i "$out/"*.rpm
    audrune --version
    python3 packaging/test-freedoom.py "$(command -v audrune)"
    rpm -e audrune
  fi
  ;;
 arch)
  install -Dm644 LICENSE "$root/usr/share/licenses/audrune/LICENSE"
  printf 'pkgname = audrune\npkgver = %s%s-1\npkgdesc = Terminal music player written in Rust\nurl = https://github.com/russticbob/audrune\nbuilddate = %s\npackager = Audrune contributors\nsize = %s\narch = x86_64\nlicense = GPL-3.0-only\nlicense = GPL-2.0-or-later\nlicense = BSD-3-Clause\ndepend = alsa-lib\ndepend = glibc\ndepend = gcc-libs\n' "$base" "$pre" "$(date +%s)" "$(du -sb "$root/usr" | cut -f1)" > "$root/.PKGINFO"
  bsdtar --uid 0 --gid 0 -C "$root" -cf - .PKGINFO usr | zstd -T0 -o "$out/audrune-${base}${pre}-1-x86_64.pkg.tar.zst"
  if [[ "$mode" != --package-only ]]; then
    pacman -U --noconfirm "$out/"*.pkg.tar.zst
    audrune --version
    python3 packaging/test-freedoom.py "$(command -v audrune)"
    pacman -R --noconfirm audrune
  fi
  ;;
 *) exit 1;;
esac
cd "$out"
for f in *; do sha256sum "$f" > "$f.sha256"; done
