---
title: "perf -- JavaScript-only changes skip the Rust checks"
mode: backend
createdAt: "2026-12-07T14:05:27Z"
prefix: "perf"
source: codeyam-audit-speed
dependsOn: ["perf--commits-stop-re-running-the-whole-test-suite"]
---

## Summary

None of the four static checks in `.codeyam/editor.json` declares `inputs`, so every one of them runs on every gated change. `verify-build` says so on each run: "declares no inputs, so it always runs" (2026-12-07 speed review, `.codeyam/analysis/speed/2026-12-07.md`). As a result, a JavaScript-only edit under `site/js/` still pays for cargo fmt, cargo clippy, the slim Rust check, and `build-site` (12 WASM release builds, 18 s measured). `site/js/` files took 58 of the top hot-file edits in the last 14 days. Declare each check's inputs so a check runs only when something it reads has changed. Estimate: at least 20 s back per JS-only gated run (`build-site` 18 s plus the cargo checks' no-op time).

## Key Decisions

- Use the Rust input globs `verify-build`'s own advisory proposes for `cargo-fmt` and `cargo-clippy`, rather than inventing a list.
- `build-site` reads every Rust crate the WASM bridges link, its own two scripts and the size budget, so its inputs are wide on the Rust side but exclude `site/js/**`.
- Inputs must over-cover rather than under-cover: a check that misses a real input passes when it should fail. When unsure, include the path.

## Implementation

### 1. Declare inputs

**File**: `.codeyam/editor.json`

Add an `inputs` array to each `staticChecks` entry:
- `cargo-fmt`, `cargo-clippy` and `check-extra`: `**/*.rs`, `**/Cargo.toml`, `**/Cargo.lock`, `**/rust-toolchain.toml`, `**/rust-toolchain`, `**/.cargo/config.toml`, `**/rustfmt.toml`, `**/.rustfmt.toml`, `**/clippy.toml`, plus each check's own script for `check-extra` (`scripts/check-extra.sh`).
- `build-site`: the Rust globs above, plus `scripts/build-site.sh`, `scripts/check-budgets.sh` and `site/pkg-budget.txt`.

### 2. Prove the skip and the run

Make a `site/js/`-only change and confirm `verify-build` reports all four checks as skipped or fresh. Then touch one `.rs` file and confirm all four run.

## Reused existing code

- The input globs printed by `codeyam-editor editor verify-build`'s "static-check config that would make this run cheaper" advisory.

## Scenarios to Demonstrate

- A `site/js/frame-pacer.js` edit: `verify-build` runs no cargo check.
- A `crates/simbiguity-math/src/lib.rs` edit: all four checks run.
- A `site/pkg-budget.txt` edit: `build-site` runs.