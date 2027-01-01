#!/bin/sh
# Run workspace coverage and export LCOV with crate unit-test binaries ordered
# ahead of integration tests and aggregator binaries (`xtask`, `cli`).
#
# Why this exists: integration tests (`native_abi`, `bridge_coverage`, …) and
# `xtask` link `simbiguity-*-wasm` crates as rlibs, and linker `--gc-sections`
# strips uncalled `#[no_mangle] extern "C"` exports from those binaries while
# leaving zero-hit `.llvm_covmap` records behind. When `cargo llvm-cov
# --workspace --lcov` passes those binaries ahead of the crate unit-test
# binaries, `llvm-cov export` keeps the dead zero-hit records and reports 0
# hits for ~130+ already-tested C-ABI functions. Ordering:
#   1. `simbiguity_*` crate unit-test binaries (newest mtime first)
#   2. other test binaries (integration tests, repo-rules, …; newest first)
#   3. `xtask` / `cli` aggregator binaries (newest first)
# preserves every live execution counter from the owning crate's unit tests.
#
# Usage:
#   sh scripts/coverage-workspace.sh               # run tests + export LCOV
#   sh scripts/coverage-workspace.sh -p <pkg> ...  # narrowed coverage run + export LCOV
#   sh scripts/coverage-workspace.sh --export-only # re-export from profraw/profdata
#   sh scripts/coverage-workspace.sh -p <crate>    # run scoped crate coverage + export LCOV
set -eu

export_only=0
if [ "${1:-}" = "--export-only" ]; then
  export_only=1
fi

workspace_root=$(pwd)
llvm_target_dir="$workspace_root/target/llvm-cov-target"
deps_dir="$llvm_target_dir/debug/deps"
profdata="$llvm_target_dir/workspace.profdata"
lcov_dir="$workspace_root/target/llvm-cov"
lcov_out="$lcov_dir/lcov.info"

host_triple=$(rustc -vV | awk '/^host:/ { print $2 }')
sysroot=$(rustc --print sysroot)
llvm_bin="$sysroot/lib/rustlib/$host_triple/bin"

if [ -x "$llvm_bin/llvm-cov" ]; then
  LLVM_COV="$llvm_bin/llvm-cov"
else
  LLVM_COV=$(command -v llvm-cov)
fi

if [ -x "$llvm_bin/llvm-profdata" ]; then
  LLVM_PROFDATA="$llvm_bin/llvm-profdata"
else
  LLVM_PROFDATA=$(command -v llvm-profdata)
fi

rc=0
export_paths=""
if [ "$export_only" -eq 0 ]; then
  if [ "$#" -gt 0 ]; then
    cargo llvm-cov "$@" --no-fail-fast --no-report || rc=$?
    prev=""
    for arg in "$@"; do
      if [ "$prev" = "-p" ] || [ "$prev" = "--package" ]; then
        if [ -d "$workspace_root/crates/$arg" ]; then
          export_paths="$export_paths $workspace_root/crates/$arg"
        elif [ -d "$workspace_root/$arg" ]; then
          export_paths="$export_paths $workspace_root/$arg"
        fi
      fi
      prev="$arg"
    done
  else
    cargo llvm-cov --workspace --no-fail-fast --no-report || rc=$?
  fi
fi

mkdir -p "$lcov_dir"

profraw_list=$(mktemp)
obj_tier1=$(mktemp)
obj_tier2=$(mktemp)
obj_tier3=$(mktemp)
trap 'rm -f "$profraw_list" "$obj_tier1" "$obj_tier2" "$obj_tier3"' EXIT

find "$llvm_target_dir" -maxdepth 1 -type f -name '*.profraw' > "$profraw_list"
if [ -s "$profraw_list" ]; then
  "$LLVM_PROFDATA" merge -sparse -f "$profraw_list" -o "$profdata"
fi

if [ ! -f "$profdata" ]; then
  echo "coverage-workspace.sh: missing $profdata" >&2
  exit 1
fi

# Discover instrumented executable binaries sorted newest-mtime-first so a
# freshly rebuilt test binary always precedes any stale hash left in deps/.
find "$deps_dir" -maxdepth 1 -type f -perm -111 -printf '%T@ %p\n' \
  | LC_ALL=C sort -rn \
  | cut -d' ' -f2- \
  | while IFS= read -r bin; do
      base=$(basename "$bin")
      case "$base" in
        *.so|*.dylib|*.dll|*.d|*.rlib|*.rmeta|*.a|build-script-*|build_script_*)
          continue
          ;;
        xtask-*|xtask|cli-*|cli|simbiguity-cli-*|simbiguity-cli)
          printf '%s\n' "$bin" >> "$obj_tier3"
          ;;
        simbiguity_*)
          printf '%s\n' "$bin" >> "$obj_tier1"
          ;;
        *)
          printf '%s\n' "$bin" >> "$obj_tier2"
          ;;
      esac
    done

set --
first=1
for list_file in "$obj_tier1" "$obj_tier2" "$obj_tier3"; do
  while IFS= read -r bin; do
    [ -n "$bin" ] || continue
    if [ "$first" -eq 1 ]; then
      set -- "$bin"
      first=0
    else
      set -- "$@" -object "$bin"
    fi
  done < "$list_file"
done

if [ "$first" -eq 1 ]; then
  echo "coverage-workspace.sh: no instrumented binaries found in $deps_dir" >&2
  exit 1
fi

if [ -n "$export_paths" ]; then
  # shellcheck disable=SC2086
  "$LLVM_COV" export \
    -format=lcov \
    --instr-profile="$profdata" \
    --ignore-filename-regex='(/\.cargo/(registry|git)/|/rustc/|/target/)' \
    "$@" \
    -- $export_paths > "$lcov_out.tmp"
else
  "$LLVM_COV" export \
    -format=lcov \
    --instr-profile="$profdata" \
    --ignore-filename-regex='(/\.cargo/(registry|git)/|/rustc/|/target/)' \
    "$@" \
    -- "$workspace_root" > "$lcov_out.tmp"
fi

mv "$lcov_out.tmp" "$lcov_out"
exit "$rc"
