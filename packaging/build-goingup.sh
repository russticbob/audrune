#!/usr/bin/env bash
# Compile the MIT-licensed terminal tower game with a small framebuffer adapter.
set -euo pipefail
out=${1:?pass the output directory}
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"
out=$(realpath "$out")
commit=5043efda235d4110c7a4ecb8b0155aea4b2fc4e5
git init -q "$work/upstream"
git -C "$work/upstream" fetch --depth 1 https://github.com/hmderdoc/sim-tower-terminal.git "$commit"
test "$(git -C "$work/upstream" rev-parse FETCH_HEAD)" = "$commit"
mkdir -p "$work/src"
# Include only required upstream source; omit unverified VGA/TheDraw fonts and screenshots.
git -C "$work/upstream" archive FETCH_HEAD LICENSE README.md go.mod go.sum internal/sim internal/ui internal/screen internal/term | tar -xf - -C "$work/src"
cd "$work/src"
python3 "$root/packaging/patch-goingup.py"
mkdir -p cmd/goingup
cp "$root/packaging/goingup-bridge.go" cmd/goingup/main.go
cp "$root/packaging/goingup-lock-unix.go" cmd/goingup/lock_unix.go
cp "$root/packaging/goingup-lock-windows.go" cmd/goingup/lock_windows.go
font=$(fc-match -f '%{file}' 'DejaVu Sans Mono')
test -n "$font"
case "$font" in *DejaVuSansMono.ttf) ;; *) echo 'DejaVu Sans Mono font missing' >&2; exit 1;; esac
python3 "$root/packaging/goingup-font.py" "$font" cmd/goingup/glyphs.bin
gofmt -w cmd/goingup/main.go internal/ui/app.go internal/ui/input.go internal/ui/splash.go internal/term/input.go
go mod vendor
target=tower
if [[ "${AUDRUNE_TARGET_OS:-linux}" == windows ]]; then
  target=tower.exe
  export GOOS=windows GOARCH=amd64
fi
CGO_ENABLED=0 go build -mod=vendor -trimpath -buildvcs=false -ldflags="-s -w" -o "$out/$target" ./cmd/goingup
install -m644 LICENSE "$out/LICENSE"
# Record the upstream version and the full adapted source, including dependency licenses.
printf '%s\n' "$commit" > "$out/UPSTREAM-COMMIT"
cp "$root/packaging/goingup-font.py" "$root/packaging/patch-goingup.py" cmd/goingup/
for p in "$(go env GOROOT)/LICENSE" /usr/share/licenses/go/LICENSE /usr/share/doc/golang/copyright; do
  if test -s "$p"; then install -m644 "$p" "$out/GO-LICENSE"; break; fi
done
test -s "$out/GO-LICENSE" || { echo 'Go license missing' >&2; exit 1; }
for p in /usr/share/licenses/ttf-dejavu/LICENSE /usr/share/doc/fonts-dejavu-core/copyright /usr/share/licenses/dejavu-sans-mono-fonts/LICENSE /usr/share/licenses/dejavu-fonts-common/LICENSE /usr/share/licenses/dejavu-sans-mono-fonts/LICENSE.txt; do
  if test -s "$p"; then install -m644 "$p" "$out/FONT-LICENSE"; break; fi
done
test -s "$out/FONT-LICENSE" || { echo 'DejaVu license missing' >&2; exit 1; }
tar -czf "$out/tower-source.tar.gz" -C "$work/src" .
cat > "$out/THIRD-PARTY.txt" <<NOTICE
Terminal tower game: https://github.com/hmderdoc/sim-tower-terminal
Commit $commit, MIT. Includes upstream simulation attributed to Patrick Hulin
(tower-together; MIT). Go runtime and x/sys license notices are included.
The glyph masks are generated from DejaVu Sans Mono under its font license.
The original game executable, graphics, old bitmap fonts and sound are not used.
NOTICE
