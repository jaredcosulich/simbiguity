# Multithreaded WASM bridge build and LTO/atomics/threads-contract checks.
# Sourced by scripts/build-site.sh when MT_BRIDGES is non-empty.

# Verify a multithreaded `.mt.wasm` contains at least one WebAssembly atomic
# instruction. Reads the full disassembly via `grep -c` instead of `grep -q`
# so `llvm-objdump -d` never hits SIGPIPE on an early pipe close.
check_mt_bridge_atomics() {
  cmba_objdump="$1"
  cmba_file="$2"
  cmba_atomics="$("$cmba_objdump" -d "$cmba_file" | grep -c 'memory\.atomic\.' || true)"
  if [ "${cmba_atomics:-0}" -eq 0 ]; then
    echo "ERROR: $cmba_file contains no WebAssembly atomic instructions (expected wasm32-wasip1-threads build)" >&2
    exit 1
  fi
}

# Verify a multithreaded `.mt.wasm` imports shared `env.memory` and
# `wasi.thread-spawn`, and exports `wasi_thread_start`.
check_mt_bridge_threads_contract() {
  cmbt_file="$1"
  if ! command -v node >/dev/null 2>&1; then
    return 0
  fi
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
  ' "$cmbt_file"
}

# Verify every opted-in multithreaded bridge `.mt.wasm` is stripped, contains
# atomic ops, imports shared memory, and exports `wasi_thread_start`.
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
    check_mt_bridge_atomics "$cmb_objdump" "$cmb_file"
    check_mt_bridge_threads_contract "$cmb_file"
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
