#!/usr/bin/env bash
# Record and verify every packaged runtime file, rather than only testing executables.
set -euo pipefail
action=${1:?create or verify}
groups=(freedoom mayor choochoo onemoreturn goingup lootgoblin)
manifest=runtime-files.txt
case "$action" in
  create)
    source_root=$(realpath "${2:?source runtime root}")
    destination=$(realpath "${3:?staged runtime root}")
    (cd "$source_root"; for group in "${groups[@]}"; do
      test -d "$group"; find "$group" \( -type f -o -type l \) -print
    done | LC_ALL=C sort) > "$destination/$manifest"
    ;;
  verify)
    destination=$(realpath "${2:?runtime root}")
    ;;
  *) exit 2 ;;
esac
cd "$destination"
test -s "$manifest"
for group in "${groups[@]}"; do
  grep -q "^$group/" "$manifest" || { echo "Missing runtime group: $group" >&2; exit 1; }
done
count=0
while IFS= read -r file; do
  [[ -n "$file" && "$file" != /* && "$file" != ../* && "$file" != */../* && -f "$file" ]] || {
    echo "Missing runtime file: $file" >&2; exit 1;
  }
  count=$((count+1))
done < "$manifest"
echo "Verified $count bundled runtime files."
