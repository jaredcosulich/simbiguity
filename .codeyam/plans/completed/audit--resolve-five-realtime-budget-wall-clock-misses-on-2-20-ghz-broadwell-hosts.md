---
title: "audit -- Resolve five realtime-budget wall-clock misses on 2.20 GHz Broadwell hosts"
mode: backend
createdAt: "2026-12-19T04:19:41Z"
prefix: "audit"
source: codeyam-audit
---

## Problem

Running the full serial real-time budget suite (`sh scripts/check-realtime-budgets.sh`) on `simbiguity-4` (`Intel(R) Xeon(R) CPU @ 2.20GHz`, Broadwell-EP, 0% CPU steal, 100% idle, `--test-threads=1`) fails deterministically on 5 `#[ignore = "realtime_budget"]` tests. All 5 already compile at `opt-level = 3` with `F64x2` SIMD kernels, and cross-checking `cargo run --release -p xtask -- bench` confirms this host has ~1.65x lower single-thread IPC than the baseline CPU cited in `2b71b3ab` (`wood_512_generation_time` 46.39 ms vs 27.64 ms, `marble_512_generation_time` 55.98 ms vs 34.2 ms; SIMD-over-scalar speedup is 6.69x).

| Test | File | Measured (standalone, 2.20 GHz Broadwell) | Budget | Gap |
|---|---|---:|---:|---:|
| `dune_field_256x256_step` | `crates/simbiguity-aeolian/tests/acceptance.rs:365` | 2.408 ms | <= 2.0 ms | +20% |
| `aquifer_256x256_steady_solve` | `crates/simbiguity-groundwater/tests/acceptance.rs:538` | 28.421 ms | <= 20.0 ms | +42% |
| `spatial_256x256_step` | `crates/simbiguity-life/tests/spatial_acceptance.rs:258` | 2.534 ms | <= 2.0 ms | +27% |
| `pattern_256x256_step` | `crates/simbiguity-morphogenesis/tests/acceptance.rs:217` | 2.837 ms | <= 2.0 ms | +42% |
| `wood_512_generation_time` | `crates/simbiguity-texture/tests/wood_budget.rs:33` | 45.813 ms | <= 30.0 ms | +53% |

(`lava_256x256_step` in `crates/simbiguity-lava/tests/acceptance.rs:282` also spiked to 6.454 ms vs <= 4.0 ms during the full batch run, though it passed standalone.)

Because `.codeyam/editor.json`'s `realtime-budget` partition watches 35 crates (including `simbiguity-render`, `simbiguity-life`, `simbiguity-plants-wasm`, and `simbiguity-lightning`), a red `realtime-budget` cache blocks both `codeyam-editor editor commit --out-of-workflow` and `codeyam-editor editor session-finalize` on this host, and risks CI failures on comparable Linux runners.

## Approach

Decide with the user between:
1. **Further algorithmic/SIMD optimization** across the 5 crates to fit under the existing wall-clock budgets on 2.20 GHz Broadwell while preserving bit-identity and WASM size budgets; or
2. **User-approved hardware-independent gating**: migrate CPU-bound microbenchmark budgets from raw wall-clock milliseconds to `TimingKind::SameRunRatio` (`simbiguity_core::timing::check_ratio_budget`, as `repo-rules/src/timing_budget.rs` already defines) or calibrate thresholds for the shared CI/dev runner fleet.

## Acceptance

- `sh scripts/check-realtime-budgets.sh` exits 0 reliably on `simbiguity-4` (`Intel Xeon 2.20 GHz`) and CI (`ubuntu-latest`).
- `codeyam-editor editor refresh-tests --partition realtime-budget --write-cache` caches green.
- `cargo test -p repo-rules` passes with `timing-inventory.toml` entries consistent with every test's classification.