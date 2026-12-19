---
title: "perf -- Narrow build-site static-check triggers, parallelize WASM bridge builds, and warm-start the preview server"
mode: backend
createdAt: "2026-12-19T16:20:00Z"
prefix: "perf"
source: codeyam-audit-speed
---

## Summary

Narrow the `build-site` static check's `filePatterns` in `.codeyam/editor.json` so edits to non-WASM crates and Rust test files do not trigger full WASM rebuilds, parallelize the `52 × 2` (`-simd128` and `+simd128`) bridge builds inside `scripts/build-site.sh` (skipping unchanged bridges when possible), and add a warm-start fast path to `apps[0].startCommand` so preview server restarts do not re-run a full `build-site.sh` build when `site/pkg/` is already populated.

**Measured evidence & expected before → after (`.codeyam/analysis/speed/2026-12-19.md`):**
- `config-query --format json` shows `build-site` (`sh scripts/build-site.sh`) uses `filePatterns: ["**/*.rs", ...]`, so editing `xtask/**/*.rs` (`xtask/src/main.rs`: `28` edits/14d), `repo-rules/**/*.rs` (`repo-rules/src/lib.rs`: `11` edits/14d), `crates/simbiguity-reference/**/*.rs` (`10` edits/14d), or any `**/tests/**` file forces a full `build-site.sh` check.
- `scripts/build-site.sh:127-135` loops serially over all `52` `crates/*-wasm` crates in `build_variant` for `-simd128` and again for `+simd128` (`104` sequential `cargo rustc` invocations), taking `98.6s` warm in `audit-history` (`12×` slower than the #2 audit stage `dependency-graph` at `7.95s`) and driving `session-checkpoint --compile-only` (`n=9`, `p50=436.3s` / `7.3 min`, `p95=716.2s`) and `verify-build --scope` (`n=3`, `p50=698.8s` / `11.6 min`).
- `apps[0].startCommand` in `.codeyam/editor.json` is `"sh ../scripts/build-site.sh && python3 -m http.server 4781 --bind 127.0.0.1"`, paying a full `build-site.sh` pass on every preview server start.
- **Estimated saving: ≈ `7.0 min/session`** (estimate: `1.55` `session-checkpoint`/`verify-build` invocations per feature × `[~30% skipped on non-WASM/test Rust commits × 5.5 min + ~70% WASM commits × ~50% faster rebuild × 8.5 min]`), plus near-instant preview restarts.

## Key Decisions

- **Preserve Fat LTO (`cargo rustc --lib --crate-type cdylib`) and all budget/LTO checks:** Do not relax Fat LTO, `strip = true`, `scripts/check-budgets.sh`, or `check_lto_artifacts` (`--check-lto`). Also preserve the `bridges="$(for d in crates/*-wasm/Cargo.toml; ...)"` line in `scripts/build-site.sh`, because `scripts/check-budgets.sh:11` (`extract_bridges`) parses that assignment via `sed`.
- **Use `excludePatterns` (or explicit crate patterns) on `build-site` rather than maintaining a fragile hand-coded list of 52 crates:** Keeping `crates/**/*.rs` while excluding `xtask/**`, `repo-rules/**`, `crates/simbiguity-reference/**`, `crates/simbiguity/**`, `**/tests/**`, `**/examples/**`, and `**/benches/**` (verifying against the workspace dependency graph that no `*-wasm` crate depends on any excluded crate) stays maintainable as new engines are added.
- **Parallelize across bridges within each variant (and/or across variants with bounded jobs) safely:** Since `cargo rustc` locks its own `CARGO_TARGET_DIR`, evaluate whether compiling per-bridge with shared `rlib` pre-build (`cargo build --workspace` or dependency build) followed by bounded parallel final `cdylib` links — or skipping `cargo rustc` / `llvm-objdump` for bridges whose transitive Rust/Cargo inputs have not changed since their `site/pkg/*.wasm` artifact — gives the biggest deterministic speedup without breaking incremental cache sharing.
- **Warm-start `apps[0].startCommand` safely:** Start `python3 -m http.server 4781 --bind 127.0.0.1` immediately if every expected `site/pkg/<bridge>.wasm` and `.simd.wasm` file already exists (falling back to `sh ../scripts/build-site.sh` only on a cold checkout where any artifact is missing), since the `build-site` static check already rebuilds `site/pkg/` whenever WASM inputs change.

## Implementation

### 1. Narrow `build-site` static check triggers in `.codeyam/editor.json`

**File**: `.codeyam/editor.json`

- Inspect the workspace dependency graph (via `cargo metadata`) to confirm which crates are NOT transitive dependencies of any `crates/*-wasm` crate (`xtask`, `repo-rules`, `simbiguity-reference`, `simbiguity`, etc.).
- Update the `build-site` entry in `staticChecks` to narrow `filePatterns` and populate `excludePatterns` (e.g., `xtask/**`, `repo-rules/**`, `crates/simbiguity-reference/**`, `crates/simbiguity/**`, `**/tests/**`, `**/examples/**`, `**/benches/**`), while preserving all actual WASM inputs (`Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `crates/simbiguity-sky/data/**`, `crates/simbiguity-circuits-puzzle/levels/**`, `scripts/build-site.sh`, `scripts/check-budgets.sh`, `site/pkg-budget/**`, `site/pkg-baseline.txt`, `site/bench-budget.txt`, `site/realism-floor.txt`).

### 2. Speed up `scripts/build-site.sh` incremental and multi-bridge builds

**File**: `scripts/build-site.sh`

- Preserve the `bridges="..."` declaration at the top so `scripts/check-budgets.sh` (`extract_bridges`) continues to parse it cleanly.
- Eliminate the `104`-invocation serial bottleneck in `build_variant`:
  - Add a fast fingerprint / freshness check (or `cargo metadata` input-hash cache under `$target_dir`) so warm incremental runs only re-invoke `cargo rustc` and `llvm-objdump` for bridges whose crate or transitive dependency sources changed (keeping a `--force` flag for full clean rebuilds and CI).
  - Where multiple bridges need rebuilding, batch shared dependency compilation first (or run bounded-concurrency worker jobs without starving host memory/CPU) while keeping `-simd128` and `+simd128` in separate `CARGO_TARGET_DIR`s.
  - Keep `check_bridges_stripped`, `check_hot_bridge_simd_floors`, and `scripts/check-budgets.sh site/pkg-budget site/pkg` enforced on every build.

### 3. Add a warm-start guard to the site preview `startCommand`

**File**: `.codeyam/editor.json`
**File**: `scripts/build-site.sh`

- Add a lightweight `--if-missing` (or `--ensure`) mode to `scripts/build-site.sh` that checks whether every `site/pkg/<bridge>.wasm` and `site/pkg/<bridge>.simd.wasm` exists and exits `0` immediately when present, invoking the full build only when one or more artifacts are absent.
- Point `apps[0].startCommand` in `.codeyam/editor.json` at `sh ../scripts/build-site.sh --if-missing && python3 -m http.server 4781 --bind 127.0.0.1` so preview restarts become instantaneous when `site/pkg/` is warm.

### 4. Add/update regression tests for `build-site.sh` and `check-budgets.sh`

**File**: `scripts/check-budgets.sh`
**File**: `repo-rules/src/lib.rs`

- Confirm `scripts/check-budgets.sh` and `scripts/build-site.sh --check-lto` still pass after the refactor.
- Add a focused test covering `--if-missing` (fast no-op when all artifacts exist; triggers build when an artifact is missing) and incremental skip correctness (editing a crate's source invalidates every bridge that depends on it, never skips a dirty bridge).

## Reused existing code

- `extract_bridges` and `verify_all_bridges_budgeted` in `scripts/check-budgets.sh` (must stay compatible with `scripts/build-site.sh`'s `bridges="..."` assignment)
- `find_llvm_objdump`, `check_bridges_stripped`, `check_hot_bridge_simd_floors`, and `check_lto_artifacts` in `scripts/build-site.sh`
- Existing `build-site` static check and `apps[0]` configuration in `.codeyam/editor.json` (surveyed via `codeyam-editor editor config-query --format json` and `config-show`; `excludePatterns` on `build-site` is currently `[]` and no `--if-missing` / warm-start mode exists yet)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `build_site_warm_noop_s` | ≤ 10 | — | target | Warm incremental `sh scripts/build-site.sh` when no WASM inputs changed (down from 98.6s in `audit-history`) |
| `build_site_if_missing_warm_s` | ≤ 2 | — | advisory | Preview warm-start `sh scripts/build-site.sh --if-missing` when `site/pkg/` is populated |

## Scenarios to Demonstrate

- Editing a non-WASM file (`xtask/src/main.rs` or `repo-rules/src/lib.rs`) no longer marks the `build-site` static check dirty in `codeyam-editor editor verify-build --scope branch`.
- Running `sh scripts/build-site.sh` on a warm tree finishes in ≤ 10s while still running `scripts/check-budgets.sh` and `--check-lto` cleanly.
- Modifying a single crate (e.g. `crates/simbiguity-wind/src/lib.rs`) rebuilds the dependent WASM bridge(s) (`simbiguity_wind_wasm`, `simbiguity_wildfire_wasm`, `simbiguity_aeolian_wasm`) and preserves `opt-level = 3` SIMD floors and stripped binaries (`sh scripts/build-site.sh --check-lto`).
- Running `sh scripts/build-site.sh --if-missing` returns immediately on a populated `site/pkg/` and rebuilds when a `.wasm` artifact is deleted.