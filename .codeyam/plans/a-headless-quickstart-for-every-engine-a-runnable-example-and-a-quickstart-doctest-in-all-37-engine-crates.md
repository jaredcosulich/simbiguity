---
title: "A headless quickstart for every engine: a runnable example and a Quickstart doctest in all 37 engine crates"
mode: backend
createdAt: "2026-12-15T13:49:33Z"
source: manual
---

## Summary

A Rust programmer who finds one simbiguity engine, say `simbiguity-glaciers`, has no runnable starting point in that crate. The only examples in the workspace are the three multi-engine worlds in `crates/simbiguity/examples/` (`room_with_a_falling_book.rs`, `drop_table.rs`, `clockwork.rs`). They need the umbrella with several features turned on. Not one of the 37 engine crates has an `examples/` directory, and only `simbiguity-circuits` has a crate-level doctest (an Ohm's-law snippet in `src/lib.rs` without a `# Quickstart` heading). This plan gives **every engine crate** two things:

- A headless `examples/<engine>_quickstart.rs`. It builds the smallest meaningful simulation, steps it (or evaluates it, for the calculator engines), queries it and prints a few numbers next to a hand-computed textbook answer. It uses nothing but the crate and its existing path dependencies.
- A `//! # Quickstart` doctest at the top of `lib.rs` that asserts the same answer, so it appears on docs.rs and runs under `cargo test`.

A repo-rules test makes both mandatory for every engine, now and for every engine added later. After this lands, `cargo run -p simbiguity-wildfire --example wildfire_quickstart` prints a Rothermel spread rate a learner can check by hand.

## Key Decisions

- **The 37 engine crates are exactly the crates with `Layer::Engine` in `LAYER_TABLE` (`repo-rules/src/architecture_tests.rs`).** The test derives the list from that table, so a new engine is covered with no extra list to edit. Today they are:
  `simbiguity-aeolian`, `simbiguity-audio`, `simbiguity-bioelectric`, `simbiguity-chemistry`, `simbiguity-ciphers`, `simbiguity-circuits`, `simbiguity-epidemics`, `simbiguity-flocks`, `simbiguity-fluids`, `simbiguity-glaciers`, `simbiguity-hemodynamics`, `simbiguity-lava`, `simbiguity-learn`, `simbiguity-life`, `simbiguity-lightning`, `simbiguity-locomotion`, `simbiguity-moisture`, `simbiguity-morphogenesis`, `simbiguity-neurons`, `simbiguity-optics`, `simbiguity-perception`, `simbiguity-physics`, `simbiguity-plants`, `simbiguity-puzzle`, `simbiguity-quakes`, `simbiguity-rhythms`, `simbiguity-rivers`, `simbiguity-sky`, `simbiguity-snow`, `simbiguity-stigmergy`, `simbiguity-terrain`, `simbiguity-thermal`, `simbiguity-turbid`, `simbiguity-waves`, `simbiguity-weather`, `simbiguity-wildfire`, `simbiguity-wind`.
  Foundation, Runtime, Presentation and View crates are out of scope for the rule; it can be widened later.
- **Zero new dependencies, not even dev-dependencies.** An example may use only its own crate plus that crate's existing `[dependencies]` (always `simbiguity-math` and/or `simbiguity-core`, sometimes `simbiguity-materials`, `simbiguity-colour`, `simbiguity-geometry` or `simbiguity-signals`). This shows the engine is usable on its own and keeps the architecture graph unchanged: the coupling examples stay in the umbrella. `println!` works because an example is its own binary linked against `std`, even when the library is `#![no_std]`.
- **"Step" follows the engine's real contract.** Stepped engines build the sim, call `Simulation::step` from `simbiguity-core` a fixed number of times, take a `Snapshot`, and query it. The seven calculator or harness engines listed in `NOT_STEPPED` (`bioelectric`, `ciphers`, `audio`, `sky`, `optics`, `puzzle`, `turbid`) evaluate their formulas instead. The `puzzle` quickstart defines a 10-line counter `Simulation` inside the example, using `simbiguity-core`, its only dependency, so it shows the harness checking a goal.
- **Each example checks itself under `cargo test` with `[[example]] test = true`.** This is cheaper than the umbrella's `tests/examples.rs` `#[path]` include trick, which needs one more file per crate. Each example is split into `fn run() -> Quickstart` (the numbers) and `fn main()` (prints them), with a `#[cfg(test)] mod tests` that holds one `///`-described test asserting the hand-computed value. `cargo test --workspace` already builds every example, because Cargo compiles examples during `cargo test` to make sure they build. `cargo clippy --workspace --all-targets -D warnings` lints them in both `scripts/check-all.sh` and the editor's clippy partition. With `test = true`, the example's tests also run in the existing `cargo test --workspace --no-fail-fast` partition, so no CI change is needed.
  - Considered: running each example in `scripts/check-all.sh` (`cargo run --example …` × 37). Rejected: it adds 37 link-and-run steps, and the `test = true` test proves the same numbers.
- **The quickstart doctest is a real, asserting doctest.** It goes under a `//! # Quickstart` heading in `lib.rs`, and its code fence is plain ```` ``` ```` (not `text`, `ignore` or `no_run`) with at least one `assert!`. It mirrors the example in 5–15 lines and links to it (`See examples/<engine>_quickstart.rs`). `RUSTDOCFLAGS="-D warnings" cargo doc --workspace` in `check-extra.sh` already catches a broken doc block.
- **Every quickstart prints a textbook number next to the engine's answer**, following the house style ("Prefer textbook examples with hand-computed answers"). Where an engine already has a worked-example test, the quickstart reuses that test's scenario and value, so the docs and the tests stay one source of truth.
- **No duplication with the completed `rust-api-ready-for-outside-programs-docs-shared-habits-examples-and-versioning` plan.** That plan promised multi-engine worlds in the umbrella (`room_with_a_falling_book.rs`, run by `check-all.sh`), `#![deny(missing_docs)]`, API habits and versioning. It did not promise per-engine examples or quickstart doctests, and this plan leaves its examples untouched.

## Implementation

### 1. The rule, as a repo-rules test

**New file**: `repo-rules/src/quickstart_tests.rs` (new)

Read every crate whose `layer_of` is `Engine` (shared from `architecture_tests.rs`: move `Layer`, `LAYER_TABLE` and `layer_of` out of the `#[cfg(test)]` module into a small `pub(crate) mod layers` so both test files use one table). For each engine it requires:
- at least one `examples/*.rs`;
- an `examples/<short>_quickstart.rs` (short name = crate name without `simbiguity-`) declared in `Cargo.toml` as `[[example]] name = "<short>_quickstart"` with `test = true`;
- a `//! # Quickstart` heading in `src/lib.rs`, followed before the next heading by a plain ```` ``` ```` fence (no `ignore`, `no_run`, `text` or `compile_fail`) that contains `assert`;
- an example that uses only crates listed in the engine's own `[dependencies]` (checked from its `use` lines against `crate::dependencies`).

It reports one readable line per gap, naming the crate and the fix. Fixture tests break each rule once against a healthy baseline, the same way as `engine(...)` fixtures in `architecture_tests.rs`. Register it in `repo-rules/src/lib.rs`. In `ARCHITECTURE.md` "Adding a new engine crate", add the step "write `examples/<name>_quickstart.rs` and a `# Quickstart` doctest".

### 2. Shape of a quickstart, written first for three reference engines

**New file**: `crates/simbiguity-circuits/examples/circuits_quickstart.rs` (new)

A 6 V battery across a 3 Ω and a 6 Ω resistor in parallel. It prints the branch currents 2.0 A and 1.0 A and the battery current 3.0 A, each next to `I = V / R`, and has a test asserting all three to 1e-12. Add `[[example]] name = "circuits_quickstart"` with `test = true` to `crates/simbiguity-circuits/Cargo.toml`. In `crates/simbiguity-circuits/src/lib.rs`, put the existing Ohm's-law doctest under a `# Quickstart` heading.

**New file**: `crates/simbiguity-epidemics/examples/epidemics_quickstart.rs` (new)

Uses `final_size(2.0)` (the Kermack–McKendrick root of z = 1 − e^(−2z), ≈ 0.7968) and steps the deterministic `Seir` model to the end of the outbreak, printing both and the herd-immunity threshold 1 − 1/R₀ = 0.5.

**New file**: `crates/simbiguity-optics/examples/optics_quickstart.rs` (new)

A calculator engine: `ThinLens::new(0.05)?.image(0.10)?` (object at 2f). It prints image distance 0.10 m and magnification −1, from the thin-lens equation 1/f = 1/u + 1/v.

These three set the template: a module `//!` header in the same style as `crates/simbiguity/examples/clockwork.rs` (what it shows, the textbook answer, the `cargo run -p … --example …` line), then `run`, `main` and `tests`.

### 3. Quickstarts for the remaining 34 engines

**New file**: `crates/simbiguity-<engine>/examples/<engine>_quickstart.rs` (new, one per engine)

Each follows the template, with its `[[example]]` entry and `# Quickstart` doctest. Scenarios reuse each crate's existing worked-example tests:
- **chemistry**: `remaining_after(rate_from_half_life(10.0), 10.0)` = 0.5.
- **ciphers**: `encipher("HELLO", 3)` = `"KHOOR"`, round-tripped with `decipher`.
- **waves**: a `WaveString` whose `fundamental()` equals v / 2L.
- **thermal**: Newton cooling of a cup of tea, T(τ) = T_room + ΔT/e.
- **physics**: free fall for 1 s from rest, about 4.905 m.
- **neurons**: a leaky integrate-and-fire neuron's analytic interspike interval.
- **life**: Lotka–Volterra with the equilibrium (γ/δ, α/β) held fixed.
- **sky**: solar elevation at local solar noon on an equinox, 90° − latitude.
- **perception**: Weber fraction ΔI/I held constant.
- **rhythms**: Kuramoto with K below K_c = 2/(πg(0)), so order parameter r stays small.
- **puzzle**: a counter `Simulation` meeting a goal after N steps.
- **wildfire**: a Rothermel no-wind, no-slope spread rate for fuel model 1.
- **glaciers**: an isothermal slab's Glen's-law surface velocity.
- **The other 21** (`aeolian`, `audio`, `bioelectric`, `flocks`, `fluids`, `hemodynamics`, `lava`, `learn`, `lightning`, `locomotion`, `moisture`, `morphogenesis`, `plants`, `quakes`, `rivers`, `snow`, `stigmergy`, `terrain`, `turbid`, `weather`, `wind`): take their scenario and value from the crate's existing acceptance or worked-example test, with that test's name cited in the example's header.

Each example finishes in well under a second in a dev build. A grid engine uses its smallest preset grid (for example 32²), not a demo-sized one.

### 4. Make a quickstart easy to find

**File**: `README.md`

Under "Use it from your own Rust program", add one line: "Every engine has a headless quickstart: `cargo run -p simbiguity-<engine> --example <engine>_quickstart`". **File**: `crates/simbiguity/src/lib.rs`: in the umbrella's feature list doc, link each feature to its engine's quickstart doctest (an intra-doc link to `simbiguity_<engine>`), and let `cargo doc -D warnings` catch dangling links.

### 5. Changelog and per-entry files

**New file**: `changelog.d/engine-quickstarts.md` (new)

A fragment under *Added*. No `api/*.txt` listing changes, because examples and docs are not public items. No new crates, so no layer-table, umbrella-feature, capabilities, `site/pkg-budget/` or `timing-inventory.toml` entries are needed; examples assert no timing.

## Reused existing code

- `LAYER_TABLE`, `layer_of`, `NOT_STEPPED`, `CrateFacts` and the `engine(...)` fixture pattern in `repo-rules/src/architecture_tests.rs`: where the engine list and the stepped/calculator split come from.
- `dependencies(manifest)` and `crate_dirs(root)` in `repo-rules/src/lib.rs`: for the "example uses only the crate's own deps" check.
- `scan` / `comment_above` in `repo-rules/src/test_descriptions.rs`: already enforce a `///` above every `#[test]`. The new example tests are picked up there, so they need learner-facing descriptions.
- `Simulation` and `Snapshot` in `crates/simbiguity-core/src/simulation.rs`: the contract every stepped quickstart drives.
- `Circuit::new`, `add_battery`, `add_resistor` and `solve` in `crates/simbiguity-circuits/src/lib.rs` (its existing Ohm's-law doctest); `final_size` and `Seir` in `crates/simbiguity-epidemics/src/lib.rs`; `ThinLens::new` / `ThinLens::image` in `crates/simbiguity-optics/src/lens.rs`; `half_life`, `rate_from_half_life` and `remaining_after` in `crates/simbiguity-chemistry/src/rates.rs`; `encipher` / `decipher` in `crates/simbiguity-ciphers/src/shift.rs`; `WaveString::new` / `fundamental` in `crates/simbiguity-waves/src/string.rs`.
- `crates/simbiguity/examples/clockwork.rs` (header style) and `crates/simbiguity/tests/examples.rs` (examples that test themselves): the patterns being copied.
- Existing-implementation survey: per-engine examples or quickstart doctests: nothing equivalent exists. 0 of 37 engine crates have an `examples/` directory. 1 of 37 (`simbiguity-circuits`) has a crate-level doctest, and none has a `# Quickstart` section. The only examples are the three umbrella worlds, and only `room_with_a_falling_book` is run by `scripts/check-all.sh` / `scripts/check-extra.sh`.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `every_engine_has_a_quickstart_example` | 0 of 37 missing | exact | required | engine list derived from `LAYER_TABLE`; today 37 missing |
| `every_engine_has_a_quickstart_doctest` | 0 of 37 missing | exact | required | plain fence under `//! # Quickstart` containing `assert` |
| `quickstart_examples_use_only_their_crates_dependencies` | 0 violations | exact | required | no new deps, no engine-to-engine `use` |
| `an_engine_without_a_quickstart_fails` | 2 violations | exact | required | fixture engine missing both the example and the doctest |
| `an_ignored_quickstart_doctest_fails` | 1 violation | exact | required | fixture with ```` ```ignore ```` |
| `parallel_resistors_split_current_by_ohms_law` | 2.0 A, 1.0 A, 3.0 A | ±1e-12 | required | circuits quickstart: 6 V across 3 Ω ∥ 6 Ω |
| `r0_two_infects_about_eighty_percent` | 0.7968 | ±1e-4 | required | epidemics quickstart: root of z = 1 − e^(−2z) |
| `object_at_two_f_images_at_two_f_inverted` | 0.10 m, magnification −1 | ±1e-12 | required | optics quickstart: f = 0.05 m, u = 0.10 m |
| `one_half_life_leaves_half` | 0.5 | ±1e-12 | required | chemistry quickstart: t = t½ = 10 s |
| `caesar_shift_three_enciphers_hello` | 5 letters = `KHOOR` | exact | required | ciphers quickstart, round-trips via `decipher` |
| `quickstart_runtime_each` | <= 1.0 | — | advisory | seconds, dev build; keep examples tiny; not a timing test, so no inventory entry |

## Scenarios to Demonstrate

- `cargo run -p simbiguity-circuits --example circuits_quickstart` prints the two branch currents and the battery current, each beside `I = V / R`.
- `cargo run -p simbiguity-epidemics --example epidemics_quickstart` prints the final epidemic size 0.797 for R₀ = 2 and the 50% herd-immunity threshold.
- The docs.rs/`cargo doc` page for `simbiguity-optics` opens with a Quickstart section whose thin-lens snippet is a passing doctest.
- Deleting `crates/simbiguity-glaciers/examples/glaciers_quickstart.rs` makes `cargo test -p repo-rules` fail with "simbiguity-glaciers has no examples/glaciers_quickstart.rs", and adding `use simbiguity_terrain` to the wildfire quickstart fails the dependency check.
- `cargo test --workspace` runs all 37 quickstart tests, and they show on the engine status page with their learner-facing descriptions.