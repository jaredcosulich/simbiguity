#!/usr/bin/env sh
# Builds every crates/simbiguity-*-wasm bridge natively as both cdylib and
# staticlib using the speed-optimised `native` Cargo profile, and collects the
# libraries, checked-in C headers, and static-link flags into:
#
#   dist/native/<target>/lib/
#   dist/native/<target>/include/
#   dist/native/<target>/LINKING.txt
#
# Usage:
#   sh scripts/build-native.sh [--target <triple>] [--crate <simbiguity-*-wasm>]
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

target=""
only_crate=""

while [ "$#" -gt 0 ]; do
  case "$1" in
    --target)
      shift
      target="${1:?--target requires a Rust target triple}"
      ;;
    --crate)
      shift
      only_crate="${1:?--crate requires a bridge crate name}"
      ;;
    *)
      echo "usage: scripts/build-native.sh [--target <triple>] [--crate <crate>]" >&2
      exit 2
      ;;
  esac
  shift
done

host_triple="$(rustc -vV | sed -n 's/^host: //p')"
effective_target="${target:-$host_triple}"

# Respect CARGO_TARGET_DIR / .cargo/config instead of assuming ./target.
target_dir="$(cargo metadata --format-version 1 --no-deps \
  | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"

if [ -n "$target" ]; then
  profile_dir="$target_dir/$target/native"
else
  profile_dir="$target_dir/native"
fi

out_dir="dist/native/$effective_target"
rm -rf "$out_dir"
mkdir -p "$out_dir/lib" "$out_dir/include"

if [ -n "$only_crate" ]; then
  bridges="$only_crate"
else
  bridges=""
  for dir in crates/simbiguity-*-wasm; do
    if [ -d "$dir" ]; then
      name="$(basename "$dir")"
      bridges="$bridges $name"
    fi
  done
fi

if [ -z "$bridges" ]; then
  echo "build-native.sh: no bridge crates found under crates/simbiguity-*-wasm" >&2
  exit 1
fi

count=0
first_crate=""
for crate in $bridges; do
  if [ -z "$first_crate" ]; then
    first_crate="$crate"
  fi
  echo "build-native.sh: building $crate ($effective_target) ..."
  if [ -n "$target" ]; then
    cargo rustc -p "$crate" --lib --profile native --target "$target" --crate-type cdylib,staticlib \
      || { echo "build-native.sh: failed to build $crate for $effective_target" >&2; exit 1; }
  else
    cargo rustc -p "$crate" --lib --profile native --crate-type cdylib,staticlib \
      || { echo "build-native.sh: failed to build $crate for $effective_target" >&2; exit 1; }
  fi

  stem="$(echo "$crate" | tr - _)"
  copied=0
  for candidate in \
    "$profile_dir/lib${stem}.so" \
    "$profile_dir/lib${stem}.dylib" \
    "$profile_dir/lib${stem}.a" \
    "$profile_dir/${stem}.dll" \
    "$profile_dir/${stem}.dll.lib" \
    "$profile_dir/${stem}.lib"; do
    if [ -f "$candidate" ]; then
      cp "$candidate" "$out_dir/lib/"
      copied=$((copied + 1))
    fi
  done
  if [ "$copied" -eq 0 ]; then
    echo "build-native.sh: no native library artifacts found for $crate in $profile_dir" >&2
    exit 1
  fi

  if [ -d "crates/$crate/include" ]; then
    for hdr in "crates/$crate/include"/*.h; do
      if [ -f "$hdr" ]; then
        cp "$hdr" "$out_dir/include/"
      fi
    done
  fi
  count=$((count + 1))
done

# Record platform system libraries needed when linking a Rust staticlib.
libs_crate="simbiguity-wind-wasm"
if [ -n "$only_crate" ]; then
  libs_crate="$first_crate"
fi

if [ -n "$target" ]; then
  static_log="$(cargo rustc -p "$libs_crate" --lib --profile native --target "$target" \
    --crate-type staticlib -- --print native-static-libs 2>&1 || true)"
else
  static_log="$(cargo rustc -p "$libs_crate" --lib --profile native \
    --crate-type staticlib -- --print native-static-libs 2>&1 || true)"
fi
static_libs="$(printf '%s\n' "$static_log" | sed -n 's/^note: native-static-libs: //p' | tail -n 1)"

cat > "$out_dir/LINKING.txt" <<EOF
simbiguity native C libraries — linking notes ($effective_target)
==================================================================

Dynamic libraries (cdylib: .so / .dylib / .dll):
  Preferred when linking more than one simbiguity engine into the same
  process or game engine (Godot GDExtension, Unity DllImport, Unreal).
  Each bridge library is self-contained and exports only its prefixed
  C symbols (<engine>_*).

Static libraries (staticlib: .a / .lib):
  Use for a single engine only. Every Rust staticlib embeds its own copy
  of the Rust standard library; linking two simbiguity staticlibs into one
  executable produces duplicate-symbol errors.

Platform system libraries reported by rustc (--print native-static-libs):
  ${static_libs:-(not printed on cached build; Linux: -lgcc_s -lutil -lrt -lpthread -lm -ldl -lc; macOS: -liconv -lSystem -lc -lm; Windows MSVC: ws2_32.lib userenv.lib bcrypt.lib ntdll.lib)}

Headers:
  Add include/ to your C/C++ include path and #include "simbiguity_<engine>.h".
  Check <engine>_abi_version() == 1 before calling other exports.
EOF

echo "build-native.sh: packaged $count bridge(s) into $out_dir"
