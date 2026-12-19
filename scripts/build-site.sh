#!/usr/bin/env sh
# Builds the WASM bridges (both scalar `.wasm` and SIMD `.simd.wasm`) and
# copies them into site/pkg/ (gitignored).
#
# Uses `cargo rustc --lib --crate-type cdylib` so `[profile.release] lto = true`
# actually runs on bridges that declare `crate-type = ["cdylib", "rlib"]` for
# native tests (`cargo build` silently skips LTO whenever `rlib` is present).
# Scalar and SIMD passes run in parallel in separate target directories.
#
# Usage:
#   scripts/build-site.sh                      (build all scalar + SIMD bridges & check budgets)
#   scripts/build-site.sh --check-lto [dir]    (verify shipped WASM artifacts are stripped and LTO kept -O3 SIMD)
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

bridges="$(for d in crates/*-wasm/Cargo.toml; do d=${d%/Cargo.toml}; basename $d; done)"

find_llvm_objdump() {
  if [ -n "${LLVM_OBJDUMP:-}" ] && [ -x "$LLVM_OBJDUMP" ]; then
    printf '%s\n' "$LLVM_OBJDUMP"
    return 0
  fi
  fo_sysroot="$(rustc --print sysroot 2>/dev/null || true)"
  fo_host="$(rustc -vV 2>/dev/null | sed -n 's/^host: //p')"
  fo_bin="$fo_sysroot/lib/rustlib/$fo_host/bin/llvm-objdump"
  if [ -n "$fo_sysroot" ] && [ -n "$fo_host" ] && [ -x "$fo_bin" ]; then
    printf '%s\n' "$fo_bin"
    return 0
  fi
  if command -v llvm-objdump >/dev/null 2>&1; then
    command -v llvm-objdump
    return 0
  fi
  return 1
}

# 1. Verify every shipped WASM bridge is stripped (no custom `name` section).
#    Cargo downgrades `[profile.release.package.<crate>]` without `strip = true`
#    from `-C strip=symbols` to `-C strip=debuginfo`, leaving ~88 KB of names.
check_bridges_stripped() {
  cbs_objdump="$1"
  cbs_pkg_dir="$2"
  cbs_bridges="$3"
  for cbs_crate in $cbs_bridges; do
    cbs_stem="$(echo "$cbs_crate" | tr - _)"
    for cbs_file in "${cbs_pkg_dir}/${cbs_stem}.wasm" "${cbs_pkg_dir}/${cbs_stem}.simd.wasm"; do
      if [ ! -f "$cbs_file" ]; then
        echo "ERROR: missing WASM artifact $cbs_file" >&2
        exit 1
      fi
      if "$cbs_objdump" -h "$cbs_file" | awk '$2 == "name" { found = 1 } END { exit !found }'; then
        echo "ERROR: $cbs_file contains an unstripped custom 'name' section (add strip = true to its Cargo.toml profile override)" >&2
        exit 1
      fi
    done
  done
}

# 2. Verify Fat LTO preserved -O3 auto-vectorisation in the opt-level = 3 hot
#    bridges (under -Oz Fat LTO, waves drops to ~382 ops and fluids to ~1395).
check_hot_bridge_simd_floors() {
  chf_objdump="$1"
  chf_pkg_dir="$2"
  chf_bridges="$3"
  for chf_spec in \
    simbiguity_waves_wasm.simd.wasm:1000 \
    simbiguity_fluids_wasm.simd.wasm:2500 \
    simbiguity_surf_wasm.simd.wasm:1200 \
    simbiguity_ice_wasm.simd.wasm:1000 \
    simbiguity_avalanche_wasm.simd.wasm:900 \
    simbiguity_rivers_wasm.simd.wasm:1000 \
    simbiguity_lava_wasm.simd.wasm:800
  do
    chf_artifact="${chf_spec%%:*}"
    chf_min="${chf_spec##*:}"
    chf_crate="$(printf '%s' "${chf_artifact%.simd.wasm}" | tr _ -)"
    case " $chf_bridges " in
      *" $chf_crate "*) ;;
      *) continue ;;
    esac
    chf_file="${chf_pkg_dir}/${chf_artifact}"
    if [ ! -f "$chf_file" ]; then
      echo "ERROR: missing WASM artifact $chf_file" >&2
      exit 1
    fi
    chf_ops="$("$chf_objdump" -d "$chf_file" | grep -cE '\b(f32x4|f64x2|i32x4|v128)\.' || true)"
    if [ "$chf_ops" -lt "$chf_min" ]; then
      echo "ERROR: $chf_file has only $chf_ops SIMD instructions (expected >= $chf_min; did Fat LTO downgrade opt-level = 3?)" >&2
      exit 1
    fi
  done
}

check_lto_artifacts() {
  cl_require="$1"
  cl_pkg_dir="${2:-site/pkg}"
  cl_bridges="${CHECK_LTO_BRIDGES:-$bridges}"
  cl_objdump="$(find_llvm_objdump || true)"
  if [ -z "$cl_objdump" ]; then
    if [ "$cl_require" -eq 1 ]; then
      echo "ERROR: llvm-objdump not found; install rustup component llvm-tools" >&2
      exit 1
    fi
    return 0
  fi

  check_bridges_stripped "$cl_objdump" "$cl_pkg_dir" "$cl_bridges"
  check_hot_bridge_simd_floors "$cl_objdump" "$cl_pkg_dir" "$cl_bridges"
  echo "LTO check passed: all shipped bridges stripped and opt-level = 3 SIMD floors met."
}

if [ "${1:-}" = "--check-lto" ]; then
  check_lto_artifacts 1 "${2:-site/pkg}"
  exit 0
fi

# Respect CARGO_TARGET_DIR / .cargo/config instead of assuming ./target.
target_dir="$(cargo metadata --format-version 1 --no-deps \
  | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
scalar_target="$target_dir/wasm-scalar"
simd_target="$target_dir/wasm-simd"

mkdir -p site/pkg

build_variant() {
  bv_features="$1"
  bv_target="$2"
  for bv_crate in $bridges; do
    RUSTFLAGS="-C target-feature=$bv_features" CARGO_TARGET_DIR="$bv_target" \
      cargo rustc -p "$bv_crate" --target wasm32-unknown-unknown --release \
      --lib --crate-type cdylib
  done
}

copy_built_artifacts() {
  cba_scalar_target="$1"
  cba_simd_target="$2"
  cba_pkg_dir="$3"
  for cba_crate in $bridges; do
    cba_stem="$(echo "$cba_crate" | tr - _)"
    cba_scalar_file="${cba_stem}.wasm"
    cba_simd_file="${cba_stem}.simd.wasm"
    cp "$cba_scalar_target/wasm32-unknown-unknown/release/$cba_scalar_file" "$cba_pkg_dir/$cba_scalar_file"
    cp "$cba_simd_target/wasm32-unknown-unknown/release/$cba_scalar_file" "$cba_pkg_dir/$cba_simd_file"
    echo "$cba_pkg_dir/$cba_scalar_file: $(wc -c < "$cba_pkg_dir/$cba_scalar_file") bytes"
    echo "$cba_pkg_dir/$cba_simd_file: $(wc -c < "$cba_pkg_dir/$cba_simd_file") bytes"
  done
}

build_variant "-simd128" "$scalar_target" &
scalar_pid=$!
build_variant "+simd128" "$simd_target" &
simd_pid=$!

scalar_rc=0
simd_rc=0
wait "$scalar_pid" || scalar_rc=$?
wait "$simd_pid" || simd_rc=$?
if [ "$scalar_rc" -ne 0 ] || [ "$simd_rc" -ne 0 ]; then
  exit 1
fi

copy_built_artifacts "$scalar_target" "$simd_target" "site/pkg"

scripts/check-budgets.sh site/pkg-budget site/pkg
check_lto_artifacts 0 "site/pkg"
