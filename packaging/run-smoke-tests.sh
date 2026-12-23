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
    runner=(setpriv --reuid "$(id -u nobody)" --regid "$(id -g nobody)" --clear-groups)
fi
for game in "$@"; do
    "${runner[@]}" python3 "$root/packaging/test-$game.py" "$binary"
done
