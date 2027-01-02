---
title: "Slime-mould tubes follow Tero's exact dynamics: one tube relaxes to 0.891732 at t=2, equal routes keep a 3:1 split forever, and a route twice as long dies at exactly γ(1−L1/L2)=0.5/s"
mode: backend
createdAt: "2027-01-02T09:15:29Z"
source: manual
---

## Summary

The slime-mould network (`TubeNetwork` in `crates/simbiguity-stigmergy/src/physarum_flow.rs`) implements the Tero–Kobayashi–Nakagaki (2007) adaptation. It solves Kirchhoff for `Q_ij = (D_ij/L_ij)(p_i − p_j)`, then updates `D ← (D + dt·|Q|^μ)/(1 + dt·γ)`. Its tests check only the end state: the converged active length equals Dijkstra's 110 m in the Nakagaki maze (`tube_network_solves_maze`, `physarum_maze_converges_to_dijkstra_shortest_path`). The **dynamics** on the way there are never checked, though for μ = 1 three small networks have exact answers (Tero et al. 2007, *J. Theor. Biol.* 244:553; Bonifaci, Mehlhorn & Varma 2012, *J. Theor. Biol.* 309:121):

1. **One tube relaxes exponentially.** A single source→sink tube always carries Q = I0, so `dD/dt = I0 − γD`, giving `D(t) = I0/γ + (D0 − I0/γ)·e^{−γt}`. With I0 = γ = 1, D0 = 0.2 and t = 2: **D = 0.891732**. The semi-implicit update is first order: D − D_exact = −1.08e-3, −5.41e-4 and −2.71e-4 at dt = 0.01, 0.005 and 0.0025 (python emulation of `adapt_conductivities`).
2. **Equal-length routes keep any split exactly.** For two parallel routes of equal length, `Q_i ∝ D_i`. So both conductivities are multiplied by the same factor every step and **D1/D2 is preserved exactly**: the tie degeneracy (Bonifaci 2012). Starting 0.3 : 0.1, the routes settle to **D1 = 0.75 and D2 = 0.25** (I0/γ split 3 : 1), with D1/D2 = 3 to round-off, in the discrete scheme as well.
3. **The longer route dies at rate γ(1 − L1/L2).** Near the fixed point D1 → I0/γ, the long route's flux is `Q2 ≈ γ·D2·L1/L2`, so `D2 ∝ e^{−γ(1 − L1/L2)t}`. For L1 = 1 and L2 = 2 this is **0.5 s⁻¹**. The discrete per-step factor `(1 + dt/2)/(1 + dt)` gives a measured rate of 0.49813 at dt = 0.005 (fit over t = 20–30).

## Key Decisions

- **Build the parallel routes through intermediate nodes.** Each route is source → mid → sink, two edges of half the route length with equal initial D. The two edges of a route carry the same Q, so they evolve identically and the route behaves as one tube of the full length. This avoids relying on `add_edge` accepting duplicate node pairs. For case 3 the short route can be a single direct edge of length 1.
- **Keep every rate measurement above the conductance floor.** `CONDUCTIVITY_FLOOR = 1e-11`. Over t = 20–30 the long route falls from about 2e-5 to about 1.6e-7, comfortably above it.
- **Use default I0 = 1, μ = 1, γ = 1** from `TubeNetwork::new()`, so the test exercises the preset the demos use. `with_gamma` / `with_mu` stay untouched.
- **The first-order check compares against the continuum closed form** (the 1e-3 error at dt = 0.01 is pure time-discretisation, because a single tube has no spatial error).

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-stigmergy/tests/tero_dynamics.rs` (new)

Helpers: `single_tube(d0)`, `two_routes(l1, l2, d1, d2)` (nodes 0 = source, 1 = sink, 2/3 = route midpoints; `set_source_sink(TubeNodeId(0), TubeNodeId(1))`), and `route_conductivity(net, route)`.

- `single_tube_relaxes_to_i0_over_gamma_exponentially`: 200 × `step_flow(0.01)`. D against 0.891732 (±1.2e-3, the emulated first-order error), and against the exact discrete `1 − 0.8·1.01^{−200}` = 0.890651 (±1e-12).
- `single_tube_relaxation_is_first_order_in_dt`: errors at dt = 0.02, 0.01, 0.005 and 0.0025, median order.
- `equal_routes_preserve_their_conductivity_ratio`: 2500 steps at dt = 0.01. D1/D2 against 3.
- `equal_routes_settle_to_the_initial_split`: the same run. D1 against 0.75 and D2 against 0.25.
- `longer_route_decays_at_gamma_one_minus_length_ratio`: L1 = 1, L2 = 2, dt = 0.005. The slope of ln D2 over t ∈ [20, 30] against 0.5.
- `short_route_carries_the_whole_flux_at_convergence`: the same run, |Q1| = I0 to 1e-6.

## Reused existing code

- `TubeNetwork::new`, `add_node`, `add_edge`, `set_source_sink`, `step_flow`, `edges`, `mu`, `gamma` in `crates/simbiguity-stigmergy/src/physarum_flow.rs`
- `TubeEdge`, `TubeNodeId` in `crates/simbiguity-stigmergy/src/physarum_flow/types.rs`
- `tube_network_solves_maze` in `crates/simbiguity-stigmergy/tests/acceptance.rs` (harness precedent)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `single_tube_relaxes_to_i0_over_gamma_exponentially` | 0.891732 | ±1.2e-3 | required | 1 − 0.8e^{−2}; exact discrete 0.890651 ±1e-12 |
| `single_tube_relaxation_is_first_order_in_dt` | 1.0 | ±0.05 | required | semi-implicit update, dt = 0.02 … 0.0025 |
| `equal_routes_preserve_their_conductivity_ratio` | 3.0 | ±1e-9 | required | Q_i ∝ D_i for equal lengths |
| `equal_routes_settle_to_the_initial_split` | 0.75 | ±1e-6 | required | D2 → 0.25 likewise |
| `longer_route_decays_at_gamma_one_minus_length_ratio` | 0.5 s⁻¹ | ±1% | required | γ(1 − L1/L2), L1/L2 = 1/2 |
| `short_route_carries_the_whole_flux_at_convergence` | 1.0 | ±1e-6 | target | \|Q1\| / I0 |

## Scenarios to Demonstrate

- Slime-mould demo "two routes" preset: with equal routes started 3 : 1, both tubes thicken and the 3 : 1 split never changes. With a route twice as long, its tube fades on the dashed e^{−t/2} line while the short tube carries everything.