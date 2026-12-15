#!/usr/bin/env sh
# Packages a target's native C libraries, checked-in headers, linking notes,
# native API docs, and C example into a per-platform release zip:
#
#   dist/simbiguity-native-<tag>-<triple>.zip
#
# Run scripts/build-native.sh --target <triple> first so dist/native/<triple>/
# is populated.
# Usage: scripts/package-native.sh <tag> <triple>
set -eu

tag="${1:?usage: scripts/package-native.sh <tag> <triple>}"
triple="${2:?usage: scripts/package-native.sh <tag> <triple>}"

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

src="dist/native/$triple"
if [ ! -d "$src/lib" ] || [ ! -d "$src/include" ]; then
  echo "package-native.sh: missing $src/lib or $src/include — run scripts/build-native.sh --target $triple first" >&2
  exit 1
fi

name="simbiguity-native-$tag-$triple"
stage="dist/$name"
archive="dist/$name.zip"

rm -rf "$stage" "$archive"
mkdir -p "$stage/docs" "$stage/examples"

cp -R "$src/lib" "$stage/lib"
cp -R "$src/include" "$stage/include"
cp "$src/LINKING.txt" "$stage/LINKING.txt"
cp site/docs/native-api.md "$stage/docs/native-api.md"
cp -R site/examples/native-c "$stage/examples/native-c"

if command -v zip >/dev/null 2>&1; then
  (cd dist && zip -qr "$name.zip" "$name")
elif command -v python3 >/dev/null 2>&1; then
  (cd dist && python3 -m zipfile -c "$name.zip" "$name")
elif command -v powershell.exe >/dev/null 2>&1; then
  powershell.exe -NoProfile -Command "Compress-Archive -Path 'dist\\$name' -DestinationPath 'dist\\$name.zip' -Force"
else
  echo "package-native.sh: need zip, python3, or powershell.exe to create $archive" >&2
  exit 1
fi

rm -rf "$stage"
ls -l "$archive"
