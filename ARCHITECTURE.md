# Architecture

simbiguity is a family of small crates, each one small enough to read in an
afternoon and usable on its own. That only stays true if the crates depend on
each other in a disciplined way, so the crates are arranged in **layers**, and
a crate may only use crates from the layers allowed below it.

The rules on this page are enforced by a test,
`the_real_crate_graph_obeys_the_architecture` in
[`repo-rules/src/architecture_tests.rs`](repo-rules/src/architecture_tests.rs).
If you break one, `cargo test -p repo-rules` fails and names the crate, the
dependency and the rule. **The test is the source of truth**; this page
explains why the rules exist.

## The layers

```text
  7  Umbrella       `simbiguity` re-exports engines, presentation and views behind features
                         │ (may use 1–5)
  6  Bridges        *-wasm: the browser ABI. Nothing depends on a bridge.
                         │ (may use 1–5)
  5  Views & games  *-view, circuits-puzzle: one engine family + presentation
                         │ (may use 1–4)
       ┌─────────────────┴─────────────────┐
  3  Engines                           4  Presentation
     aeolian, audio, aurora, avalanche,  render, reference, anim, plot, props, texture
     bioelectric, chemistry, ciphers,    (may use 1, 2 and each other)
     circuits, epidemics, evolution,     never an engine
     films, flocks, fluids, glaciers, groundwater,
     hemodynamics, hurricanes, ice, lava, learn,
     life, lightning, locomotion, moisture,
     morphogenesis, neurons, optics, orbits,
     perception, physics, plants, puzzle, quakes,
     rhythms, rivers, sky, snow, stigmergy, surf,
     terrain, thermal, turbid, waves, weather,
     wildfire, wind
     (may use 1 and 2 only;
      never each other)
       └─────────────────┬─────────────────┘
  2  Runtime        core: Simulation contract, fixed clock, seeded RNG
                         │
  1  Foundation     math, geometry (the shared mesh), materials (cited data),
                    colour (spectra, pigments, paint), signals (filters, spectra, synchrony)
```

Every crate under `crates/`, by layer:

| Layer | Crates | May depend on |
| --- | --- | --- |
| 1 Foundation | `simbiguity-math`, `simbiguity-geometry`, `simbiguity-materials`, `simbiguity-colour`, `simbiguity-signals` | foundation |
| 2 Runtime | `simbiguity-core` | foundation |
| 3 Engines | `simbiguity-aeolian`, `simbiguity-audio`, `simbiguity-aurora`, `simbiguity-avalanche`, `simbiguity-bioelectric`, `simbiguity-chemistry`, `simbiguity-ciphers`, `simbiguity-circuits`, `simbiguity-epidemics`, `simbiguity-evolution`, `simbiguity-films`, `simbiguity-flocks`, `simbiguity-fluids`, `simbiguity-glaciers`, `simbiguity-groundwater`, `simbiguity-hemodynamics`, `simbiguity-hurricanes`, `simbiguity-ice`, `simbiguity-lava`, `simbiguity-learn`, `simbiguity-life`, `simbiguity-lightning`, `simbiguity-locomotion`, `simbiguity-moisture`, `simbiguity-morphogenesis`, `simbiguity-neurons`, `simbiguity-optics`, `simbiguity-orbits`, `simbiguity-perception`, `simbiguity-physics`, `simbiguity-plants`, `simbiguity-puzzle`, `simbiguity-quakes`, `simbiguity-rhythms`, `simbiguity-rivers`, `simbiguity-sky`, `simbiguity-snow`, `simbiguity-stigmergy`, `simbiguity-surf`, `simbiguity-terrain`, `simbiguity-thermal`, `simbiguity-turbid`, `simbiguity-waves`, `simbiguity-weather`, `simbiguity-wildfire`, `simbiguity-wind` | foundation, runtime |
| 4 Presentation | `simbiguity-render`, `simbiguity-reference`, `simbiguity-anim`, `simbiguity-plot`, `simbiguity-props`, `simbiguity-texture` | foundation, runtime, presentation |
| 5 Views & games | `simbiguity-circuits-view`, `simbiguity-physics-view`, `simbiguity-circuits-puzzle` | layers 1–4 |
| 6 Bridges | `simbiguity-aeolian-wasm`, `simbiguity-audio-wasm`, `simbiguity-aurora-wasm`, `simbiguity-avalanche-wasm`, `simbiguity-bioelectric-wasm`, `simbiguity-chemistry-wasm`, `simbiguity-ciphers-wasm`, `simbiguity-circuits-view-wasm`, `simbiguity-circuits-wasm`, `simbiguity-colour-wasm`, `simbiguity-epidemics-wasm`, `simbiguity-evolution-wasm`, `simbiguity-films-wasm`, `simbiguity-fireflies-wasm`, `simbiguity-flocks-wasm`, `simbiguity-fluids-wasm`, `simbiguity-frame-wasm`, `simbiguity-glaciers-wasm`, `simbiguity-groundwater-wasm`, `simbiguity-hemodynamics-wasm`, `simbiguity-house-wasm`, `simbiguity-hurricanes-wasm`, `simbiguity-ice-wasm`, `simbiguity-lava-wasm`, `simbiguity-learn-wasm`, `simbiguity-life-wasm`, `simbiguity-lightning-wasm`, `simbiguity-locomotion-wasm`, `simbiguity-materials-wasm`, `simbiguity-moisture-wasm`, `simbiguity-morphogenesis-wasm`, `simbiguity-neurons-wasm`, `simbiguity-optics-wasm`, `simbiguity-orbits-wasm`, `simbiguity-perception-wasm`, `simbiguity-physics-wasm`, `simbiguity-plants-wasm`, `simbiguity-quakes-wasm`, `simbiguity-render-wasm`, `simbiguity-rhythms-wasm`, `simbiguity-rivers-wasm`, `simbiguity-signals-wasm`, `simbiguity-sky-wasm`, `simbiguity-snow-wasm`, `simbiguity-stigmergy-wasm`, `simbiguity-surf-wasm`, `simbiguity-terrain-wasm`, `simbiguity-thermal-wasm`, `simbiguity-turbid-wasm`, `simbiguity-walk-wasm`, `simbiguity-waves-wasm`, `simbiguity-weather-wasm`, `simbiguity-wildfire-wasm`, `simbiguity-wind-wasm` | layers 1–5 |
| 7 Umbrella | `simbiguity` | layers 1–5 |

A crate's layer comes from its name when the name says it (`-wasm` is
always a bridge, `-view` always a view) and from `LAYER_TABLE` in the test
for everything else.

## Why each rule exists

- **Zero external dependencies.** simbiguity is for learning. Every line a
  simulation runs on is in this repository, documented and tested, with
  nothing hidden behind a crate you can't read.
- **Engines never see rendering.** A circuit or a pendulum must run in a
  headless test, on a server, or in a puzzle checker. Rendering and
  animation *read* simulation output; simulation never reads them.
- **Engines never depend on each other.** Each engine can be imported alone.
  When two engines meet (a bulb that heats a room, wind that pushes a
  pendulum), the code that uses both passes plain numbers between them:
  a power in watts, a force in newtons. Neither engine knows about the other.
- **Shapes are shared, not copied.** A room is drawn by the renderer,
  collided with by physics and measured by acoustics. Its mesh, boxes,
  rays and BVH live in the foundation crate `simbiguity-geometry`, so every
  engine and the renderer accept the same `TriMesh` and a world is loaded
  once. Units, axes and winding are written down in
  [`CONVENTIONS.md`](CONVENTIONS.md).
- **Presentation never depends on an engine.** The renderer draws meshes and
  lights, not circuits. Turning one engine's state into pictures is the job
  of a `-view` crate, which is where engine and presentation meet.
- **Nothing depends on a bridge.** Each `-wasm` crate is its own `.wasm`
  file with its own exports. Linking one bridge into another would
  duplicate exports and couple two demos together.
- **`#![no_std]` everywhere except bridges**, so every engine runs in
  WebAssembly and on small devices. Bridges may use `std`.
- **Every engine and presentation crate has a `capabilities.toml`** (it
  feeds the public engine status page) and **a feature on the umbrella
  crate**, so `simbiguity` with the right feature reaches every engine.

## API habits

Outside programs (a game, a lesson, a server) use several engines at
once. They should only have to learn one way of working, so every crate
follows the same habits:

- **`new` plus small builders.** `World::new()`, `Circuit::new()`,
  `ThermalNetwork::new()` make an empty thing; `add_*` methods and
  `with_*` builders fill it in.
- **One error enum per crate.** Every fallible call returns the crate's own
  `pub enum …Error` (`PhysicsError`, `CircuitError`, `ThermalError`, …),
  re-exported from its `lib.rs`. Every engine crate denies
  `clippy::unwrap_used` in non-test code; no panics on bad input when a
  `try_*` form can return an error instead.
- **Ids are newtypes, not bare `usize`.** `ComponentId`, `NodeId`, `LinkId`,
  `ParticleId`, `BodyId`, `JointId`, `RoomId`, `PortalId`, `WellId`, and the
  other handle types across every engine crate can't be mixed up with each
  other or with a count. Each wraps `usize` with `pub const fn index(self) -> usize`
  for callers that want the underlying slot index.
- **Engines implement `Simulation` and `Snapshot`** from `simbiguity-core`:
  fixed-step `step(dt)`, `apply(input)`, `state()`, and exact `Snapshot`
  save/restore. That is what lets a program step several engines together on
  one `Lockstep` clock and replay or rewind them cleanly. The exceptions are
  engines with nothing to step: `simbiguity-audio`, `simbiguity-bioelectric`,
  `simbiguity-ciphers`, `simbiguity-optics`, `simbiguity-sky` and
  `simbiguity-turbid` are calculators, and `simbiguity-puzzle` is a harness
  over other engines.
- **SI units**, in the name or the doc comment, as listed in
  [`CONVENTIONS.md`](CONVENTIONS.md).
- **Every public item is documented**: each crate has
  `#![deny(missing_docs)]`, and `cargo doc` runs with warnings as errors in
  `scripts/check-all.sh`.

`cargo test -p repo-rules` checks the mechanical habits
(`every_crate_denies_missing_docs`,
`every_engine_has_an_error_enum_and_implements_simulation`, including
`Snapshot` coverage, `clippy::unwrap_used` denial, and the rule that engine
`add_*` constructors return typed `*Id` newtypes rather than bare `usize`);
the exceptions are listed, with reasons, in `NOT_STEPPED`, `NO_ERRORS`, and
`ADD_RETURNS_COUNT` in
[`repo-rules/src/architecture_tests.rs`](repo-rules/src/architecture_tests.rs).

**Combining engines happens in your program.** This repository stays a set
of building blocks. The shared 2D field-sampling vocabulary in
`simbiguity_core::field` (`ScalarField2`, `VectorField2`, `GridField2`,
`VectorGrid2`, `from_fn`, `rasterize`) lets engines exchange spatial fields
without depending on each other. See [`docs/coupling.md`](docs/coupling.md)
for the grid convention and five worked recipes (including Recipe 5's
fixed-step multi-engine schedule in
[`weather_coupling.rs`](crates/simbiguity-render-wasm/src/weather_coupling.rs)),
and the tested examples
[`room_with_a_falling_book.rs`](crates/simbiguity/examples/room_with_a_falling_book.rs),
[`valley_fire.rs`](crates/simbiguity/examples/valley_fire.rs), and
[`coupling_recipes.rs`](crates/simbiguity/examples/coupling_recipes.rs):
load geometry or terrain once, step engines together, and pass plain numbers
or `ScalarField2`/`VectorField2` views between them.

**The public surface is listed** in `api/<crate>.txt` and checked by a test,
so any change to it is visible in review; [`CHANGELOG.md`](CHANGELOG.md)
explains the versioning promise.

## Adding a new engine crate

1. Create `crates/simbiguity-<name>/` with `#![no_std]` and path dependencies
   on `simbiguity-math` and/or `simbiguity-core` only.
2. Add it to `LAYER_TABLE` in `repo-rules/src/architecture_tests.rs` (a `-wasm`
   or `-view` crate is placed by its name and needs no entry).
3. Add it to the layer diagram and table on this page, in backticks.
4. Add a `<name>` feature to `crates/simbiguity/Cargo.toml` (and its `std`
   pass-through) and re-export it in `crates/simbiguity/src/lib.rs`.
5. Write its `capabilities.toml`.
6. If it needs the browser, give it its own `simbiguity-<name>-wasm` bridge
   rather than adding exports to an existing one.
7. Give it `#![deny(missing_docs)]`, its own error enum and a `Simulation`
   impl (see [API habits](#api-habits)), add its common types to
   `simbiguity::prelude`, run `cargo run -p xtask -- public-api` to write
   `api/simbiguity-<name>.txt`, and note it under *Unreleased* in
   `CHANGELOG.md`.
8. Write `examples/<name>_quickstart.rs` (declared in `Cargo.toml` with
   `[[example]] name = "<name>_quickstart"` and `test = true`, with
   `"examples/**"` in `include`) and a runnable `//! # Quickstart` doctest in
   `src/lib.rs`.
9. It is published automatically; give its manifest the publish metadata
   (`cargo test -p repo-rules publish` says what is missing) and run
   `cargo run -p xtask -- crate-readmes`.

Run `cargo test -p repo-rules`; until every step is done it tells you which one
is missing.

## Test ownership

A test reads only files inside its own crate or folder so incremental test
selection always knows which tests an edit owes. Any Rust `include_str!` or
`include_bytes!` that intentionally crosses out of its crate must be
allowlisted in `OUT_OF_CRATE_INCLUDES` in
[`repo-rules/src/repo_hygiene_tests.rs`](repo-rules/src/repo_hygiene_tests.rs) and
declared on the owning crate's test partition. Plain Node tests under `site/`
read only `site/` sources (never `site/pkg/` or files outside `site/`); Node
tests that load compiled `.wasm` binaries or cross-repo fixtures live in
`site/integration/` under the `node-wasm` partition. Both rules are enforced
by `include_targets_stay_inside_their_crate` and
`node_tests_read_only_site_sources` in `cargo test -p repo-rules`.
