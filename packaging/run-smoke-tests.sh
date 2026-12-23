#!/usr/bin/env bash
# Exercise regular-user startup, even inside root-owned CI containers.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
binary=$(realpath "${1:?Audrune executable required}")
shift
if [[ $# == 0 ]]; then
    set -- freedoom mayor choochoo onemoreturn goingup lootgoblin
fi
runner=()
if [[ $EUID == 0 ]]; then
    # Minimal CI containers do not necessarily have the X11 socket directory.
    # Xvfb refuses to create it as a non-root user. Match the normal desktop setup.
    install -d -o root -g root -m 1777 /tmp/.X11-unix
    runner=(setpriv --reuid "$(id -u nobody)" --regid "$(id -g nobody)" --clear-groups)
fi
for game in "$@"; do
    "${runner[@]}" python3 -B "$root/packaging/test-$game.py" "$binary"
done
