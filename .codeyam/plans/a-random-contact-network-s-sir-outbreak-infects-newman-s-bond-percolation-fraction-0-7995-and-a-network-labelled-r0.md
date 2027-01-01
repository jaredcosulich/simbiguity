---
title: "A random contact network's SIR outbreak infects Newman's bond-percolation fraction 0.7995, and a network labelled R0 spreads at that R0"
mode: backend
createdAt: "2027-01-01T04:48:16Z"
source: manual
---

## Summary

The contact-network epidemic (`crates/simbiguity-epidemics/src/network/`) has no analytic check on how many people it infects. Its tests only compare strategies against each other (`targeted_vaccination_beats_random`) or check replay. But SIR on a random graph has an exact large-N answer. Newman (2002, *Spread of epidemic disease on networks*, Phys. Rev. E 66, 016128) showed that the final outbreak is bond percolation with transmissibility T, the chance that an infected person ever infects a given neighbour. For degree distribution p_k with generating functions G₀(x) = Σ p_k xᵏ and G₁(x) = G₀′(x)/G₀′(1):

```text
u = G₁(1 − T + T·u),    S = 1 − G₀(1 − T + T·u)      (large-outbreak attack rate)
epidemic threshold:     T_c = ⟨k⟩ / (⟨k²⟩ − ⟨k⟩) = 1 / κ,    R0_net = T·κ
Erdős–Rényi, mean degree c (Poisson):   S = 1 − exp(−c·T·S)
```

For exponential recovery with continuous-time hazard β per contact, T = β/(β + γ). The final-size formula stays exact for a random infectious period. Only the chance of a large outbreak changes (Kenah & Robins 2007, Phys. Rev. E 76, 036113).

Reading the code shows a calibration bug as well as the missing test. `NetworkEpidemicParams::from_r0(r0, gamma, mean_degree)` sets β = r0·γ/⟨k⟩, the well-mixed rule. On a network that gives R0_net = T·κ = κ·r0/(r0 + ⟨k⟩), not r0. The demo (`crates/simbiguity-epidemics-wasm/src/scene.rs`) calls `from_r0(r0, 0.2, network.mean_degree())` and labels the slider "R0". At the default slider value r0 = 2.5 on a ⟨k⟩ = 10 random graph, the network actually spreads at R0_net = 2.0. So it infects **79.7 %**, while the well-mixed curve beside it, with the same label, infects **89.3 %**. The demo's own random network (`build_network` in `crates/simbiguity-epidemics-wasm/src/setup.rs`: 150 people, ⟨k⟩ = 14) spreads at R0_net = 14·2.5/16.5 = 2.12, for a large-N attack rate of 82.7 %. On a Barabási–Albert graph the error reverses and grows, because κ ≫ ⟨k⟩. `effective_r()` in `sim.rs` uses the same well-mixed formula. The doc comment on `ContactNetwork::excess_degree` in `graph.rs` already states the correct relation, R0_net = T·κ.

This plan pins the simulated final size to Newman's percolation value, and calibrates `from_r0` so that a network labelled R0 spreads at that R0.

## Investigation

Values below were computed while writing this plan.

- **Step order decides the discrete T.** `NetworkEpidemic::step` first collects transmissions with p = 1 − e^(−β·dt) per infectious–susceptible edge, then draws recoveries with q = 1 − e^(−γ·dt), then commits the new cases. So an infected person transmits for K ≥ 1 steps, with K geometric, and the exact per-edge transmissibility is T_dt = 1 − q(1 − p)/(1 − (1 − q)(1 − p)). This tends to β/(β + γ) as dt → 0. For β = 0.05 and γ = 0.2: T = 0.20020 at dt = 0.01, 0.20100 at dt = 0.05 and 0.22048 at dt = 1.0. The reference helper uses T_dt, so the test measures the percolation mapping and not the time-step bias.
- **Reference numbers (Poisson, c = 10).** T = 0.2 (continuous) gives S = **0.796812**, the same as Kermack–McKendrick z(2.0) because cT = 2. T_dt(dt = 0.05) = 0.201001 gives S = **0.799521**. The well-mixed final size for the slider's r0 = 2.5 is z(2.5) = **0.892645** (`final_size` in `crates/simbiguity-epidemics/src/lib.rs`).
- **The calibration fix makes the two curves agree.** Inverting R0_net = T·κ gives T = r0/κ and β = γ·T/(1 − T). For r0 = 2.5 and κ = 10: T = 0.25 and β = 0.0666667. Then S = 1 − exp(−2.5·S) = **0.892645**, the well-mixed z(2.5) exactly. That is the textbook result that a Poisson network calibrated by its own R0 has the well-mixed final size. At dt = 0.05 the discrete T_dt = 0.251251 gives S = 0.894270.
- **Below threshold.** β = 0.02 and γ = 0.2 give T_dt(0.05) ≈ 0.0914 and cT ≈ 0.914 < 1, so there is no giant outbreak. Every run stays minor.
- **Finite size.** `ContactNetwork::erdos_renyi(20_000, 10.0, rng)` has clustering of about c/N = 5e-4, so the tree-like assumption holds. The reference helper evaluates G₀ and G₁ from the *realised* degree sequence (`ContactNetwork::degree`), not from the Poisson ideal, which removes sampling error in the graph itself. The run-to-run spread of S at N = 20,000 is about 0.005, so a 10-run mean is good to about 0.002.

## Key Decisions

- **Reference helper in the test file, not the library.** `percolation_final_size(network, t)` iterates u = G₁(1 − T + Tu) from u = 0.5 to a fixed point, and `discrete_transmissibility(beta, gamma, dt)` returns T_dt. Both have unit tests: the Poisson limit equals `final_size(c·T)`, T ≤ 1/κ gives S = 0, and dt → 0 gives β/(β + γ).
- **Large outbreaks only.** Runs whose attack rate is below 5 % are minor outbreaks, and they are excluded from the mean, as in Newman's definition. Three index cases make a minor outbreak rare above threshold.
- **`from_r0` takes the excess degree and inverts T = r0/κ.** Its signature becomes `from_r0(r0, gamma, excess_degree)`, and `from_r0` refuses r0 ≥ κ (T ≥ 1 is not reachable) with `InvalidParameter("r0")`. Callers in `crates/simbiguity-epidemics-wasm/src/scene.rs`, `crates/simbiguity-epidemics-wasm/src/determinism.rs` and `crates/simbiguity-epidemics/tests/acceptance.rs` pass `network.excess_degree()`. `effective_r()` becomes T·κ·(S/N). The existing assertions in `acceptance.rs` must still hold unchanged. If one no longer does, that is a finding to report, not an expectation to edit.
- **Rows.** The two percolation final sizes are `required` at ±0.01, because a network SIR that misses bond percolation is wrong epidemiology. The ±0.003 bands and the calibration rows are `target`.

## Implementation

### 1. Reference helpers and percolation tests

**File**: `crates/simbiguity-epidemics/tests/acceptance.rs`

Add `discrete_transmissibility`, `percolation_final_size` and the tests in Acceptance Values. Each test builds `ContactNetwork::erdos_renyi(20_000, 10.0, &mut Rng::with_stream(seed, 1))`, seeds three random index cases, steps `NetworkEpidemic` at dt = 0.05 until `is_active()` is false, and averages `final_attack_rate()` over 10 seeds of large outbreaks.

### 2. Calibrate `from_r0` by the excess degree

**Files**: `crates/simbiguity-epidemics/src/network/types.rs`, `crates/simbiguity-epidemics/src/network/sim.rs`

`from_r0` inverts T = r0/κ. `effective_r` uses T·κ. The doc comments cite Newman (2002).

### 3. Callers and demo readout

**Files**: `crates/simbiguity-epidemics-wasm/src/scene.rs`, `crates/simbiguity-epidemics-wasm/src/determinism.rs`

Pass `network.excess_degree()`. The network and the well-mixed curve then share one meaning of R0. A native test in the wasm crate pins that the network's `effective_r()` at load equals the slider value times the susceptible fraction S/N of the default start on 150 people.

### 4. Capability card

**File**: `crates/simbiguity-epidemics/capabilities/contact-network-epidemics-vaccination-strategies.toml`

Add the Newman reference, the percolation tests under `proves`, and the assumption that the final size is exact for a tree-like network, with clustering lowering it (Watts–Strogatz).

## Reused existing code

- `ContactNetwork::erdos_renyi`, `ContactNetwork::excess_degree`, `ContactNetwork::degree`, `ContactNetwork::mean_degree` (`crates/simbiguity-epidemics/src/network/graph.rs`)
- `NetworkEpidemic::with_rng`, `NetworkEpidemic::final_attack_rate`, `NetworkEpidemic::is_active`, `NetworkEpidemic::effective_r` (`crates/simbiguity-epidemics/src/network/sim.rs`)
- `NetworkEpidemicParams::new`, `NetworkEpidemicParams::from_r0` (`crates/simbiguity-epidemics/src/network/types.rs`)
- `final_size` (`crates/simbiguity-epidemics/src/lib.rs`), the exact Kermack–McKendrick solver used as the Poisson limit
- `Rng::with_stream`, `Rng::chance` (`crates/simbiguity-core/src/rng.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `network_sir_final_size_matches_newman_percolation` | 0.799521 | ±0.01 | required | ER N = 20,000, ⟨k⟩ = 10, β = 0.05, γ = 0.2, dt = 0.05 (T_dt = 0.201001); mean of 10 large outbreaks; reference from the realised degree sequence |
| `network_sir_final_size_matches_newman_percolation` | 0.799521 | ±0.003 | target | same run, tight band |
| `network_sir_below_percolation_threshold_stays_minor` | ≤ 0.02 | — | target | β = 0.02 (c·T ≈ 0.914 < 1); largest attack rate over 20 seeds |
| `calibrated_network_r0_matches_well_mixed_final_size` | 0.894270 | ±0.01 | required | `from_r0(2.5, 0.2, κ)` on ER ⟨k⟩ = 10, dt = 0.05; continuum value z(2.5) = 0.892645 |
| `from_r0_sets_network_r0_to_the_requested_value` | 2.5 | ±1e-9 | target | T·κ for the returned β (continuous T), ER and Barabási–Albert graphs |
| `network_effective_r_at_start_equals_t_times_excess_degree` | 2.5 | ±0.01 | target | `effective_r()` at t = 0 with 3 of 20,000 infected |

## Scenarios to Demonstrate

- The epidemics demo at R0 = 2.5 on the random network: the network curve now ends near the well-mixed 89.3 % (allowing for 150 people), where today it aims at 82.7 %
- The same R0 on the scale-free network: hubs make it spread faster than the well-mixed curve, as percolation predicts for a large excess degree
- The R0 slider just below 1 on the random network: every outbreak fizzles