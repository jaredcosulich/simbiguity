---
title: "Native C libraries for game engines: bridges built as cdylib and staticlib with generated C headers, matching fingerprints and per-platform releases"
mode: backend
createdAt: "2026-12-15T13:49:40Z"
source: manual
---

## Summary

Every `crates/simbiguity-*-wasm` bridge already speaks a plain C ABI: `#[no_mangle] pub extern "C" fn` exports that take and return only integers, floats and raw pointers, an `<engine>_abi_version`, `<engine>_last_error_ptr/len`, and (for handle-based bridges) `<engine>_new/_free` plus zero-copy `*_ptr`/`*_len` array views. Nothing in those signatures is browser-specific. This plan turns the same bridges into **native C libraries for game engines** (Godot, Unity, Unreal, a C/C++ program): a `native` Cargo profile and `scripts/build-native.sh` build each bridge as a `cdylib` (`.so` / `.dylib` / `.dll`) and `staticlib` (`.a` / `.lib`) for Linux, macOS and Windows; a hand-written generator (`cargo run -p xtask -- headers`, no cbindgen) writes one C header per bridge from the same source scan that already generates `site/js/engines/*.exports.js`; a native smoke test proves the C entry points produce the **same golden fingerprint** as the `.wasm` in Node; the tag-triggered `release.yml` attaches a per-platform zip of libraries + headers + docs; and a short `site/docs/native-api.md` shows the calls from Godot GDExtension (godot-cpp) and Unity P/Invoke. A game developer downloads `simbiguity-native-v1.x-<target>.zip`, `#include "simbiguity_wind.h"`, links one library and steps the wind field from their own engine loop.

## Key Decisions

- **Build the existing bridges natively; no new "-native" crates and no renames.** The bridges are already `std` crates whose exports compile and are unit-tested natively (`cargo test --workspace` runs them on the host), so the C ABI is proven on both targets today. A parallel set of `-native` crates would duplicate 42 export surfaces and drift. Renaming `-wasm` crates (and their `.wasm` file names, `site/pkg-budget/*.txt`, generated `*.exports.js`) is pure churn; the native artifacts keep the Cargo name (`libsimbiguity_wind_wasm.so`) and the *header* drops the suffix (`simbiguity_wind.h`). Alternative considered: a single umbrella `simbiguity-native` cdylib re-exporting every bridge. Rejected: ARCHITECTURE.md says "Nothing depends on a bridge" (duplicate exports, coupled demos), and it would break the one-engine-per-library import story.
- **Crate type is chosen at build time, not in 42 `Cargo.toml` files.** `cargo rustc -p <bridge> --lib --profile native --crate-type cdylib,staticlib` overrides `[lib] crate-type` for that one build, so the WASM build, the size budgets and the `rlib` used by tests stay exactly as they are. Alternative: adding `"staticlib"` to every `crate-type` list. Rejected: it makes every `wasm32` and test build emit an unused archive and touches 41 manifests.
- **A `native` profile that inherits `release` but optimises for speed.** The workspace `[profile.release]` is `opt-level = "z"` (size, for `.wasm` downloads). Game engines want speed: `[profile.native] inherits = "release", opt-level = 3`. It keeps `panic = "abort"` and `lto = true`, so a Rust panic can never unwind across the C boundary (undefined behaviour); with toolchain 1.99 `extern "C"` also aborts on unwind.
- **Hand-written header generator in `repo-rules`, beside `bridge_exports.rs`.** `repo-rules/src/bridge_exports.rs` already discovers bridges (`discover_bridges`, `BridgeInfo`) and scans `src/*.rs` for `extern "C" fn` names (`rust_exports`). The header generator extends that scan from names to full signatures (multi-line parameter lists such as `wildfire_new`, `unsafe`/`pub` qualifiers, the `///` doc comment above the `#[no_mangle]`), maps a **closed set** of Rust types to `<stdint.h>`/`<stddef.h>` types, and fails loudly (naming the export) on anything else. A survey of all bridge signatures found only: `u8 u16 u32 u64 i32 usize f32 f64`, `*const/*mut` of those, and `*const core::ffi::c_char` (3 uses in `simbiguity-circuits-view-wasm`) — so the map is small and total. No cbindgen (external dependency, and the repo is zero-dep everywhere).
  | Rust | C |
  |---|---|
  | `u8 u16 u32 u64` / `i32` | `uint8_t uint16_t uint32_t uint64_t` / `int32_t` |
  | `usize` | `uintptr_t` (handles) — documented as `size_t`-sized |
  | `f32` / `f64` | `float` / `double` |
  | `*const T` / `*mut T` | `const T*` / `T*` |
  | `*const core::ffi::c_char` | `const char*` |
  | no `->` | `void` |
- **Headers are checked in and staleness-tested, exactly like `*.exports.js`.** New file per bridge: `crates/simbiguity-<engine>-wasm/include/simbiguity_<engine>.h`, written by `cargo run -p xtask -- headers` and compared byte-for-byte by a repo-rules test. Per-entry files (one per bridge) keep parallel plans from conflicting, matching commit 943a5b9d's per-entry split. Review sees every ABI change as a header diff.
- **Thread-safety and singleton state are stated in the header, not hidden.** 21 bridges keep their scene in a `static mut` (e.g. `SCENE` in `crates/simbiguity-wildfire-wasm/src/lib.rs`), so they are one-scene-per-process and not thread-safe; handle-based bridges (`wind`, `snow`, `glaciers`, `aeolian`, `lava`) allow many scenes but no concurrent calls on one handle. The generator detects `static mut` in the bridge source and emits the matching banner. Making bridges thread-safe is out of scope.
- **Prefer `cdylib` for multiple engines; `staticlib` for exactly one.** Every Rust `staticlib` embeds its own copy of `std`/`core`; linking two into one executable produces duplicate symbols. The docs say so plainly, and record the platform link lines from `--print native-static-libs` (e.g. Windows needs `ws2_32 userenv bcrypt ntdll`; Linux `-lpthread -ldl -lm`).
- **Smoke test proves "same fingerprint as wasm" at two levels.** (1) A Rust integration test that declares the exports in an `extern "C" { … }` block (no Rust paths), so it links against the `#[no_mangle]` symbols exactly as a C caller would, and asserts `GOLDEN_RIDGE_FINGERPRINT` (`crates/simbiguity-wind-wasm/src/tests.rs`, already matched by `site/integration/wind-wasm.test.js`). (2) A C program compiled by the system `cc` against the generated header and the staticlib in `scripts/native-smoke.sh`, required in CI on Linux and macOS, skipped with a message when no C compiler is present locally. No dlopen, no `cc` crate.

## Implementation

### 1. Native build profile and build script

**File**: `Cargo.toml`

Add `[profile.native]` with `inherits = "release"`, `opt-level = 3`, `strip = "debuginfo"` (keep the exported symbol table). Comment why it differs from the size-optimised `release` profile.

**New file**: `scripts/build-native.sh` (new)

For each bridge found under `crates/simbiguity-*-wasm` (same discovery rule as `bridge_info_from_dir`): `cargo rustc -p <crate> --lib --profile native [--target <triple>] --crate-type cdylib,staticlib`, then copy `lib*.so|.dylib|.a` or `*.dll|.dll.lib|.lib` into `dist/native/<target>/lib/`, and `include/*.h` into `dist/native/<target>/include/`. Records `cargo rustc … -- --print native-static-libs` output into `dist/native/<target>/LINKING.txt`. POSIX `sh`, runs under Git Bash on the Windows runner. Audit pass while writing it: `crates/simbiguity-physics-wasm` (`#[cfg(not(target_arch = "wasm32"))]` `Instant` timing) and `crates/simbiguity-render-wasm` (`flagship/photo.rs`, `materials/view.rs` time-sliced `step_until` vs `step_tiles`) already have native branches; no bridge defines `#[global_allocator]` or `#[panic_handler]`, so nothing blocks a native build. The script fails fast on the first bridge that does not build and names it.

### 2. Header generator

**New file**: `repo-rules/src/bridge_headers.rs` (new)

`pub struct ExportSig { name, params: Vec<(String, CType)>, ret: Option<CType>, doc: Vec<String> }`; `pub fn parse_exports(text: &str) -> Result<Vec<ExportSig>, String>` (joins multi-line signatures up to the body `{`, skips `//` comments and `tests.rs`/`*_tests.rs` like `rust_exports`); `pub fn c_type(rust: &str) -> Result<CType, String>` (closed table above); `pub fn render_header(bridge: &BridgeInfo, sigs: &[ExportSig], singleton: bool) -> String` (include guard `SIMBIGUITY_<ENGINE>_H`, `#include <stdint.h>`/`<stddef.h>`, `extern "C"` guard for C++, generated-file banner, the bridge's `<engine>_abi_version` value note, thread-safety banner, each export with its `///` text as a `/* */` comment, sorted by name); `pub fn write_all(root)` and `pub fn check_all(root)` mirroring `bridge_exports::write_all`/`check_all`.

**File**: `repo-rules/src/lib.rs`

`pub mod bridge_headers;`

**File**: `xtask/src/main.rs`

Add `Some("headers") => run_subcommand("headers", bridge_headers::write_all(&repo_root()))` next to `exports`, and the usage line.

**New file**: `crates/simbiguity-<engine>-wasm/include/simbiguity_<engine>.h` (new, ×42, generated)

### 3. Native ABI parity tests

**New file**: `crates/simbiguity-wind-wasm/tests/native_abi.rs` (new)

`use simbiguity_wind_wasm as _;` to link the rlib, then `extern "C" { fn wind_abi_version() -> u32; fn wind_new(scene: u32) -> usize; fn wind_advance(h: usize, s: f64) -> i32; fn wind_fingerprint(h: usize) -> u64; fn wind_free(h: usize); fn wind_last_error_len() -> usize; }`, and tests that Ridge (`2`) advanced 1.0 s gives `GOLDEN_RIDGE_FINGERPRINT`, that a bad scene code returns handle `0` with a non-empty last error, and that the declared signatures agree with the generated header (parse `include/simbiguity_wind.h` with `bridge_headers` helpers is not possible without a repo-rules dev-dep, so this test instead re-reads the header text and checks the five prototypes verbatim).

**New file**: `site/examples/native-c/wind_fingerprint.c` (new)

~40 lines of C: includes `simbiguity_wind.h`, checks `wind_abi_version() == 1`, creates Ridge, advances 1.0 s, prints and compares the fingerprint to `6150647478997732096ULL`, reads `wind_last_error_*` on failure, frees the handle, returns non-zero on mismatch.

**New file**: `scripts/native-smoke.sh` (new)

Builds `simbiguity-wind-wasm` as a staticlib with the `native` profile, compiles `wind_fingerprint.c` with `${CC:-cc}` plus the link line from `--print native-static-libs`, runs it. Exits 0 with "skipped: no C compiler" locally when `cc` is missing; `NATIVE_SMOKE_REQUIRED=1` (set in CI) turns the skip into a failure.

### 4. Release assets per platform

**File**: `.github/workflows/release.yml`

Add a `native` job (`needs: release`) with a matrix: `ubuntu-latest`/`x86_64-unknown-linux-gnu`, `macos-latest`/`aarch64-apple-darwin` and `x86_64-apple-darwin`, `windows-latest`/`x86_64-pc-windows-msvc`. Steps: install the target, `cargo test -p repo-rules bridge_headers`, `sh scripts/build-native.sh --target <triple>`, `NATIVE_SMOKE_REQUIRED=1 sh scripts/native-smoke.sh` (non-Windows), `sh scripts/package-native.sh "$GITHUB_REF_NAME" <triple>`, `gh release upload "$GITHUB_REF_NAME" dist/simbiguity-native-*.zip`.

**New file**: `scripts/package-native.sh` (new)

Zips `lib/`, `include/`, `LINKING.txt`, `docs/native-api.md`, `examples/native-c/` into `dist/simbiguity-native-<tag>-<triple>.zip`, laid out like `scripts/package-release.sh` does for the browser zip.

**File**: `.github/workflows/ci.yml`

Add one step after "Check all": `NATIVE_SMOKE_REQUIRED=1 sh scripts/native-smoke.sh` on the existing ubuntu job, so the C path is exercised on every PR, not only on tags.

### 5. Native API docs page

**New file**: `site/docs/native-api.md` (new)

Short page: what the libraries are (the browser bridges, built natively), the calling contract (status codes, `last_error_ptr/len` as UTF-8 not NUL-terminated, `*_ptr`/`*_len` views valid until the next mutating call, handles vs singletons, not thread-safe, `abi_version` check), linking (cdylib vs staticlib, duplicate-`std` warning, `LINKING.txt`), then three short snippets: plain C (the smoke example), **Godot 4 GDExtension** (a godot-cpp `Node` subclass whose `_process(delta)` calls `wind_advance` and copies a `*_ptr` view into a `PackedFloat64Array`; library listed in the `.gdextension` file per platform), and **Unity** (`[DllImport("simbiguity_wind_wasm")] static extern UIntPtr wind_new(uint scene);`, `Marshal.Copy` from `wind_*_ptr` into a `double[]`, `OnDestroy` calls `wind_free`). One paragraph on determinism: same inputs ⇒ same fingerprint natively and in the browser.

**File**: `site/docs/browser-api.md`

One-line "Native (C) libraries" cross-link to `native-api.md`.

### 6. Registry, changelog and CLAUDE.md note

**New file**: `changelog.d/native-c-libraries.md` (new) — `section: added`.

**File**: `CLAUDE.md`

Under the bridge non-negotiable, add: bridge exports must use only the C-mappable types listed in `repo-rules/src/bridge_headers.rs`, and `cargo run -p xtask -- headers` regenerates headers (alongside `exports`).

## Reused existing code

- `discover_bridges`, `bridge_info_from_dir`, `BridgeInfo`, `rust_exports`, `rust_exports_in_source`, `write_all`/`check_all` pattern in `repo-rules/src/bridge_exports.rs`
- `run_subcommand` and the `exports` subcommand wiring in `xtask/src/main.rs`
- `wind_new`, `wind_advance`, `wind_fingerprint`, `wind_free`, `wind_abi_version`, `wind_last_error_ptr/len` in `crates/simbiguity-wind-wasm/src/lib.rs`
- `GOLDEN_RIDGE_FINGERPRINT` in `crates/simbiguity-wind-wasm/src/tests.rs` (matched by `site/integration/wind-wasm.test.js`)
- `scripts/package-release.sh` and `.github/workflows/release.yml` (browser release layout and `gh release` flow)
- `site/docs/browser-api.md` (calling-contract wording to mirror)
- Existing-implementation survey: bridges already export a C ABI and compile natively for tests (`crate-type = ["cdylib", "rlib"]` in 41 of 42 bridges; `simbiguity-physics-wasm` is `cdylib` only), and `bridge_exports.rs` generates JS export-name lists; nothing generates C headers, builds native release libraries, or links the exports from C — nothing equivalent exists.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `c_type_maps_every_bridge_type` | 12 | 0 | required | distinct Rust types in the closed map (`u8 u16 u32 u64 i32 usize f32 f64`, `*const`/`*mut`, `c_char`, unit) each render to the table's C type |
| `c_type_rejects_unknown_type` | 1 | 0 | required | `fn x_bad(v: String)` yields exactly one error naming `x_bad` and `String` |
| `parse_exports_reads_multiline_signature` | 5 | 0 | required | `wildfire_new` parses to 5 params `(uint32_t, double, double, double, uint32_t) -> uint32_t` |
| `header_names_match_rust_exports` | 0 | 0 | required | set difference between header prototypes and `rust_exports` for every bridge |
| `generated_bridge_headers_are_up_to_date` | 0 | 0 | required | stale or missing `include/*.h` files across all 42 bridges |
| `native_abi_ridge_fingerprint_matches_wasm` | 6150647478997732096 | 0 | required | `wind_fingerprint` via `extern "C"` after Ridge + 1.0 s, equal to the wasm golden |
| `native_abi_bad_scene_sets_last_error` | 0 | 0 | required | `wind_new(99)` returns handle 0 and `wind_last_error_len() > 0` |
| `native_smoke_c_fingerprint` | 6150647478997732096 | 0 | required | printed by `wind_fingerprint.c` linked against the staticlib (CI Linux/macOS) |
| `native_release_lib_size_wind` | <= 2.0 | — | advisory | MB, stripped `libsimbiguity_wind_wasm.so` with the `native` profile; recorded, not gated |

## Scenarios to Demonstrate

- `sh scripts/build-native.sh` on macOS produces `dist/native/aarch64-apple-darwin/lib/libsimbiguity_wind_wasm.{dylib,a}` and `include/simbiguity_wind.h`; opening the header shows the documented `wind_new`/`wind_advance`/`wind_fingerprint` prototypes and the "handle-based, not thread-safe" banner.
- `sh scripts/native-smoke.sh` compiles `site/examples/native-c/wind_fingerprint.c` with `cc` and prints `6150647478997732096`, the same number `site/integration/wind-wasm.test.js` gets from the `.wasm`.
- Changing a bridge export's parameter type without running `cargo run -p xtask -- headers` makes `cargo test -p repo-rules` fail with a diff naming the stale header; adding a `String` parameter fails with "unmappable type".
- Pushing tag `v1.x.0` attaches four `simbiguity-native-v1.x.0-<triple>.zip` files next to the browser `.wasm` assets.
- `site/docs/native-api.md` walks through a Unity `DllImport` and a Godot GDExtension node stepping the wind field each frame.