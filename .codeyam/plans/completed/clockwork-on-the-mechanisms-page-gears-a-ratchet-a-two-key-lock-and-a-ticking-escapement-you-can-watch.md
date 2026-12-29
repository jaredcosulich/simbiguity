---
title: "Clockwork on the Mechanisms page: gears, a ratchet, a two-key lock and a ticking escapement you can watch"
mode: ui
createdAt: "2026-12-27T11:06:50Z"
source: manual
---

## Summary

`simbiguity-physics` can build a 21:9 gear pair, a ratchet that holds against 5 N·m, a five-lever lock that the wrong key cannot open, and a seconds pendulum ticking an anchor escapement. Its tests check each one against the textbook answer. A learner never sees any of them. The only place they run is a terminal example (`cargo run -p simbiguity --example clockwork`). The Mechanisms page shows a door, a drawer, a lever, a lamp, a sash window and an Atwood machine, which is the earlier joints work. The mechanisms plan's "Model card and demo" step (a gear train, a ratchet, a lock with two keys and a pendulum clock movement) was left unbuilt. This plan adds a clockwork bench to the Mechanisms page. Each mechanism moves in 3D and has a readout beside it with the number the textbook predicts.

## Investigation

- Engine: `crates/simbiguity-physics/src/mechanism_scenes.rs` already builds the five scenes the example prints. They are `gear_pair_turns`, `ratchet_holds`, `keys` with `try_key`, `counterweighted_lever_acceleration` and `clock_ticks`, which return `GearRun`, `RatchetRun`, `LockRun` and `ClockRun`. The couplings are `Coupling::gear_pair`, `Coupling::ratchet` and `Coupling::escapement` in `crates/simbiguity-physics/src/mechanisms.rs`, and `Escapement` / `ClockMovement` in `crates/simbiguity-physics/src/escapement.rs`.
- Example: `crates/simbiguity/examples/clockwork.rs` prints each result next to its textbook value (21/9 = 2⅓; ratchet slip under back-torque; wrong key stopped by the stump; seconds pendulum 0.994 m).
- Page: `site/demos/mechanisms/state.js` `PRESET` lists `start`, `door-closing`, `locked-pushed`, `unlocked`, `drawer-out`, `lamp-swinging`, `atwood`, `sash-raised`, `sash-broken` and `block-and-tackle`. `mechanisms.js` `ACTION` lists door, lock, drawer, lever, lamp, atwood, sash, sash-break and tackle. There are no gears, ratchet, lever-lock keys or escapement. `grep -rln "gear\|escapement\|ratchet" site/demos/` finds nothing.
- View: `crates/simbiguity-physics-view/src/mechanisms.rs` with `crates/simbiguity-physics-view/src/mechanisms/room.rs` (576 lines, already over the 500-line budget) and `crates/simbiguity-physics-view/src/mechanisms/controls.rs` (`Action`, `Preset`, `Readouts`). Bridge: `crates/simbiguity-physics-wasm/src/mechanisms.rs` (`physics_mech_*` exports).
- `crates/simbiguity-physics/capabilities/mechanisms.toml` has no `demo =` line, so its model card links to no page.
- The unbuilt step is recorded in `.codeyam/plans/completed/mechanisms-gears-ratchets-latches-lever-locks-and-clock-escapements.md`, section "4. Model card and demo".

## Key Decisions

- **A bench in the same room, in a new view file.** Add the clockwork pieces on a workbench in the existing Mechanisms room, built in a new `mechanisms/clockwork.rs`. `room.rs` is already over budget and must not grow. Each piece runs the engine's own scene builder, so the demo and the tests cannot disagree.
- **Each mechanism gets one action and one preset:** turn the crank (gears), wind and release the pawl (ratchet), try the right key or the wrong key (lock), and start the clock. The readouts show the engine's number beside the textbook one. Examples: "follower 2.333 turns per turn (21/9)", "slipped 0.3 mrad under 5 N·m", "stopped: lever 3 is 1 mm out of its gate", "tick every 1.000 s (2π√(L/g) = 1.000 s)".
- **Reuse the existing ABI shape.** Extend `Action` and `Preset` with new indices, rather than adding a second family of exports.
- **Link the model card:** add `demo = "demos/mechanisms/"` to `mechanisms.toml`.

## Implementation

### 1. Clockwork bench in the view

**New file**: `crates/simbiguity-physics-view/src/mechanisms/clockwork.rs`

Build the gear pair, ratchet, lock with its two keys, and escapement from `mechanism_scenes`, as meshes on a bench. Gear teeth, the pawl, the levers and the pendulum must be legible at the default camera. Use the lathe and box helpers already used for the room's props.

### 2. Actions, presets and readouts

**File**: `crates/simbiguity-physics-view/src/mechanisms/controls.rs`

Add `Action` variants (crank, wind, release-pawl, right-key, wrong-key, start-clock), presets (`gears-turning`, `ratchet-held`, `wrong-key-stopped`, `clock-ticking`) and the readouts listed above.

### 3. Page wiring

**File**: `site/demos/mechanisms/state.js`

Add the new preset names to `PRESET`, the new actions to `ACTION` in `site/demos/mechanisms/mechanisms.js`, buttons in `controls.js`, and readout lines in `readouts.js`. Each JS file keeps its `.test.js` coverage.

### 4. Model card link and blurb

**File**: `crates/simbiguity-physics/capabilities/mechanisms.toml`

Add `demo = "demos/mechanisms/"`. Update `site/demos/mechanisms/demo.toml` `blurb` and `description` to mention the clockwork bench, then regenerate with `cargo run -p xtask -- demos`.

## Reused existing code

- `gear_pair_turns`, `ratchet_holds`, `keys`, `try_key` and `clock_ticks` in `crates/simbiguity-physics/src/mechanism_scenes.rs`
- `Coupling` in `crates/simbiguity-physics/src/mechanisms.rs`, and `Escapement` / `ClockMovement` in `crates/simbiguity-physics/src/escapement.rs`
- `Action`, `Preset` and `Readouts` in `crates/simbiguity-physics-view/src/mechanisms/controls.rs`
- The `physics_mech_*` bridge in `crates/simbiguity-physics-wasm/src/mechanisms.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `clockwork_gear_readout_matches_ratio` | 2.333333 | ±1e-3 | required | follower turns per driver turn on the page's preset |
| `clockwork_wrong_key_bolt_stays_home` | ≤ 0.001 | — | required | bolt travel (m) with the wrong key |
| `clockwork_clock_tick_interval` | 1.0 | ±1% | required | seconds-pendulum tick interval (s) |
| `clockwork_bench_frame_cost` | ≤ 2 | — | advisory | ms per frame added natively |

## Scenarios to Demonstrate

- Gears turning: the crank driven one turn, and the follower readout at 2.333 turns
- The ratchet held against back-torque, then the pawl lifted and the wheel running back
- The wrong key tried: the bolt stays home, and the readout names the lever that blocks it
- The clock ticking once a second, with its pendulum length and the formula