---
title: "Hear the Physics page: balls that collide and land make the sound their impact predicts"
mode: ui
createdAt: "2026-12-28T11:44:25Z"
source: manual
dependsOn: ["split-the-physics-world-into-sibling-files-so-world-rs-fits-its-500-line-budget"]
---

## Summary

On the Physics page, Newton's cradle passes its momentum down the line and the ball pit's 300 balls pour onto the floor, both in silence. The room-acoustics plan left "rigid-body contact impulses" as an unbuilt sound source, and the contact-sounds plan says impacts should be excited "from the physics engine's contact impulses". Today nothing carries an impulse out of the physics step. The solver computes each one (`resolve_particle_collision`'s `j_mag`) and keeps only the largest, to decide when to stop iterating. This plan has the physics world record the step's strongest impacts, exposes them over the physics bridge, and adds a **Sound** button to the Physics page. With it on, each impact plays a Hertz-contact strike synthesised by the audio engine from the balls' size, mass and material and from the measured closing speed. The cradle clacks once per collision, and the ball pit roars, then patters, then goes quiet as it settles.

## Investigation

- Impulses today: `resolve_particle_collision` (`crates/simbiguity-physics/src/collide.rs:123`) computes `j_mag = -(1 + e)·v_rel_n / w_sum` and only raises a shared `max_impulse`. `resolve_ground_collision` (line 218) does the same for the floor (`j_normal`). `resolve_collisions` (line 248) loops up to 8 passes until `max_impulse <= 1e-12`. `World::step` calls it at `crates/simbiguity-physics/src/world.rs:1034`. No impact leaves the step.
- Presets: `physics_new_cradle` (`crates/simbiguity-physics-wasm/src/presets.rs:150`) makes five 1 kg, 0.1 m perfectly bouncy balls in zero gravity. `physics_new_ball_pit` (line 163) calls `World::setup_deterministic_ball_pit`. The page's preset menu is `site/demos/physics/components/controls.js:15-16`. `site/demos/physics/loop.js` steps the world (`physics.step(stepDt)`, line 99) and updates readouts.
- Audio: `crates/simbiguity-audio-wasm/src/contact.rs` `drop_sound(obj, surf, height)` (line 218) builds a `Collision { mass, radius, speed, striker, struck }`, gets the `Hit` from Hertz contact, and strikes both bodies' modes. It only accepts four catalog objects (key, coin, book, 33 g steel ball) and a drop height, not a mass, radius and speed. The bridge also lists its materials (`audio_material_count`, `audio_material_id_*`).
- Playback: `Mixer` in `site/js/simbiguity-audio-mixer.js`. Lazy, gesture-gated loading: `createHouseSoundController` in `site/demos/house/sound.js`.

## Key Decisions

- **Record impacts in the solver, keep the strongest few, never allocate per step.** Add an `Impact { impulse, speed, position, kind }` (kind: ball–ball or ball–floor) and a fixed-capacity buffer on `World` (32 entries), cleared at the start of each step. Only the **first pass** of `resolve_collisions` records, because later passes are settling corrections, not new hits. When the buffer is full, a new impact replaces the weakest. Below 1e-4 N·s nothing is recorded, so resting contact is silent. The buffer is allocated once with the world, in keeping with the pending no-allocation-in-steps rule.
- **This lands after the `world.rs` split.** That plan moves the step's helpers out of `world.rs`, and this one adds a field and a call there. Doing the split first keeps both diffs readable and avoids a conflict, so this plan depends on it.
- **One general strike export in the audio bridge.** `audio_contact_strike(striker_material, struck_material, mass, radius, speed)` builds the same Hertz `Collision` that `drop_sound` does from explicit numbers. For ball–ball, both bodies are steel spheres of the given radius. For the floor, the struck body is the oak floor surface `drop_sound` already models. `drop_sound` becomes a thin call through the shared code, and its existing tests must stay green.
- **Bridge format.** `physics_impacts_len(h)` and `physics_impacts_ptr(h)` expose 5 `f64` per impact (impulse N·s, closing speed m/s, x, y, kind). Adding exports keeps each bridge's ABI version; regenerate both `api/browser-abi/*.txt` records and both `*.exports.js` files with the xtask commands.
- **The page caps voices.** At most 8 strikes start per animation frame, the loudest first, so the ball pit's first impact does not start 300 voices. Pan from x across the view. Loudness follows impulse through the strike itself, so the page adds no gain curve.
- **Material is the demo's, stated once.** The Physics page's balls are treated as steel, on an oak floor. Name that in the page's sound caption rather than adding a material picker.

## Implementation

### 1. Impacts out of the step

**File**: `crates/simbiguity-physics/src/collide.rs`

Pass an impact recorder into `resolve_particle_collision` / `resolve_ground_collision` (first pass only). Unit tests: two balls approaching at 1 m/s record one ball–ball impact with `speed` 1 and `impulse = m·v·(1+e)/2`-consistent; a resting stack records nothing; the buffer keeps the strongest 32.

**File**: `crates/simbiguity-physics/src/world.rs`

(After the split, the step's helpers may live in a sibling file; put the buffer handling wherever `World::step` calls `resolve_collisions`.) Own the fixed buffer, clear it each step, and expose `impacts()`.

**File**: `crates/simbiguity-physics-wasm/src/lib.rs`

`physics_impacts_len` / `physics_impacts_ptr`, plus `impacts()` on the JS `World` class in `site/js/world-bridge.js`.

### 2. A strike from explicit numbers

**File**: `crates/simbiguity-audio-wasm/src/contact.rs`

`strike_sound(striker, struck, mass, radius, speed)` sharing `drop_sound`'s Hertz and modal code. Tests: deterministic; faster gives louder and brighter; zero, negative and non-finite speeds refused; `drop_sound` output unchanged.

**File**: `crates/simbiguity-audio-wasm/src/lib.rs`

Export `audio_contact_strike`; add `contactStrike(…)` in `site/js/simbiguity-audio.js`.

### 3. The page

**New file**: `site/demos/physics/sound.js`
**New file**: `site/demos/physics/sound.test.js`

`createPhysicsSoundController`: lazy load on first toggle; per frame, read `impacts()`, pick the 8 strongest, and play them panned by x. Tests with fakes: no fetch before toggle, at most 8 voices per frame, loudest first, nothing when off.

**File**: `site/demos/physics/loop.js`
**File**: `site/demos/physics/index.html`

A Sound button and the per-frame call.

## Reused existing code

- `resolve_particle_collision`, `resolve_collisions` in `crates/simbiguity-physics/src/collide.rs` (glossary entries `resolve_particle_collision`, `resolve_collisions`)
- `drop_sound` in `crates/simbiguity-audio-wasm/src/contact.rs` (glossary entry `drop_sound`): its `Collision` / `hit` / `strike` path
- `Mixer` in `site/js/simbiguity-audio-mixer.js` (glossary entry `Mixer`)
- `createHouseSoundController` in `site/demos/house/sound.js` for lazy loading

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `head_on_balls_record_one_impact` | 1 | — | required | impacts recorded in the step they meet |
| `resting_stack_records_no_impacts` | 0 | — | required | after the ball pit settles |
| `cradle_impacts_per_pass` | 4 | — | advisory | ball–ball impacts as momentum crosses the line once; confirm the count empirically (the balls start touching) |
| `drop_sound_unchanged_by_strike_refactor` | 0 | 0 | required | max sample difference |

## Scenarios to Demonstrate

- Newton's cradle with Sound on: four clacks as momentum passes down the line, panned left to right.
- The ball pit with Sound on: a dense roar at the start thinning to silence as it settles.
- Sound off (default): no audio `.wasm` fetched, no change to step time.