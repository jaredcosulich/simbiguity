#!/usr/bin/env sh
# Packages the browser API for a release: every bridge's .wasm on its own,
# plus one zip laid out the way the modules expect (pkg/, js/, docs/,
# examples/). Run scripts/build-site.sh first so site/pkg/ is fresh.
# Usage: scripts/package-release.sh <tag>      (writes into dist/)
set -eu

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
# relative path, so js/ keeps its layout. Tests stay behind.
cp -R site/js "$out/js"
find "$out/js" -name '*.test.js' -delete
cp site/docs/browser-api.md "$out/docs/"
cp -R site/examples/box-drop "$out/examples/box-drop"

(cd dist && zip -qr "$name.zip" "$name")
rm -rf "$out"
ls -l dist
