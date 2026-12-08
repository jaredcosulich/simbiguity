---
title: "Things that break: brittle fracture of glass, porcelain and stone from impact stress"
mode: ui
createdAt: "2026-12-08T00:11:29Z"
source: manual
---

## Summary

Things in a real house break: a wine glass knocked off a table shatters, a porcelain cup chips or splits, a dropped plate cracks into a few large pieces, a pane breaks when a ball hits it, while the same drop leaves a brass candlestick or an oak box untouched. Today every rigid body in `simbiguity-physics` is unbreakable. This plan adds **brittle fracture** grounded in textbook fracture mechanics: at each impact, the contact's peak stress is estimated from Hertzian contact theory, compared with the material's strength (Griffith's criterion with a cited flaw size and fracture toughness), and if it breaks, the body is split into convex fragments by a seeded, impact-centred Voronoi pattern. The fragments become ordinary rigid bodies (`Shape::Hull`), conserving mass and momentum, and the impact energy decides how many pieces and how fast they fly.

## Key Decisions

- **Strength from fracture mechanics, not a "health" number**: Griffith/Irwin, `σ_f = K_IC / (Y·√(π·a))`, with cited fracture toughness `K_IC` and a representative surface-flaw size `a` per material (soda-lime glass, porcelain, ceramic, slate, marble, plaster, ice; ductile metals and wood are marked "does not shatter" and are left to the deformation plan). The spread of real strengths is modelled with a seeded Weibull draw per object (cited modulus), so not every identical cup breaks at the same height — but the same seed always gives the same result.
- **Impact stress from Hertz contact**: peak pressure `p₀ = (6·F·E*² / (π³·R²))^⅓` and the ring tensile stress `(1−2ν)/3 · p₀` that starts cone cracks in glass. The impulse solver already knows each contact's impulse and the step length, giving `F`. The Hertz formulas currently live in `crates/simbiguity-audio/src/contact.rs`; since engines may not depend on each other, this plan **moves the shared Hertz contact math into `simbiguity-materials`' derived properties** (foundation layer) and has both audio and physics use it.
- **Fragments by Voronoi clipping**: seeds sampled (seeded `Rng`) denser near the impact point, each cell = original hull ∩ half-spaces of its bisector planes; tiny cells merge into neighbours below a minimum volume. Fragment count grows with excess energy (`(E_impact / E_fracture)`), capped for frame budget.
- **Breaks are events**: `World` reports `Fractured { body, fragments, point, energy }` so the audio engine can play a shatter (through the bridge) and a demo can count pieces.
- **Precomputation optional**: a model can be pre-fractured offline (`xtask` tool) for richer shapes; runtime fracture handles boxes and hulls.

## Implementation

### 1. Shared Hertz contact math

**File**: `crates/simbiguity-materials/src/derived.rs`

Add `effective_modulus`, `hertz_peak_pressure`, `hertz_contact_time` (moved from `crates/simbiguity-audio/src/contact.rs`, which re-exports or calls them), with the existing audio tests kept green.

### 2. Strength data

**File**: `crates/simbiguity-materials/src/lib.rs`

A `Strength` (new) block on `Mechanics`: tensile strength, fracture toughness, flaw size, Weibull modulus, `brittle: bool` — cited, filled in `crates/simbiguity-materials/src/catalog.rs`.

### 3. Fracture

**New file**: `crates/simbiguity-physics/src/fracture.rs`

`fracture_check(contact, bodies, materials)`, `voronoi_fragments(hull, seeds) -> Vec<Shape>`, and `World` integration in `crates/simbiguity-physics/src/world.rs` (opt-in per body, `Breakable` component). Fragments inherit velocity plus a small outward kick so momentum is exactly conserved.

### 4. Demo

**File**: `site/demos/physics/demo.js` (or a new `site/demos/breakage/index.html` page, (new))

A drop-height slider for a glass, a porcelain cup and a brass cup onto an oak floor vs a stone floor; piece count readout.

## Reused existing code

- `Shape::Hull`, `ConvexCore` from `crates/simbiguity-physics/src/rigid.rs` and `crates/simbiguity-physics/src/contacts.rs`
- `effective_modulus`, `max_indentation`, `peak_force` from `crates/simbiguity-audio/src/contact.rs` (moved to foundation)
- `find_contacts`, `step_bodies` from `crates/simbiguity-physics/src/pairs.rs` and `crates/simbiguity-physics/src/solver.rs`
- `Rng` from `simbiguity-core`
- `Elastic` (Young's modulus, Poisson's ratio) from `crates/simbiguity-materials/src/lib.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `griffith_glass_strength_one_micron_flaw` | 211 MPa | ±1% | required | E = 70 GPa, γ = 1 J/m², a = 1 µm: √(2Eγ/(πa)) |
| `fragments_conserve_volume` | 0 | ≤ 1e-9 | required | relative, box split into 12 cells |
| `fragments_conserve_momentum` | 0 | ≤ 1e-9 | required | linear and angular, relative |
| `fracture_deterministic_for_seed` | 0 | 0 | required | identical fragments and trajectories |
| `brass_never_shatters` | 0 | 0 | required | fragments from a 10 m drop |
| `wine_glass_breaks_from_table_height_on_stone` | ≥ 0.9 | — | target | fraction of 100 seeds breaking at 0.75 m |

## Scenarios to Demonstrate

- A glass knocked off a table onto stone (shatters) vs onto carpet (survives)
- Porcelain cup dropped from increasing heights: chip → split → shatter
- A ball through a window pane
- Brass cup from any height: bounces, never breaks