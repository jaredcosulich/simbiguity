---
title: "Liquid water with a free surface: pouring, filling and ripples"
mode: ui
createdAt: "2026-12-06T13:28:09Z"
source: manual
dependsOn: ["fluids-engine-smoke-steam-and-air-currents-with-stable-fluids"]
---

## Summary

The fluids plan covers smoke, steam and air, but leaves out liquids with a free surface: water poured into a basin, a filling bath, a leaking pipe, ripples in a bucket. This plan adds liquid water to `simbiguity-fluids` with a FLIP/PIC particle-in-cell method on the same staggered grid, so liquids and gases share one solver and one set of tests. Each behaviour is checked against a textbook answer (hydrostatic pressure, Torricelli's law, shallow-water wave speed), so it teaches fluid statics and dynamics as well as looking right.

## Key Decisions

- **FLIP/PIC on the existing grid, inside `simbiguity-fluids`.** Particles carry the liquid and its surface; the grid does pressure projection exactly as for smoke. Same crate and the same projection code, no duplicate solver. SPH was considered, but it would add a second, unrelated method to maintain.
- **A FLIP/PIC blend parameter.** Pure FLIP is lively but noisy; PIC is smooth but damps too much. A blend (around 0.95 FLIP) is standard; expose it with a doc comment explaining the trade-off.
- **Surface for rendering from particles.** Build a smooth surface mesh (marching cubes over a particle density field) in Rust and send it through the deforming-mesh draw command from the cloth plan. If that plan hasn't landed, add the command here.
- **Seeded particle placement.** Particles are placed using `Rng` with an explicit seed, so a pour is bit-identical on replay.
- **Depends on the fluids plan**, whose grid, projection and `Simulation` implementation this extends.

## Implementation

### 1. Liquid particles and transfer

**New file**: `crates/simbiguity-fluids/src/flip.rs`

Particle storage, particle-to-grid and grid-to-particle transfers, the FLIP/PIC blend, and liquid/air cell marking for the free-surface pressure boundary.

### 2. Sources, sinks and solids

**New file**: `crates/simbiguity-fluids/src/emitters.rs`

Taps (an inflow rate), drains, and solid obstacles shared with the smoke solver.

### 3. Surface extraction

**New file**: `crates/simbiguity-fluids/src/surface.rs`

Marching cubes over a smoothed particle density, producing positions and normals for rendering.

### 4. Capabilities and demo

**File**: `crates/simbiguity-fluids/capabilities.toml` (created by the fluids plan)

Add "Liquids with a free surface" proved by the tests below, plus a tap-filling-a-basin demo.

## Reused existing code

- The staggered grid, pressure projection and `Simulation` implementation from the fluids plan
- `Rng` in `crates/simbiguity-core/src/rng.rs` for seeded particle placement
- `Command` in `crates/simbiguity-render/src/commands.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `still_water_pressure_at_one_metre` | 9810 Pa | ±2% | required | ρgh = 1000 × 9.81 × 1 |
| `torricelli_jet_from_half_a_metre` | 3.13 m/s | ±5% | required | √(2gh), h = 0.5 m |
| `shallow_wave_speed_in_ten_centimetres` | 0.990 m/s | ±5% | target | √(gh), h = 0.1 m |
| `still_water_stays_still` | ≤ 1e-4 m/s | — | required | no spurious surface currents after 200 steps |
| `liquid_volume_is_conserved` | 1.0 | ±2% | required | volume after 500 steps / initial |
| `liquid_snapshot_restore_replay_is_bit_identical` | 0 differing bits | exact | required | determinism |

## Tests

- `water_finds_its_level`: two connected tanks filled to different heights settle to the same height.

## Scenarios to Demonstrate

- A tap filling a basin, the surface rising and settling
- Water released from a tank through a hole, with the jet slowing as the level drops
- A pebble dropped into still water, sending out ripples