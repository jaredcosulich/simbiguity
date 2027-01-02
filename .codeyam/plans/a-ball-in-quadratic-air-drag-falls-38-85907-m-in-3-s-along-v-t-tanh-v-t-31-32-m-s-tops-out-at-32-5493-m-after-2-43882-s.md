---
title: "A ball in quadratic air drag falls 38.85907 m in 3 s along v_t·tanh (v_t=31.32 m/s), tops out at 32.5493 m after 2.43882 s when thrown at 30 m/s, and converges at second order"
mode: backend
createdAt: "2027-01-02T09:15:29Z"
source: manual
---

## Summary

The physics world's particle drag (`World::add_drag` / `apply_drags` in `crates/simbiguity-physics/src/world_forces.rs`) is linear only, `F = −c·v`. `crates/simbiguity-physics/src/drag_tests.rs` pins that against the exact linear-drag projectile and shows second-order convergence under `Integrator::VelocityVerlet`. Real balls, raindrops and thrown props in the room demos are in the **quadratic (Newton) drag** regime, `F = −c·|v|·v`. That regime has its own classic closed forms (Taylor, *Classical Mechanics*, §2.4), and none of them is reachable today:

1. **Fall from rest** approaches the terminal speed `v_t = √(mg/c)` as `v(t) = v_t·tanh(g t/v_t)` and drops `y(t) = (v_t²/g)·ln cosh(g t/v_t)`. With m = 1 kg, c = 0.01 kg/m and g = 9.81 m/s², v_t = 31.3209 m/s. **At t = 3 s: v = 23.02248 m/s and the drop is 38.85907 m** (44.145 m in vacuum).
2. **A ball thrown straight up at 30 m/s** peaks at `h_max = (v_t²/2g)·ln(1 + v0²/v_t²)` = **32.5493 m** (vacuum: 45.87 m), at `t_apex = (v_t/g)·atan(v0/v_t)` = **2.43882 s**.
3. **Second order in time.** The world's velocity Verlet evaluates forces at the provisional full-step velocity (`velocity_verlet_step_v_half` kicks before `apply_forces`), so velocity-dependent drag stays second order. A python emulation of exactly that step sequence gives drop errors of 2.18e-5, 5.52e-6, 1.39e-6 and 3.48e-7 m at dt = 1/60 … 1/480 s, an order of 1.98 / 1.99 / 2.00.

## Key Decisions

- **Add a separate quadratic drag list instead of changing `add_drag`.** `add_quadratic_drag(particle, c)` pushes to `World::quadratic_drags`. `apply_quadratic_drags` adds `−c·|v|·v` using the same `self.particles[idx].velocity` read as `apply_drags`, and is called from `apply_forces` right after `apply_drags`. It reads the provisionally-kicked velocity in the Verlet path for free, which is what gives it second order. Linear drag is untouched, so every existing drag test and golden hash stays bit-identical.
- **c is in kg/m.** The same validation as `add_drag` (finite, ≥ 0) applies. The error names the parameter.
- **Tolerances come from the emulation at dt = 1/240 s:** drop error 1.4e-6 m (pinned to 1e-4 m), speed error 1.1e-5 m/s (pinned to 1e-3), apex error 1e-5 m (pinned to 1e-3). The apex time is read as the first step where `v_y ≤ 0`, so it is good to one step, 0.0042 s (pinned to ±0.005 s).
- **Convergence uses the existing helper.** `observed_order_from_halvings` in `crates/simbiguity-physics/src/world_tests.rs`, with the same dt ladder as `linear_drag_trajectory_order`.

## Implementation

### 1. Quadratic drag force

**File**: `crates/simbiguity-physics/src/world_forces.rs`

Add `World::add_quadratic_drag(&mut self, particle: ParticleId, c: f64) -> Result<(), PhysicsError>` and `World::apply_quadratic_drags(&mut self)`, and call it in `apply_forces` next to `apply_drags`. Add the `quadratic_drags: Vec<(ParticleId, f64)>` field and its constructor default in `crates/simbiguity-physics/src/world.rs`, following how `drags` is declared and cleared. If `World` snapshots include `drags`, include the new list too.

### 2. Tests

**File**: `crates/simbiguity-physics/src/quadratic_drag_tests.rs` (new; register the module next to `drag_tests` in `crates/simbiguity-physics/src/lib.rs`)

A `make_quadratic_drag_world(integrator, vy0)` helper follows `make_drag_world` in `drag_tests.rs`: m = 1, c = 0.01, gravity −9.81.

- `quadratic_drag_fall_speed_follows_tanh`: 720 steps at dt = 1/240 s, then |v_y| against 23.02248.
- `quadratic_drag_fall_distance_follows_ln_cosh`: the same run, drop against 38.85907.
- `quadratic_drag_throw_peaks_at_log_height`: vy0 = 30. Max y against 32.5493.
- `quadratic_drag_throw_apex_time_is_atan`: time of the first v_y ≤ 0 against 2.43882 s.
- `quadratic_drag_trajectory_order`: drop error at dt = 1/60, 1/120, 1/240 and 1/480 s to t = 3 s, median order.
- `quadratic_drag_terminal_speed_is_root_mg_over_c`: after 20 s of fall, |v_y| against 31.3209.
- `quadratic_drag_rejects_negative_or_nan_coefficient`.

## Reused existing code

- `World::add_drag`, `World::apply_drags`, `World::apply_forces` in `crates/simbiguity-physics/src/world_forces.rs`
- `step_velocity_verlet_part1`, `velocity_verlet_step_v_half`, `velocity_verlet_step_v_final`, `Integrator` in `crates/simbiguity-physics/src/integrate.rs`
- the VelocityVerlet branch in `crates/simbiguity-physics/src/world_integrate.rs`
- `make_drag_world`, `linear_drag_trajectory_order` in `crates/simbiguity-physics/src/drag_tests.rs`; `observed_order_from_halvings` in `crates/simbiguity-physics/src/world_tests.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `quadratic_drag_fall_speed_follows_tanh` | 23.02248 m/s | ±1e-3 m/s | required | v_t·tanh(g t/v_t), t = 3 s, v_t = 31.3209 |
| `quadratic_drag_fall_distance_follows_ln_cosh` | 38.85907 m | ±1e-4 m | required | (v_t²/g)·ln cosh(g t/v_t) |
| `quadratic_drag_throw_peaks_at_log_height` | 32.5493 m | ±1e-3 m | required | (v_t²/2g)·ln(1 + v0²/v_t²), v0 = 30 m/s |
| `quadratic_drag_throw_apex_time_is_atan` | 2.43882 s | ±0.005 s | required | (v_t/g)·atan(v0/v_t) |
| `quadratic_drag_trajectory_order` | 2.0 | ±0.15 | required | VelocityVerlet, dt = 1/60 … 1/480 s |
| `quadratic_drag_terminal_speed_is_root_mg_over_c` | 31.3209 m/s | ±1e-3 m/s | target | √(mg/c) after 20 s |

## Scenarios to Demonstrate

- Physics playground: two balls thrown up at 30 m/s side by side, one in vacuum (45.9 m) and one with quadratic air drag. The drag ball tops out at 32.5 m after 2.44 s and falls back slower than it rose, with the ln-cosh and tanh curves overlaid on its height and speed traces.