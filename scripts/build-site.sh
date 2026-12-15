#!/usr/bin/env sh
# Builds the WASM bridges (both scalar `.wasm` and SIMD `.simd.wasm`) and
# copies them into site/pkg/ (gitignored).
# Usage: scripts/build-site.sh   (from anywhere in the repo)
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

bridges="simbiguity-circuits-wasm simbiguity-circuits-view-wasm simbiguity-render-wasm simbiguity-physics-wasm simbiguity-waves-wasm simbiguity-house-wasm simbiguity-audio-wasm simbiguity-thermal-wasm simbiguity-walk-wasm simbiguity-fluids-wasm simbiguity-chemistry-wasm simbiguity-colour-wasm simbiguity-moisture-wasm simbiguity-flocks-wasm simbiguity-terrain-wasm simbiguity-plants-wasm simbiguity-snow-wasm simbiguity-ciphers-wasm simbiguity-life-wasm simbiguity-bioelectric-wasm simbiguity-hemodynamics-wasm simbiguity-signals-wasm simbiguity-neurons-wasm simbiguity-perception-wasm simbiguity-rhythms-wasm simbiguity-learn-wasm simbiguity-turbid-wasm simbiguity-wind-wasm simbiguity-optics-wasm simbiguity-rivers-wasm simbiguity-weather-wasm simbiguity-sky-wasm simbiguity-locomotion-wasm simbiguity-lightning-wasm simbiguity-aeolian-wasm simbiguity-lava-wasm simbiguity-morphogenesis-wasm simbiguity-stigmergy-wasm simbiguity-wildfire-wasm simbiguity-epidemics-wasm simbiguity-quakes-wasm simbiguity-glaciers-wasm simbiguity-aurora-wasm simbiguity-avalanche-wasm simbiguity-surf-wasm"

# Respect CARGO_TARGET_DIR / .cargo/config instead of assuming ./target.
target_dir="$(cargo metadata --format-version 1 --no-deps \
  | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
scalar_target="$target_dir/wasm-scalar"
simd_target="$target_dir/wasm-simd"

mkdir -p site/pkg

for crate in $bridges; do
  RUSTFLAGS="-C target-feature=-simd128" CARGO_TARGET_DIR="$scalar_target" \
    cargo build -p "$crate" --target wasm32-unknown-unknown --release
  RUSTFLAGS="-C target-feature=+simd128" CARGO_TARGET_DIR="$simd_target" \
    cargo build -p "$crate" --target wasm32-unknown-unknown --release
done

for crate in $bridges; do
  stem="$(echo "$crate" | tr - _)"
  scalar_file="${stem}.wasm"
  simd_file="${stem}.simd.wasm"
  cp "$scalar_target/wasm32-unknown-unknown/release/$scalar_file" "site/pkg/$scalar_file"
  cp "$simd_target/wasm32-unknown-unknown/release/$scalar_file" "site/pkg/$simd_file"
  echo "site/pkg/$scalar_file: $(wc -c < "site/pkg/$scalar_file") bytes"
  echo "site/pkg/$simd_file: $(wc -c < "site/pkg/$simd_file") bytes"
done

scripts/check-budgets.sh site/pkg-budget site/pkg
