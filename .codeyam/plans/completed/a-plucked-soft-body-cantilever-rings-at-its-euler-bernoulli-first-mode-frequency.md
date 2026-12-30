---
title: "A plucked soft-body cantilever rings at its Euler-Bernoulli first-mode frequency"
mode: backend
createdAt: "2026-12-30T11:07:40Z"
source: manual
---

## Summary

A soft-body cantilever beam, plucked and let go, should ring at the Euler–Bernoulli first-mode frequency `ω₁ = 1.8751² √(EI / (ρ A L⁴))`. For the beam the static test already uses, that is 8.02 rad/s (1.277 Hz, a 0.783 s period). The soft-body solver matches the beam's static tip deflection within 5% (`cantilever_tip_deflection`), but no test checks its dynamics against a reference. A position-based solver can get the stiffness right at rest and the mass-stiffness balance wrong in motion. This plan adds the free-vibration check.

## Investigation

- `crates/simbiguity-physics/src/softbody_tests.rs` `cantilever_tip_deflection`: L = 0.2 m, 10 mm × 10 mm section, E = 1 MPa, ρ = 1000 kg/m³, ν = 0, `TetMesh::box_grid(half, 100, 2, 1)`, `substeps = 260`, `iterations = 2`, `damping = 16.0`, with the tip load spread by nodal weights. Its comment already says "ω₁ ≈ 8 rad/s", but nothing measures it.
- `crates/simbiguity-physics/src/softbody.rs`: `SoftBody::new`, the public `substeps`, `iterations` and `damping` fields, `set_external_force` and `clear_external_forces`. The fourth `SoftBodyMaterial::new` argument is a `loss_factor`.
- Other dynamic checks in the workspace (`cantilever_first_mode_frequency` in simbiguity-plants) test a closed-form oscillator, not this FEM solver.

## Key Decisions

- **Same beam as the static test.** It reuses the mesh and material whose static deflection is already pinned, so a frequency miss points at dynamics (mass lumping, substep stiffness) and not at geometry or locking.
- **Release from the static shape.** Settle under the tip load with the existing critical damping, then clear the forces and set `damping = 0` and loss factor 0. Measure the period from tip-displacement zero crossings over 5 cycles. This excites mostly the first mode.
- **Expected value.** EI = 1e6 · 1e-8/12 = 8.333e-4 N·m², ρA = 0.1 kg/m, L⁴ = 1.6e-3 m⁴, so `ω₁ = 3.5160 · √5.2083 = 8.024 rad/s`. A converged mesh that matched statics to 5% should match ω₁ to a few percent. The frequency is `required` at ±10% and `target` at ±3%.
- **Substep independence is advisory.** Halving `substeps` should change the period by under 2%. XPBD stiffness can drift with iteration count, so this row is reported, not gated.

## Implementation

### 1. Free-vibration test

**File**: `crates/simbiguity-physics/src/softbody_tests.rs`

Add `cantilever_rings_at_euler_bernoulli_first_mode`. Build the beam and tip load exactly as `cantilever_tip_deflection` does (extract the shared beam setup into a small local helper if both tests need it), settle for 1 s, release, and run 5 s undamped at `DT`. Record the mean tip y every step, find the zero crossings by linear interpolation, and average the full periods.

### 2. Amplitude and substep diagnostics

**File**: `crates/simbiguity-physics/src/softbody_tests.rs`

In the same test, report the peak amplitude after 5 cycles relative to the first. It should be ≥ 0.9 with no damping set, and it is reported as numerical damping. Rerun the period measurement at `substeps = 130`. If the frequency misses, report the measured ω₁ and both substep results before touching the solver. The fix belongs in `crates/simbiguity-physics/src/softbody/kernel.rs` or mass lumping, never in the tolerance.

## Reused existing code

- `TetMesh::box_grid`, `SoftBody::new`, `SoftBody::set_external_force`, `SoftBody::clear_external_forces`, `SoftBody::pin`, `SoftBody::step` in `crates/simbiguity-physics/src/softbody.rs`
- `SoftBodyMaterial::new` (density, E, ν, loss factor, yield)
- The beam setup in `cantilever_tip_deflection`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `cantilever_rings_at_euler_bernoulli_first_mode` | 8.024 rad/s | ±10% | required | 1.8751² √(EI/ρAL⁴), the static test's beam |
| `cantilever_rings_at_euler_bernoulli_first_mode` | 8.024 rad/s | ±3% | target | converged-mesh agreement |
| `cantilever_rings_at_euler_bernoulli_first_mode` | ≥ 0.9 | — | advisory | amplitude kept after 5 undamped cycles |
| `cantilever_rings_at_euler_bernoulli_first_mode` | ≤ 2% | — | advisory | period change from 260 to 130 substeps |

## Scenarios to Demonstrate

- A plucked rubber beam ringing at 1.28 Hz beside the Euler–Bernoulli period
- The same beam at half the substeps, showing whether its pitch moves