#!/usr/bin/env sh
# Packages the browser API for a release: every bridge's .wasm on its own,
# plus one zip laid out the way the modules expect (pkg/, js/, docs/,
# examples/). Run scripts/build-site.sh first so site/pkg/ is fresh.
# Usage: scripts/package-release.sh <tag>      (writes into dist/)
set -eu
export LC_ALL=C

write_versions_json() {
  dest="$1"
  {
    printf '[\n'
    first=1
    for rec in api/browser-abi/*.txt; do
      [ -f "$rec" ] || { echo "missing api/browser-abi/*.txt records" >&2; exit 1; }
      engine="$(basename "$rec" .txt)"
      abi_version="$(awk -F'=' 'NR==1 { gsub(/[[:space:]]/, "", $2); print $2 }' "$rec")"
      case "$abi_version" in
        ''|*[!0-9]*)
          echo "invalid abi_version in $rec: '$abi_version'" >&2
          exit 1
          ;;
      esac
      if [ "$first" -eq 0 ]; then
        printf ',\n'
      fi
      first=0
      printf '  {\n    "engine": "%s",\n    "wasm": "simbiguity_%s_wasm.wasm",\n    "abiVersion": %s\n  }' \
        "$engine" "$engine" "$abi_version"
    done
    printf '\n]\n'
  } > "$dest"
}

tag="${1:?usage: scripts/package-release.sh <tag>}"
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

name="simbiguity-browser-$tag"
out="dist/$name"
rm -rf "dist"
mkdir -p "$out/pkg" "$out/docs" "$out/examples"

cp site/pkg/*.wasm "$out/pkg/"
cp site/pkg/*.wasm dist/
# The modules import each other and the executor fetches its shaders by
# relative path, so js/ keeps its layout.
cp -R site/js "$out/js"
cp site/docs/browser-api.md "$out/docs/"
cp -R site/examples/box-drop "$out/examples/box-drop"
# Tests stay behind across the whole staged tree (js/, examples/, etc.).
find "$out" -name '*.test.js' -delete

# Emit browser-api-versions.json from committed api/browser-abi/*.txt records
# into both the zip and dist/ (uploaded beside the standalone .wasm files).
versions_json="dist/browser-api-versions.json"
write_versions_json "$versions_json"
cp "$versions_json" "$out/browser-api-versions.json"

(cd dist && zip -qr "$name.zip" "$name")
rm -rf "$out"
ls -l dist
