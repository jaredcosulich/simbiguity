---
title: "One determinism contract for every bridge: shared fingerprint, per-bridge golden, snapshot replay and a single Node native-vs-WASM check"
mode: backend
createdAt: "2026-12-15T13:51:10Z"
source: manual
---

## Summary

Determinism is a non-negotiable in simbiguity: puzzle checks, undo, replay and the "same in the browser as in Rust" promise all depend on it. Today it is checked unevenly.

- **Native vs WASM:** only six bridges get a bit-for-bit comparison. Plants does it in `crates/simbiguity-plants-wasm/src/native_wasm_tests.rs`. Physics, fluids, circuits and render do it in `simd_native_and_wasm_agree` in `xtask/src/simd_tests.rs`. Circuits also has `site/integration/determinism.test.js` against `crates/simbiguity-circuits-wasm/golden-hashes.json`.
- **Fingerprint exports:** only 7 of 42 bridges export one (`aeolian`, `glaciers`, `lava`, `quakes`, `snow`, `stigmergy`, `wind`). `terrain_hash` and physics `*_hash_hi/lo` use other names, and every fingerprint is a hand-rolled FNV variant.
- **Same-build checks:** about 19 `site/integration/*-wasm.test.js` files check only that WASM agrees with itself (the same seed run twice). They never compare against native.
- **The circuits golden is weaker than it looks.** Only `hello` is ever recomputed (in `golden.rs` natively and `determinism.test.js` in Node). `wheatstone` and `rc` are pinned strings nothing recomputes. `view3d = 14695981039346656037` is the FNV-1a offset basis, the hash of *zero bytes*, so it checks nothing. `scripts/golden_hashes_gen.rs` would overwrite the file with stale values, and `xtask/src/golden_hashes_gen.rs` is an unreferenced `pub fn main() {}`.
- **Snapshot round-trips:** 33 crates implement `Snapshot`, and every engine among them except `puzzle`, `quakes`, `stigmergy` and `wind` already has a snapshot/restore/replay test, under ad-hoc names.

This plan closes only the gap. It adds **one determinism contract that every bridge meets the same way**, made of four parts:

- a shared fingerprint and replay helper in `simbiguity-core`
- two uniform exports per bridge
- a per-bridge `determinism.toml` golden checked natively by each bridge
- **one** Node 22 test that loads every built `.wasm` and `.simd.wasm` and must reproduce the same goldens

One repo-rules test enforces that no bridge, including future ones, can skip it.

## Key Decisions

- **The committed golden is where native and WASM meet.** Each bridge's native test asserts `probe == golden`, and the single Node test asserts `wasm probe == golden` for both builds, so native == WASM follows. This generalises the circuits pattern that already works. *Alternative rejected:* one Rust test crate depending on all 42 bridges and spawning Node. It would link 42 cdylib/rlib bridges into one binary (slow, and a central dependency list every new engine conflicts on), and the plants/xtask probes already show that Node-spawning Rust tests duplicate a JS harness per engine.
- **The contract has two uniform exports per bridge plus the existing per-handle fingerprint:**
  - `<engine>_det_probe(scenario: u32, seed: u32, steps: u32) -> u64` builds a fixed seeded scenario, steps it `steps` times at the bridge's fixed dt, and returns its fingerprint.
  - `<engine>_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64` runs to `steps`, snapshots, steps `k`, restores, steps `k` again, and returns the second fingerprint, or `0` if the two runs differ.

  Both return a `u64`, which Node 22 receives as a `BigInt`, and need no memory reads, so the Node harness needs no per-engine knowledge. *Alternative considered:* driving each bridge's existing ABI. Rejected because the 42 ABIs differ (`glaciers_new(scene_code)` + `advance(years)`, `circuits_new()` + netlist calls, …), which would put 42 drivers in JS.
- **(a) Snapshot → step K → restore → step K is checked at the bridge**, through `det_replay`, natively and in WASM. That covers RNG state inside snapshots on both targets. Engines without `Snapshot` (`audio`, `bioelectric`, `ciphers`, `optics`, `sky`, `turbid`) and presentation-only bridges (`render`, `house`, `walk`, `colour`, `signals`, `circuits-view`) declare `kind = "stateless"`. Their `det_replay` recomputes the probe twice and compares, and `determinism.toml` must carry a `reason`. That is honest about what each one can prove, without exempting it from native == WASM.
- **One fingerprint definition, byte-wise FNV-1a 64 over little-endian bits.** It matches `hash_f64s` in `crates/simbiguity-circuits-wasm/src/golden.rs` and `hashF64s` in `site/integration/determinism.test.js`, so the existing `hello` golden stays valid.
  - **NaNs are canonicalised** to `0x7ff8_0000_0000_0000`. WASM does not guarantee NaN payload bits, so a NaN would otherwise give a false mismatch.
  - **−0.0 stays distinct from +0.0**, because it is a real bit difference that determinism should catch.
  - Existing per-bridge fingerprint functions keep their values. Only the new `det_*` exports use the shared helper.
- **Goldens live in per-bridge files.** Each bridge gets `crates/<bridge>/determinism.toml` with `[[case]]` entries (`scenario`, `seed`, `steps`, `k`, `fingerprint = "<u64>"`, `what = "…"`). Following `943a5b9d`, there is no central registry, so new bridges never conflict.
- **No bless tool.** A mismatch fails with "expected X, got Y: if the physics change is intended, set `fingerprint = "Y"` in `crates/<bridge>/determinism.toml`". Changing a golden becomes a reviewed one-line diff, never an automatic rewrite. That is the same intent as `circuits_golden_hashes_unchanged`.
- **The Node test fails when it should and never skips quietly.** A missing `site/pkg/*.wasm` fails with "run scripts/build-site.sh". CI already builds the WASM before `node --test` (`.github/workflows/ci.yml`, Node 22). It uses Node 22 built-ins only (`node:test`, `node:fs`, `WebAssembly.instantiate(bytes, {})`, the same empty imports as `site/js/engines/bridge.js`) and a tiny hand-written TOML reader for the `[[case]]` subset.
- **Scope only the gap.** This plan **migrates** circuits' golden into the contract, keeping `hello`'s value, replacing the empty-input `view3d` with a real command-buffer fingerprint, and recomputing `wheatstone` and `rc`. It **deletes** the two stale generators. It **keeps** `plant_growth_native_and_wasm_agree`, `roots_native_and_wasm_agree` and `simd_native_and_wasm_agree`, which check meshes, command streams and readouts beyond the contract.

## Implementation

### 1. Shared fingerprint and replay helpers in the runtime layer

**New file**: `crates/simbiguity-core/src/determinism.rs` (new)

`no_std` and alloc-free. It contains:

- `Fingerprint` with `new()`, `bytes(&[u8])`, `u32`, `u64`, `f64` (NaN canonicalised), `f64s(&[f64])` and `finish() -> u64`: byte-wise FNV-1a 64.
- `replay_check<S: Snapshot>(sim: &mut S, dt: Seconds, k: u32, fp: impl Fn(&S) -> u64) -> Result<u64, ReplayMismatch>`.
- `GoldenCase` plus `parse_golden(text: &str) -> Result<Vec<GoldenCase>, GoldenError>`, a tiny parser for the `[[case]]` key = value subset.
- `check_golden(text, probe: fn(u32, u32, u32) -> u64, replay: fn(u32, u32, u32, u32) -> u64) -> Result<(), String>`, behind the `std` feature. It returns a message naming the expected and actual values.

It also carries `///`-described textbook tests (FNV vectors, NaN, −0.0, and replay using the `Noisy` sim pattern from `simulation.rs` tests).

**File**: `crates/simbiguity-core/src/lib.rs`

Add `pub mod determinism;` and re-export `Fingerprint`.

### 2. Per-bridge contract: exports, golden file and native test (all 42 bridges)

**File**: `crates/simbiguity-<engine>-wasm/src/lib.rs` (each existing bridge)

Add `#[no_mangle] pub extern "C" fn <engine>_det_probe` and `<engine>_det_replay`, delegating to a `determinism` module. Bridges that lack `<engine>_fingerprint(handle) -> u64` gain one (35 bridges). `terrain_hash` and the physics `*_hash_hi/lo` stay, with the new fingerprint added alongside them.

**New file**: `crates/simbiguity-<engine>-wasm/src/determinism.rs` (new, per bridge)

The fixed scenario(s) and one `///`-described test, `determinism_golden_matches`, which calls `simbiguity_core::determinism::check_golden(include_str!("../determinism.toml"), probe, replay)`.

**New file**: `crates/simbiguity-<engine>-wasm/determinism.toml` (new, per bridge)

`kind`, an optional `reason`, and `[[case]]` entries.

Roll out in bridge-family batches, regenerating `site/js/engines/*.exports.js` with `cargo run -p xtask -- exports` and adding the two rows per engine to `site/docs/browser-api.md`, which `bridge_api_tests` requires.

**File**: `crates/simbiguity-circuits-wasm/src/golden.rs`

Fold this into `determinism.rs`: the cases `hello` (unchanged value), `wheatstone`, `rc` and a real `view3d`.

**File**: `repo-rules/src/bridge_api_tests.rs`

Retire `circuits_golden_hashes_unchanged`. Its job, refusing silent regeneration, moves to the reviewed-diff rule plus `determinism_golden_rejects_off_by_one`.

**Delete**: `crates/simbiguity-circuits-wasm/golden-hashes.json`, `scripts/golden_hashes_gen.rs`, `xtask/src/golden_hashes_gen.rs`.

### 3. The single Node test across every built bridge

**File**: `site/integration/determinism.test.js`

Rewrite it as a discovery loop:

1. Read `crates/*-wasm/determinism.toml`.
2. For each bridge, load **both** `site/pkg/<stem>.wasm` and `site/pkg/<stem>.simd.wasm` with `WebAssembly.instantiate(bytes, {})`.
3. For every case, assert `exports.<engine>_det_probe(scenario, seed, steps) === BigInt(fingerprint)`.
4. Assert `exports.<engine>_det_replay(scenario, seed, steps, k)` equals the same golden plus the `k`-step probe (i.e. `det_probe(…, steps + k)`) and is non-zero.

Report every failing bridge in one assertion message (engine, build, case, expected, got), not just the first. Keep `hashF64s` as a mirrored self-check of the FNV vectors, so the JS and Rust hash definitions can't drift.

### 4. Enforce the contract for every bridge, now and future

**File**: `repo-rules/src/bridge_api_tests.rs`

Add `every_bridge_has_a_determinism_contract`. For each `bridge_exports::discover_bridges` entry it checks that:

- `<engine>_fingerprint`, `<engine>_det_probe` and `<engine>_det_replay` are among `bridge_exports::rust_exports`
- `determinism.toml` exists and parses with `parse_golden`, with at least one case and every `fingerprint` a decimal `u64` that is not the empty-input basis `14695981039346656037`
- `kind = "stateless"` carries a `reason`
- the bridge source contains a `///`-described `fn determinism_golden_matches`

The failure names the bridge and each missing piece.

**File**: `CONVENTIONS.md`

Change the "Determinism" row in "Where it is checked" to name `every_bridge_has_a_determinism_contract`, `determinism_golden_matches` and `site/integration/determinism.test.js`. Add a short "Determinism contract" paragraph under "Time steps and randomness".

### 5. Keep the new-engine scaffold in step

**File**: `xtask/src/new_engine_templates.rs` (if plan `05-new-engine-scaffold` has landed; otherwise that plan picks this up)

Generated bridges get `det_probe`, `det_replay`, `src/determinism.rs` and a `determinism.toml` whose starter-model golden is a template constant. The scaffold's `#[ignore = "slow_e2e"]` test verifies that constant.

## Reused existing code

- `Simulation`, `Snapshot`, `Seconds` in `crates/simbiguity-core/src/simulation.rs`; `Rng` in `crates/simbiguity-core/src/rng.rs`
- `hash_f64s` / `fnv1a` in `crates/simbiguity-circuits-wasm/src/golden.rs` and `hashF64s` in `site/integration/determinism.test.js`: the exact FNV-1a byte-order definition to keep
- `fnv1a` in `crates/simbiguity-texture/src/image.rs` (the same algorithm, for cross-checking vectors)
- `bridge_exports::{discover_bridges, rust_exports, BridgeInfo}` in `repo-rules/src/bridge_exports.rs`
- `GlacierView::fingerprint` in `crates/simbiguity-glaciers-wasm/src/scene.rs` and `glaciers_fingerprint` in `crates/simbiguity-glaciers-wasm/src/lib.rs` (the per-handle shape to copy)
- `instantiate` with empty imports in `site/js/engines/bridge.js`
- CI ordering (build WASM, then `node --test`) in `.github/workflows/ci.yml` and `scripts/check-all.sh`
- Existing-implementation survey:
  - Native-vs-WASM bit-equality exists only for plants (`crates/simbiguity-plants-wasm/src/native_wasm_tests.rs`), for physics, fluids, circuits and render (`simd_native_and_wasm_agree` in `xtask/src/simd_tests.rs`), and for circuits `hello` (`golden.rs` + `site/integration/determinism.test.js`).
  - About 19 bridge integration tests check WASM-vs-WASM only.
  - Snapshot round-trip tests exist, under ad-hoc names, in every `Snapshot` engine except `puzzle`, `quakes`, `stigmergy` and `wind`.
  - No shared fingerprint helper exists. No repo rule requires a fingerprint export.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `fingerprint_of_empty_input_is_fnv_offset_basis` | 14695981039346656037 | exact | required | textbook FNV-1a 64 offset basis `0xcbf29ce484222325` |
| `fingerprint_of_ascii_a_matches_fnv_vector` | 12638187200555641996 | exact | required | published FNV-1a 64 vector for `"a"` = `0xaf63dc4c8601ec8c` |
| `fingerprint_canonicalises_nan_but_not_negative_zero` | 1 | exact | required | count of distinct hashes over NaN payloads {0x7ff8…0, 0x7ff8…1} is 1, while hashes of +0.0 and −0.0 differ |
| `replay_check_detects_rng_left_out_of_snapshot` | >= 1 | — | required | a deliberately broken snapshot (RNG not saved) gives `Err(ReplayMismatch)` |
| `circuits_hello_golden_unchanged_by_migration` | 16452471488581957077 | exact | required | the existing `hello` value carries over to `determinism.toml` |
| `every_bridge_has_a_determinism_contract` | 0 | exact | required | bridges missing exports, golden, test or reason, out of 42 |
| `determinism_golden_matches` | 0 | exact | required | per bridge: native probe/replay mismatches against `determinism.toml` |
| `wasm_matches_native_golden_for_every_bridge` | 0 | exact | required | Node test: mismatching (bridge × {scalar, simd} × case) triples |
| `determinism_golden_rejects_off_by_one` | >= 1 | — | required | editing one golden's last digit makes `check_golden` and the Node test fail |
| `node_determinism_suite_wall_time` | <= 30000 | — | advisory | ms for all bridges × 2 builds; informational only, not asserted |

## Scenarios to Demonstrate

- `cargo test --workspace` then `scripts/build-site.sh && node --test site/integration/determinism.test.js`: every bridge's scalar and SIMD build reproduces its committed native fingerprints, and the output lists 42 bridges.
- Change one constant in a single engine (for example a drag coefficient in `simbiguity-wind`). `determinism_golden_matches` fails natively and the Node test fails for that one bridge, and both print the new value to paste. After the reviewed `determinism.toml` edit, both pass.
- Remove the RNG from one engine's snapshot struct. The `det_replay` check fails natively and in WASM, showing that rewinding would not replay the same.
- Add a new bridge without `<engine>_det_probe`. `cargo test -p repo-rules` fails in `every_bridge_has_a_determinism_contract`, naming the bridge and the missing export.
- Open `crates/simbiguity-circuits-wasm/determinism.toml` and see `view3d` with a real fingerprint instead of the empty-input basis, alongside the unchanged `hello`.