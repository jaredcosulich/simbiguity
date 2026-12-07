---
title: "perf -- Commits stop re-running the whole test suite"
mode: backend
createdAt: "2026-12-07T14:05:24Z"
prefix: "perf"
source: codeyam-audit-speed
---

## Summary

Every commit and session checkpoint runs the `check-all` static check, which runs `scripts/check-all.sh`. That script repeats `cargo fmt`, `cargo clippy --workspace` and `scripts/build-site.sh`, each already a static check of its own, and it runs the **whole cargo test suite and the whole node test suite**, which the editor's partition test gate already covers. Measured on fast-sim-2 (2026-12-07 speed review, `.codeyam/analysis/speed/2026-12-07.md`): `check-all` took 112.8 s (finalize stage timing) and 122.6 s (`verify-build`); `commit` p50 93 s and `session-checkpoint` p50 85 s over 51 runs in ~22 h. Point the codeyam static check at a slim script that runs only what nothing else checks. Estimate: ~85 s back per gated run (~115 s measured − ~30 s estimated remainder), about 70 min per 22 h of work. `scripts/check-all.sh` stays unchanged as the one-command full check for people and CI.

## Key Decisions

- Keep `scripts/check-all.sh` as is. It is the human and CI "check everything" entry point; only the editor's static check changes.
- The slim script keeps exactly the checks no other gate runs: umbrella `--all-features` clippy and tests, `cargo doc -D warnings`, and the worked-example run. Everything else in `check-all.sh` is already covered by `cargo-fmt`, `cargo-clippy`, `build-site`, or the cargo/node test partitions.
- Rename the static check from `check-all` to `check-extra` so its name says what it covers.

## Implementation

### 1. Slim script

**New file**: `scripts/check-extra.sh`

POSIX `sh`, `set -e`, with a header comment explaining that it is the editor's static check and holds only what no other check runs. Contents, taken from `scripts/check-all.sh`:
- `cargo clippy -p simbiguity --all-features --all-targets -- -D warnings`
- `cargo test -p simbiguity --all-features`
- `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features`
- `cargo run -q -p simbiguity --all-features --example room_with_a_falling_book`

### 2. Point the static check at it

**File**: `.codeyam/editor.json`

In `staticChecks`, replace the `check-all` entry's command `sh scripts/check-all.sh` with `sh scripts/check-extra.sh`, and rename it `check-extra`. Leave `cargo-fmt`, `cargo-clippy` and `build-site` as they are (the follow-up plan gives them `inputs`).

### 3. Say why in the script being replaced

**File**: `scripts/check-all.sh`

Add one comment line at the top: the editor runs `scripts/check-extra.sh` plus its own checks and test partitions instead of this script. Make no other change.

## Reused existing code

- `scripts/check-all.sh`: the source of the four commands kept.
- `scripts/build-site.sh`: unchanged, still its own `build-site` static check.

## Scenarios to Demonstrate

- `codeyam-editor editor verify-build` lists `check-extra` instead of `check-all` and passes, with `check-extra` taking about 45 s or less on a warm cache (advisory goal; `check-all` took 112.8–122.6 s).
- A deliberate rustdoc warning in a crate fails `check-extra`, proving the docs check still gates.
- `sh scripts/check-all.sh` still runs everything when called by hand.