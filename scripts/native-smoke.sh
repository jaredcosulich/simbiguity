#!/usr/bin/env sh
# Native C smoke test: builds simbiguity-wind-wasm as a staticlib with the
# `native` profile, compiles site/examples/native-c/wind_fingerprint.c against
# the generated C header, runs it, and verifies the printed fingerprint matches
# the WASM golden value (4288617992353376105).
#
# Usage:
#   sh scripts/native-smoke.sh
#   NATIVE_SMOKE_REQUIRED=1 sh scripts/native-smoke.sh   (fail if no C compiler)
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

# Build the library a C host really gets. Coverage runs (`cargo llvm-cov`)
# instrument every child process, through `RUSTC_WRAPPER` (cargo-llvm-cov 0.8,
# which also sets CARGO_LLVM_COV) or `-C instrument-coverage` in RUSTFLAGS; a
# staticlib built that way needs LLVM's profiler runtime, which a plain C
# program never links.
case "${CARGO_LLVM_COV:+cov}${RUSTFLAGS:-}${CARGO_ENCODED_RUSTFLAGS:-}" in
  cov*|*instrument-coverage*)
    unset RUSTC_WRAPPER RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LLVM_PROFILE_FILE
    unset CARGO_LLVM_COV CARGO_LLVM_COV_TARGET_DIR CARGO_LLVM_COV_BUILD_DIR
    unset __CARGO_LLVM_COV_RUSTC_WRAPPER __CARGO_LLVM_COV_RUSTC_WRAPPER_RUSTFLAGS
    unset __CARGO_LLVM_COV_RUSTC_WRAPPER_CRATE_NAMES
    ;;
esac

cc_bin="${CC:-cc}"
if ! command -v "$cc_bin" >/dev/null 2>&1; then
  if [ "${NATIVE_SMOKE_REQUIRED:-0}" = "1" ]; then
    echo "native-smoke.sh: required C compiler '$cc_bin' not found on PATH" >&2
    exit 1
  fi
  echo "skipped: no C compiler ($cc_bin not found)"
  exit 0
fi

target_dir="$(cargo metadata --format-version 1 --no-deps \
  | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"

build_log="$(cargo rustc -p simbiguity-wind-wasm --lib --profile native \
  --crate-type staticlib -- --print native-static-libs 2>&1)"
printf '%s\n' "$build_log" >&2

static_libs="$(printf '%s\n' "$build_log" \
  | sed -n 's/^note: native-static-libs: //p' \
  | tail -n 1)"

if [ -z "$static_libs" ]; then
  case "$(uname -s)" in
    Darwin) static_libs="-liconv -lSystem -lc -lm" ;;
    *)      static_libs="-lpthread -ldl -lm" ;;
  esac
fi

lib_path="$target_dir/native/libsimbiguity_wind_wasm.a"
if [ ! -f "$lib_path" ]; then
  echo "native-smoke.sh: expected staticlib at $lib_path" >&2
  exit 1
fi

out_bin="$target_dir/native/wind_fingerprint_smoke.$$"
trap 'rm -f "$out_bin"' EXIT
# Word-splitting of $static_libs is intentional: rustc emits space-separated -l flags.
# shellcheck disable=SC2086
"$cc_bin" -std=c11 -Wall -Wextra -Werror \
  -I crates/simbiguity-wind-wasm/include \
  site/examples/native-c/wind_fingerprint.c \
  "$lib_path" \
  $static_libs \
  -o "$out_bin"

actual="$("$out_bin")"
expected="4288617992353376105"
printf '%s\n' "$actual"

if [ "$actual" != "$expected" ]; then
  echo "native-smoke.sh: fingerprint mismatch: got '$actual', expected '$expected'" >&2
  exit 1
fi
