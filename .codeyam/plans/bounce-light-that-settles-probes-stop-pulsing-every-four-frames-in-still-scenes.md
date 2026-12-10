---
title: "Bounce light that settles: probes stop pulsing every four frames in still scenes"
mode: backend
createdAt: "2026-12-10T13:32:55Z"
source: manual
---

## Summary

Indirect light from the irradiance probes never settles. It cycles forever with a period of four probe updates, so a wall lit mostly by bounced light visibly pulses even when nothing in the scene changes. The House of Ambiguity's tester saw it on the Painter's Room's west wall by moonlight. Measured with the house's 3D session standing still: the wall's indirect irradiance repeats 0.0008, 0.0006, 0.0005, 0.0008 every four 60 Hz steps, a 42% swing at 15 Hz. The lamp's output (20.37 lm) and the eye's exposure stay constant, so the probes are the only thing moving. With the lamp lit the same wall still swings 4%. It should be steady: bounced light in a still scene is a fixed quantity, and the probes exist to estimate it.

## Root cause

`Probes::update` in `crates/simbiguity-render/src/probes.rs` refreshes each probe with one of `ROTATIONS` (4) fixed ray rotations in turn: `r = updates[p] % ROTATIONS`. The rays of each rotation are cached and never change. That is deliberate, for speed and determinism. Each rotation's estimate is a different, biased sample of the true irradiance, and the update blends it in with an exponential moving average, `old = h·old + (1 − h)·fresh`.

An exponential moving average fed a periodic input converges to a periodic output, not to the input's mean. The residual swing is roughly (1 − h) times the spread between rotations. Scenes that use a low `hysteresis` for responsiveness show it plainly: the house uses 0.60, and the indirect-light demo uses 0.8. So does any surface whose light is mostly bounced, where the spread between rotations is large relative to the total.

## Key Decisions

- **Average the rotations, then smooth.** Each probe keeps the latest estimate from each of its `ROTATIONS` rotations. The estimate blended in by hysteresis is the mean of all rotations seen so far, not the newest rotation alone. In a still scene that mean is constant once all four have been seen, so the probe converges to one value, and to the same value the four rotations together would give in one update.
- **Hysteresis keeps its meaning.** It still smooths real change: a lamp switched on or off, or a lamp moved. Lights changing strength change every rotation's estimate at once, because the rays shade with the current strengths, so the averaged target moves immediately and the hysteresis fades it in.
- **Memory cost is stated.** There is one extra irradiance and distance texel set per probe per rotation, four times the probe texels. The doc comment gives that cost and the reason for it.
- **Deterministic and cheap per frame.** There are no extra rays: each update still traces or shades one rotation per probe. Averaging four cached texel sets is a few hundred additions per probe.
- **A regression test pins steadiness.** It covers a bounce-lit wall in a closed test room at hysteresis 0.6, the case that pulses today.

## Implementation

### 1. Per-rotation estimates in the probes

**File**: `crates/simbiguity-render/src/probes.rs`
**File**: `crates/simbiguity-render/src/probes/grid.rs`

- Store each probe's latest irradiance and distance texels per rotation, and a mask of which rotations it has seen.
- In `Probes::update`, write the fresh rotation estimate into its slot. Then blend the mean of the seen rotations into the displayed texels with the hysteresis, or with none on a probe's first update, as today.
- Cache invalidation (`sync_cache`, `forget_rays`) also clears the per-rotation slots.

### 2. Records

**File**: `CHANGELOG.md`

A **Fixed** entry: "Indirect light no longer pulses with a four-frame period in still scenes."

## Reused existing code

- `Probes::update`, `ROTATIONS`, `sync_cache` and `refresh_bounce` in `crates/simbiguity-render/src/probes.rs`
- `ProbeSettings` in `crates/simbiguity-render/src/probes/grid.rs`
- The closed test rooms (`rooms::closed`) in the probes module's tests, for the reproduction

## Reproduction Test

A bounce-lit surface in a still scene keeps cycling instead of settling.

**Target**: the `#[cfg(test)]` module of `crates/simbiguity-render/src/probes.rs`. Run with `codeyam-editor editor refresh-tests --test still_scene_bounce_light_settles`.

```rust
/// Bounced light in a scene where nothing changes is one fixed amount, so
/// once the probes have seen every ray rotation it must stop changing. With
/// four fixed rotations blended by a moving average, it used to cycle
/// every four updates instead: a wall lit by bounced light visibly pulsed.
#[test]
fn still_scene_bounce_light_settles() {
    // A closed room lit by one lamp; read a wall the lamp barely sees
    // directly, so its probe light is mostly bounce. Low hysteresis, as
    // the house uses, makes the cycle large.
    let (scene, mut probes) = rooms::lamp_room_with_hysteresis(0.6);
    for _ in 0..(40 * ROTATIONS) {
        probes.update(&scene);
    }
    let point = Vec3::new(0.05, 1.0, 1.0);
    let normal = Vec3::X;
    let mut lo = f64::MAX;
    let mut hi = f64::MIN;
    for _ in 0..(2 * ROTATIONS * probes.grid_len()) {
        probes.update(&scene);
        let g = probes.irradiance(point, normal)[1];
        lo = lo.min(g);
        hi = hi.max(g);
    }
    assert!(hi / lo <= 1.001, "bounce light still cycles: {lo} to {hi}");
}
```

Status: PROPOSED. Confirm red at execution. The fixture helper `rooms::lamp_room_with_hysteresis` and `grid_len` may need adding: build them from `rooms::closed` with one point light near the −x wall. Confirm the chosen point reproduces the cycle before trusting it. In the house's room, the same measurement gives a ratio of 1.42. Expected failure: the assertion reports a spread of several percent or more.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `still_scene_bounce_light_settles` | ≤ 1.001 | — | required | max/min of a bounce-lit point over 8 more updates per probe, hysteresis 0.6 |
| `settled_value_is_the_mean_of_the_rotations` | 0 | ±1e-9 | required | settled irradiance minus the mean of the four rotations' estimates |
| `lamp_switch_still_fades_in` | ≥ 2 | — | required | updates for a probe to cross 90% of a new lamp's bounce light at hysteresis 0.6 |
| `probe_update_cost` | ≤ 1.1× | — | target | update time relative to before, same rays per frame |

## Scenarios to Demonstrate

- The indirect-light demo at low hysteresis standing still: the walls hold steady
- A lamp switched on: bounce light fades in smoothly and then holds