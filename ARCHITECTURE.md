# Architecture

simbiguity is a family of small crates, each one small enough to read in an
afternoon and usable on its own. That only stays true if the crates depend on
each other in a disciplined way, so the crates are arranged in **layers**, and
a crate may only use crates from the layers allowed below it.

The rules on this page are enforced by a test,
`the_real_crate_graph_obeys_the_architecture` in
[`xtask/src/architecture_tests.rs`](xtask/src/architecture_tests.rs).
If you break one, `cargo test -p xtask` fails and names the crate, the
dependency and the rule. **The test is the source of truth**; this page
explains why the rules exist.

## The layers

```text
  7  Umbrella       `simbiguity` re-exports engines and presentation behind features
                         │ (may use 1–4)
  6  Bridges        *-wasm: the browser ABI. Nothing depends on a bridge.
                         │ (may use 1–5)
  5  Views & games  *-view, circuits-puzzle: one engine family + presentation
                         │ (may use 1–4)
       ┌─────────────────┴─────────────────┐
  3  Engines                           4  Presentation
     audio, circuits, fluids,             render, anim, plot, texture
     physics, puzzle, sky, thermal,       (may use 1, 2 and each other)
     waves, weather                       never an engine
     (may use 1 and 2 only;
      never each other)
       └─────────────────┬─────────────────┘
  2  Runtime        core: Simulation contract, fixed clock, seeded RNG
                         │
  1  Foundation     math, geometry (the shared mesh), materials (cited data)
```

Every crate under `crates/`, by layer:

| Layer | Crates | May depend on |
| --- | --- | --- |
| 1 Foundation | `simbiguity-math`, `simbiguity-geometry`, `simbiguity-materials` | foundation |
| 2 Runtime | `simbiguity-core` | foundation |
| 3 Engines | `simbiguity-audio`, `simbiguity-circuits`, `simbiguity-fluids`, `simbiguity-physics`, `simbiguity-puzzle`, `simbiguity-sky`, `simbiguity-thermal`, `simbiguity-waves`, `simbiguity-weather` | foundation, runtime |
| 4 Presentation | `simbiguity-render`, `simbiguity-anim`, `simbiguity-plot`, `simbiguity-texture` | foundation, runtime, presentation |
| 5 Views & games | `simbiguity-circuits-view`, `simbiguity-physics-view`, `simbiguity-circuits-puzzle` | layers 1–4 |
| 6 Bridges | `simbiguity-circuits-wasm`, `simbiguity-circuits-view-wasm`, `simbiguity-physics-wasm`, `simbiguity-render-wasm`, `simbiguity-house-wasm`, `simbiguity-thermal-wasm`, `simbiguity-waves-wasm`, `simbiguity-audio-wasm`, `simbiguity-walk-wasm`, `simbiguity-fluids-wasm` | layers 1–5 |
| 7 Umbrella | `simbiguity` | layers 1–4 |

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

## Adding a new engine crate

1. Create `crates/simbiguity-<name>/` with `#![no_std]` and path dependencies
   on `simbiguity-math` and/or `simbiguity-core` only.
2. Add it to `LAYER_TABLE` in `xtask/src/architecture_tests.rs` (a `-wasm`
   or `-view` crate is placed by its name and needs no entry).
3. Add it to the layer diagram and table on this page, in backticks.
4. Add a `<name>` feature to `crates/simbiguity/Cargo.toml` (and its `std`
   pass-through) and re-export it in `crates/simbiguity/src/lib.rs`.
5. Write its `capabilities.toml`.
6. If it needs the browser, give it its own `simbiguity-<name>-wasm` bridge
   rather than adding exports to an existing one.

Run `cargo test -p xtask`; until every step is done it tells you which one
is missing.
