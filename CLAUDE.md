# simbiguity

An open source simulation engine by The Ambiguity Project: small, independently
importable Rust crates for simulation, animation and 3D rendering, built for
education. Work is driven by the plans in `.codeyam/plans/` (run them in their
`dependsOn` order).

## Non-negotiables

- **Zero external dependencies in engine crates** (`crates/simbiguity-*`). Only
  path dependencies on other simbiguity crates. No `libm`, no `rand`, no `serde`.
  If something is needed, write it, document it, and test it.
- **`#![no_std]` + `alloc` where possible**, with an opt-in `std` feature. Engines
  must run natively and in WASM.
- **One concern per crate.** Simulation crates never depend on rendering or
  animation; rendering/animation consume simulation output, never the reverse.
- **Deterministic.** Fixed timesteps, explicitly seeded RNG, no global state. The
  same inputs at the same steps must give bit-identical states (puzzle checking,
  undo, replay and tests depend on it).
- **No `wasm-bindgen`, no bundler, no npm dependencies.** The web interface is a
  hand-written `extern "C"` ABI over shared memory (`*-wasm` bridge crates) plus
  small handwritten ES modules in `site/js/`. Bridge exports are plain Rust
  functions and are unit-tested natively. Bridge exports must use only the
  C-mappable types listed in `repo-rules/src/bridge_headers.rs`, and
  `cargo run -p xtask -- headers` regenerates their C headers (alongside
  `cargo run -p xtask -- exports` and `cargo run -p xtask -- preloads`, which
  regenerates demo preload blocks).
- **Rendering is from scratch:** Rust builds a draw-command buffer; a thin JS
  WebGL2 executor replays it. Keep logic out of the JS.

## Code and tests

- Test-driven: write the failing test first. Tests live next to the code
  (`#[cfg(test)] mod tests`).
- **Every `#[test]` has a `///` description comment directly above it** that
  explains what it proves and why. These descriptions are published on the
  public engine status page, so write them for a learner.
- Prefer textbook examples with hand-computed answers (e.g. Ohm's law, a
  Wheatstone bridge) so tests double as worked examples.
- Public items carry doc comments that teach the idea, not just the signature.
- `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, and
  `cargo test --workspace` must pass before every commit (codeyam runs these as
  static checks and in the pre-commit hook).
- No `unwrap()` in library code; each crate defines its own error enum.

## Timing tests

- **Regression guards** ("this code did not get slower") never assert on fixed
  wall-clock milliseconds. Use `simbiguity_core::timing::measure_interleaved_ratio`
  and `check_ratio_budget` to time the subject interleaved with a deterministic
  reference loop in the same run and assert on the median ratio.
- **Real-time target budgets** (60 fps / 16.7 ms interactive frame budgets and
  sub-frame wall-clock targets) keep their absolute limits, are marked
  `#[ignore = "realtime_budget"]` so parallel `cargo test --workspace` runs
  cannot starve them, and are calibrated for the reference machine (~2.25 GHz
  x86_64 single core). Run them serially as their own group:
  ```sh
  cargo test -p simbiguity-render -p simbiguity-render-wasm -p simbiguity-house-wasm -- --ignored --test-threads=1
  ```
- Every test that asserts on `Instant::now` or `CpuStopwatch` must be listed in
  its owning crate's `timing-inventory.toml` (`crates/<crate>/timing-inventory.toml`
  or `xtask/timing-inventory.toml`), enforced by `cargo test -p repo-rules`.
- **Ocean performance note:** The live 4-cascade `f32` open-sea ocean
  (`OceanCascades4F32` at 4 × 128² in `crates/simbiguity-waves/src/cascades4.rs`
  and `simbiguity_waves_wasm.mt.wasm`) now steps all four cascades in parallel
  through `Executor` / `ThreadPool`, bit-identical to one thread, cutting the
  Chromium sea step from ~7.2 ms (1 thread) to ~3.1 ms (4 threads, ~2.4×) and
  bringing browser ratios down to ~3–4× (ceilings tightened from 75 to 25 in
  `site/bench-budget.txt`). The `f64` `OceanCascades` engine
  (`crates/simbiguity-waves/src/cascades.rs`) also supports `Executor` /
  `ThreadPool` bit-identical parallel stepping with banded 2D inverse FFTs and
  fused phasor rotation: `ocean_256_step_cost` pins 3 × 256² native steps
  `<= 2.0 ms` (p99 and max via `FramePacingStats`), while `ocean_256_step_ratio`
  continues to guard serial 3 × 256² `f64` regressions via a same-run ratio
  against the throughput reference loop.

## Layout

The crate layers and their rules are in `ARCHITECTURE.md` and enforced by
`repo-rules/src/architecture_tests.rs` (`cargo test -p repo-rules`); a new crate
must be added to its layer table. Start a new engine with `cargo xtask new-engine <name>`.

- `crates/simbiguity`: umbrella crate re-exporting engines behind features.
- `crates/simbiguity-<engine>`: one engine per crate; `*-wasm` crates are its
  browser bridge.
- `site/`: the static GitHub Pages site (demos + status page), served locally by
  codeyam's preview. Built WASM goes to `site/pkg/` (gitignored).
