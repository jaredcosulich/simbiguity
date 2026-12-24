#!/usr/bin/env sh
# Builds the WASM bridges (both scalar `.wasm` and SIMD `.simd.wasm`) and
# copies them into site/pkg/ (gitignored).
#
# Uses `cargo rustc --lib --crate-type cdylib` so `[profile.release] lto = true`
# actually runs on bridges that declare `crate-type = ["cdylib", "rlib"]` for
# native tests (`cargo build` silently skips LTO whenever `rlib` is present).
# Dirty bridges are selected via a content-hashed dependency-graph cache and
# compiled in parallel across bounded scalar/SIMD target-directory shards.
#
# Usage:
#   scripts/build-site.sh                      (incremental parallel build & budget/LTO checks)
#   scripts/build-site.sh --force              (bypass incremental cache and rebuild every bridge)
#   scripts/build-site.sh --if-missing         (exit 0 if site/pkg/ already has all bridges; else build)
#   scripts/build-site.sh --ensure             (alias for --if-missing)
#   scripts/build-site.sh --check-lto [dir]    (verify shipped WASM artifacts are stripped and LTO kept -O3 SIMD)
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

bridges="$(for d in crates/*-wasm/Cargo.toml; do d=${d%/Cargo.toml}; basename $d; done)"
MT_BRIDGES=""
for _mt_candidate in simbiguity-fluids-wasm; do
  for _b in $bridges; do
    if [ "$_b" = "$_mt_candidate" ]; then
      MT_BRIDGES="${MT_BRIDGES:+$MT_BRIDGES }$_mt_candidate"
      break
    fi
  done
done

crate_to_stem() {
  cts_rest="$1"
  cts_out=""
  while :; do
    case "$cts_rest" in
      *-*)
        cts_out="${cts_out}${cts_rest%%-*}_"
        cts_rest="${cts_rest#*-}"
        ;;
      *)
        cts_out="${cts_out}${cts_rest}"
        break
        ;;
    esac
  done
}

all_site_artifacts_present() {
  asap_pkg_dir="$1"
  asap_bridges="$2"
  asap_count=0
  for asap_crate in $asap_bridges; do
    crate_to_stem "$asap_crate"
    if [ ! -s "${asap_pkg_dir}/${cts_out}.wasm" ] || [ ! -s "${asap_pkg_dir}/${cts_out}.simd.wasm" ]; then
      return 1
    fi
    asap_count=$((asap_count + 1))
  done
  for asap_mt_crate in $MT_BRIDGES; do
    crate_to_stem "$asap_mt_crate"
    if [ ! -s "${asap_pkg_dir}/${cts_out}.mt.wasm" ]; then
      return 1
    fi
  done
  [ "$asap_count" -gt 0 ]
}

detect_cpu_count() {
  if command -v nproc >/dev/null 2>&1; then
    nproc 2>/dev/null || echo 2
  elif command -v getconf >/dev/null 2>&1; then
    getconf _NPROCESSORS_ONLN 2>/dev/null || echo 2
  elif command -v sysctl >/dev/null 2>&1; then
    sysctl -n hw.ncpu 2>/dev/null || echo 2
  else
    echo 2
  fi
}

compute_shard_count() {
  csc_cpus="$1"
  if [ -n "${BUILD_SITE_SHARDS:-}" ]; then
    case "$BUILD_SITE_SHARDS" in
      ''|*[!0-9]*)
        echo "ERROR: BUILD_SITE_SHARDS must be a positive integer (got '$BUILD_SITE_SHARDS')" >&2
        exit 2
        ;;
    esac
    if [ "$BUILD_SITE_SHARDS" -lt 1 ]; then
      echo 1
    elif [ "$BUILD_SITE_SHARDS" -gt 8 ]; then
      echo 8
    else
      echo "$BUILD_SITE_SHARDS"
    fi
    return 0
  fi
  if [ "$csc_cpus" -ge 8 ]; then
    echo 4
  elif [ "$csc_cpus" -ge 4 ]; then
    echo 2
  else
    echo 1
  fi
}

shard_dir_for() {
  sdf_base="$1"
  sdf_idx="$2"
  if [ "$sdf_idx" -eq 0 ]; then
    printf '%s\n' "$sdf_base"
  else
    printf '%s-s%s\n' "$sdf_base" "$sdf_idx"
  fi
}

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
    crate_to_stem "$cbs_crate"
    cbs_stem="$cts_out"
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

# 3. Verify every opted-in multithreaded bridge `.mt.wasm` is stripped, imports
#    shared memory, exports `wasi_thread_start`, and preserves SIMD ops.
check_mt_bridges() {
  cmb_objdump="$1"
  cmb_pkg_dir="$2"
  cmb_bridges="$3"
  for cmb_crate in $MT_BRIDGES; do
    cmb_matched=0
    for _b in $cmb_bridges; do
      if [ "$_b" = "$cmb_crate" ]; then
        cmb_matched=1
        break
      fi
    done
    [ "$cmb_matched" -eq 1 ] || continue
    crate_to_stem "$cmb_crate"
    cmb_file="${cmb_pkg_dir}/${cts_out}.mt.wasm"
    if [ ! -f "$cmb_file" ]; then
      echo "ERROR: missing multithreaded WASM artifact $cmb_file" >&2
      exit 1
    fi
    if "$cmb_objdump" -h "$cmb_file" | awk '$2 == "name" { found = 1 } END { exit !found }'; then
      echo "ERROR: $cmb_file contains an unstripped custom 'name' section" >&2
      exit 1
    fi
    if ! "$cmb_objdump" -d "$cmb_file" | grep -q 'memory\.atomic\.'; then
      echo "ERROR: $cmb_file contains no WebAssembly atomic instructions (expected wasm32-wasip1-threads build)" >&2
      exit 1
    fi
    if command -v node >/dev/null 2>&1; then
      node -e '
        const fs = require("fs");
        const mod = new WebAssembly.Module(fs.readFileSync(process.argv[1]));
        const imps = WebAssembly.Module.imports(mod);
        const exps = WebAssembly.Module.exports(mod);
        const hasMem = imps.some((i) => i.module === "env" && i.name === "memory" && i.kind === "memory");
        const hasSpawn = imps.some((i) => i.module === "wasi" && i.name === "thread-spawn" && i.kind === "function");
        const hasStart = exps.some((e) => e.name === "wasi_thread_start" && e.kind === "function");
        if (!hasMem || !hasSpawn || !hasStart) {
          console.error(`ERROR: ${process.argv[1]} missing threads contract (shared env.memory=${hasMem}, wasi.thread-spawn=${hasSpawn}, wasi_thread_start=${hasStart})`);
          process.exit(1);
        }
      ' "$cmb_file"
    fi
  done
}

build_mt_bridges() {
  bmb_target="$1"
  bmb_pkg_dir="$2"
  bmb_dirty="$3"
  bmb_force="$4"
  bmb_rustflags="${outer_rustflags:+$outer_rustflags }-C target-feature=+simd128 -C link-arg=--max-memory=1073741824"
  for bmb_crate in $MT_BRIDGES; do
    crate_to_stem "$bmb_crate"
    bmb_stem="$cts_out"
    bmb_out="${bmb_pkg_dir}/${bmb_stem}.mt.wasm"
    bmb_need=0
    if [ "$bmb_force" -eq 1 ] || [ ! -s "$bmb_out" ]; then
      bmb_need=1
    else
      for _b in $bmb_dirty; do
        if [ "$_b" = "$bmb_crate" ]; then
          bmb_need=1
          break
        fi
      done
    fi
    if [ "$bmb_need" -eq 1 ]; then
      RUSTFLAGS="$bmb_rustflags" CARGO_TARGET_DIR="$bmb_target" \
        cargo rustc -p "$bmb_crate" --target wasm32-wasip1-threads --release \
        --lib --crate-type cdylib
      cp "$bmb_target/wasm32-wasip1-threads/release/${bmb_stem}.wasm" "${bmb_out}.tmp.$$"
      mv "${bmb_out}.tmp.$$" "$bmb_out"
      echo "$bmb_out: $(wc -c < "$bmb_out") bytes"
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
  check_mt_bridges "$cl_objdump" "$cl_pkg_dir" "$cl_bridges"
  echo "LTO check passed: all shipped bridges stripped and opt-level = 3 SIMD floors met."
}

plan_incremental_build() {
  python3 "$root/scripts/build-site-cache.py" plan "$1" "$2" "$3" "$4"
}

record_built_stamps() {
  if [ ! -s "$2" ]; then
    return 0
  fi
  mkdir -p "$1"
  python3 "$root/scripts/build-site-cache.py" record "$1" "$2"
}

build_variant_shard() {
  bv_features="$1"
  bv_target="$2"
  bv_crates="$3"
  bv_jobs="$4"
  bv_rustflags="${outer_rustflags:+$outer_rustflags }-C target-feature=$bv_features"
  for bv_crate in $bv_crates; do
    RUSTFLAGS="$bv_rustflags" CARGO_TARGET_DIR="$bv_target" \
      cargo rustc -j "$bv_jobs" -p "$bv_crate" --target wasm32-unknown-unknown --release \
      --lib --crate-type cdylib
  done
}

copy_shard_artifacts() {
  csa_scalar_target="$1"
  csa_simd_target="$2"
  csa_pkg_dir="$3"
  csa_crates="$4"
  for csa_crate in $csa_crates; do
    crate_to_stem "$csa_crate"
    csa_stem="$cts_out"
    csa_scalar_file="${csa_stem}.wasm"
    csa_simd_file="${csa_stem}.simd.wasm"
    cp "$csa_scalar_target/wasm32-unknown-unknown/release/$csa_scalar_file" "$csa_pkg_dir/$csa_scalar_file.tmp.$$"
    mv "$csa_pkg_dir/$csa_scalar_file.tmp.$$" "$csa_pkg_dir/$csa_scalar_file"
    cp "$csa_simd_target/wasm32-unknown-unknown/release/$csa_scalar_file" "$csa_pkg_dir/$csa_simd_file.tmp.$$"
    mv "$csa_pkg_dir/$csa_simd_file.tmp.$$" "$csa_pkg_dir/$csa_simd_file"
    echo "$csa_pkg_dir/$csa_scalar_file: $(wc -c < "$csa_pkg_dir/$csa_scalar_file") bytes"
    echo "$csa_pkg_dir/$csa_simd_file: $(wc -c < "$csa_pkg_dir/$csa_simd_file") bytes"
  done
}

assign_dirty_shards() {
  ads_work_dir="$1"
  ads_all="$2"
  ads_dirty="$3"
  ads_shards="$4"
  ads_idx=0
  for ads_crate in $ads_all; do
    case " $ads_dirty " in
      *" $ads_crate "*)
        ads_s=$((ads_idx % ads_shards))
        printf '%s\n' "$ads_crate" >> "$ads_work_dir/shard-$ads_s"
        ;;
    esac
    ads_idx=$((ads_idx + 1))
  done

  active_shards=0
  ads_s=0
  while [ "$ads_s" -lt "$ads_shards" ]; do
    if [ -s "$ads_work_dir/shard-$ads_s" ]; then
      active_shards=$((active_shards + 1))
    fi
    ads_s=$((ads_s + 1))
  done
}

run_parallel_shard_builds() {
  rps_work_dir="$1"
  rps_scalar_target="$2"
  rps_simd_target="$3"
  rps_shards="$4"
  rps_jobs="$5"

  rps_pids=""
  rps_s=0
  while [ "$rps_s" -lt "$rps_shards" ]; do
    if [ -s "$rps_work_dir/shard-$rps_s" ]; then
      rps_crates="$(tr '\n' ' ' < "$rps_work_dir/shard-$rps_s")"
      rps_scalar_dir="$(shard_dir_for "$rps_scalar_target" "$rps_s")"
      rps_simd_dir="$(shard_dir_for "$rps_simd_target" "$rps_s")"
      build_variant_shard "-simd128" "$rps_scalar_dir" "$rps_crates" "$rps_jobs" &
      rps_pids="$rps_pids $!"
      build_variant_shard "+simd128" "$rps_simd_dir" "$rps_crates" "$rps_jobs" &
      rps_pids="$rps_pids $!"
    fi
    rps_s=$((rps_s + 1))
  done

  rps_failed=0
  for rps_wp in $rps_pids; do
    wait "$rps_wp" || rps_failed=1
  done
  if [ "$rps_failed" -ne 0 ]; then
    exit 1
  fi

  rps_s=0
  while [ "$rps_s" -lt "$rps_shards" ]; do
    if [ -s "$rps_work_dir/shard-$rps_s" ]; then
      rps_crates="$(tr '\n' ' ' < "$rps_work_dir/shard-$rps_s")"
      rps_scalar_dir="$(shard_dir_for "$rps_scalar_target" "$rps_s")"
      rps_simd_dir="$(shard_dir_for "$rps_simd_target" "$rps_s")"
      copy_shard_artifacts "$rps_scalar_dir" "$rps_simd_dir" "site/pkg" "$rps_crates"
    fi
    rps_s=$((rps_s + 1))
  done
}

export_budget_cache_env() {
  if [ "$use_cache" -eq 1 ] && [ -n "$xtask_bench_hash" ]; then
    CHECK_BUDGETS_CACHE_DIR="$cache_dir"
    CHECK_BUDGETS_BENCH_HASH="$xtask_bench_hash"
    CHECK_BUDGETS_REALISM_HASH="$xtask_realism_hash"
    if [ "$force_build" -eq 1 ] || [ -n "${CI:-}" ]; then
      CHECK_BUDGETS_FORCE=1
    else
      CHECK_BUDGETS_FORCE=0
    fi
    export CHECK_BUDGETS_CACHE_DIR CHECK_BUDGETS_BENCH_HASH CHECK_BUDGETS_REALISM_HASH CHECK_BUDGETS_FORCE
  fi
}

force_build=0
if_missing=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --check-lto)
      check_lto_artifacts 1 "${2:-site/pkg}"
      exit 0
      ;;
    --if-missing|--ensure)
      if_missing=1
      shift
      ;;
    --force)
      force_build=1
      shift
      ;;
    *)
      echo "Usage: scripts/build-site.sh [--force] [--if-missing|--ensure] [--check-lto [dir]]" >&2
      exit 2
      ;;
  esac
done

if [ "$if_missing" -eq 1 ] && [ "$force_build" -eq 0 ]; then
  if all_site_artifacts_present "site/pkg" "$bridges"; then
    echo "site/pkg/ already populated; skipping build (--if-missing)."
    exit 0
  fi
fi

work_dir="$(mktemp -d "${TMPDIR:-/tmp}/simbiguity-build-site.XXXXXX")"
cleanup_work_dir() {
  rm -rf "$work_dir"
}
trap cleanup_work_dir EXIT

outer_rustflags="${RUSTFLAGS:-}"
mkdir -p site/pkg

use_cache=0
dirty_bridges="$bridges"
dirty_count=0
total_count=0
xtask_bench_hash=""
xtask_realism_hash=""
pending_hashes="$work_dir/pending-hashes.tsv"

if command -v python3 >/dev/null 2>&1; then
  use_cache=1
  plan_file="$work_dir/plan.txt"
  plan_incremental_build "$plan_file" "$pending_hashes" "$force_build" "$bridges"
  {
    IFS= read -r target_dir
    IFS= read -r dirty_bridges
    IFS= read -r dirty_count
    IFS= read -r total_count
    IFS= read -r xtask_bench_hash
    IFS= read -r xtask_realism_hash
  } < "$plan_file"
else
  # Respect CARGO_TARGET_DIR / .cargo/config instead of assuming ./target.
  target_dir="$(cargo metadata --format-version 1 --no-deps \
    | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
fi

scalar_target="$target_dir/wasm-scalar"
simd_target="$target_dir/wasm-simd"
mt_target="$target_dir/wasm-mt"
cache_dir="$target_dir/build-site-cache"

if [ -z "$dirty_bridges" ]; then
  echo "All $total_count WASM bridges up to date; skipping cargo rustc."
else
  cpus="$(detect_cpu_count)"
  shards_per_variant="$(compute_shard_count "$cpus")"
  assign_dirty_shards "$work_dir" "$bridges" "$dirty_bridges" "$shards_per_variant"

  worker_jobs=$((cpus / (active_shards * 2)))
  if [ "$worker_jobs" -lt 1 ]; then
    worker_jobs=1
  fi

  run_parallel_shard_builds "$work_dir" "$scalar_target" "$simd_target" "$shards_per_variant" "$worker_jobs"

  if [ "$use_cache" -eq 1 ]; then
    record_built_stamps "$cache_dir" "$pending_hashes"
  fi
fi

build_mt_bridges "$mt_target" "site/pkg" "$dirty_bridges" "$force_build"

export_budget_cache_env
scripts/check-budgets.sh site/pkg-budget site/pkg
check_lto_artifacts 0 "site/pkg"
