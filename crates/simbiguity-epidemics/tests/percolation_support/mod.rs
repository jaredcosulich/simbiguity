//! Newman (2002) bond-percolation and R0 calibration acceptance tests for
//! contact-network SIR epidemics in `simbiguity-epidemics`.

use simbiguity_core::{Rng, Seconds, Simulation};
use simbiguity_epidemics::{
    final_size, ContactNetwork, NetworkEpidemic, NetworkEpidemicParams, PersonId,
};

use super::{discrete_transmissibility, percolation_final_size};

/// Realised degree histogram `counts[k]` for `network`.
pub(super) fn degree_histogram(network: &ContactNetwork) -> Vec<usize> {
    let n = network.person_count();
    let mut counts = Vec::new();
    for i in 0..n {
        let k = network.degree(PersonId::new(i as u32));
        if k >= counts.len() {
            counts.resize(k + 1, 0);
        }
        counts[k] += 1;
    }
    counts
}

/// Picks `count` distinct random initial cases from `0..n`.
fn pick_random_index_cases(n: usize, count: usize, rng: &mut Rng) -> Vec<PersonId> {
    let mut chosen = Vec::with_capacity(count);
    while chosen.len() < count && chosen.len() < n {
        let id = PersonId::new(rng.range_u32(0, n as u32));
        if !chosen.contains(&id) {
            chosen.push(id);
        }
    }
    chosen
}

/// Steps a `NetworkEpidemic` at fixed `dt` until extinction and returns its
/// final attack rate.
fn run_network_outbreak(
    network: ContactNetwork,
    params: NetworkEpidemicParams,
    initial_cases: &[PersonId],
    dt: f64,
    seed: u64,
) -> f64 {
    let mut sim =
        NetworkEpidemic::with_rng(network, params, initial_cases, Rng::with_stream(seed, 2))
            .expect("valid NetworkEpidemic");
    let step = Seconds(dt);
    let mut ticks = 0u32;
    while sim.is_active() && ticks < 20_000 {
        sim.step(step);
        ticks += 1;
    }
    assert!(
        !sim.is_active(),
        "network epidemic did not reach extinction within {ticks} steps (seed={seed})"
    );
    sim.final_attack_rate()
}

/// Verifies `discrete_transmissibility` matches the continuum limit `beta / (beta + gamma)`
/// as `dt -> 0`, reproduces exact finite-step values, and returns `0.0` at `beta = 0`.
#[test]
fn discrete_transmissibility_limits_and_step_values() {
    assert_eq!(discrete_transmissibility(0.0, 0.2, 0.05), 0.0);
    let continuum = 0.05 / (0.05 + 0.2);
    let tiny_dt = discrete_transmissibility(0.05, 0.2, 1e-8);
    assert!(
        (tiny_dt - continuum).abs() < 1e-8,
        "dt->0 limit {tiny_dt:.12} drifted from {continuum:.12}"
    );
    assert!((discrete_transmissibility(0.05, 0.2, 0.01) - 0.20020).abs() < 1e-5);
    assert!((discrete_transmissibility(0.05, 0.2, 0.05) - 0.201001).abs() < 1e-6);
    assert!((discrete_transmissibility(0.05, 0.2, 1.0) - 0.22048).abs() < 1e-5);
}

/// Verifies `percolation_final_size` matches Kermack–McKendrick `final_size(c * T)`
/// on a large Erdős–Rényi graph and returns `0.0` at or below the threshold `T <= 1 / kappa`.
#[test]
fn percolation_final_size_matches_poisson_limit_and_threshold() {
    let mut rng = Rng::with_stream(9001, 1);
    let er = ContactNetwork::erdos_renyi(20_000, 10.0, &mut rng).expect("ER graph");
    let kappa = er.excess_degree();
    assert_eq!(percolation_final_size(&er, 0.0), 0.0);
    assert_eq!(percolation_final_size(&er, 0.5 / kappa), 0.0);
    assert_eq!(percolation_final_size(&er, 1.0 / kappa), 0.0);

    let t = 0.2;
    let s_perc = percolation_final_size(&er, t);
    let s_poisson = final_size(er.mean_degree() * t).expect("valid R0");
    assert!(
        (s_perc - s_poisson).abs() < 5e-3,
        "ER percolation {s_perc:.6} should match Poisson limit {s_poisson:.6}"
    );
}

/// On an Erdős–Rényi graph (`N = 20_000`, `<k> = 10`), SIR with `beta = 0.05`,
/// `gamma = 0.2`, `dt = 0.05` (`T_dt = 0.201001`) matches Newman's (2002)
/// bond-percolation final size `0.799521` within `±0.01` (required) and `±0.003` (target).
#[test]
fn network_sir_final_size_matches_newman_percolation() {
    const N: usize = 20_000;
    const MEAN_DEGREE: f64 = 10.0;
    const BETA: f64 = 0.05;
    const GAMMA: f64 = 0.2;
    const DT: f64 = 0.05;
    const EXPECTED_IDEAL: f64 = 0.799521;

    let params = NetworkEpidemicParams::new(BETA, GAMMA).expect("valid params");
    let t_dt = discrete_transmissibility(BETA, GAMMA, DT);

    let mut observed_sum = 0.0;
    let mut predicted_sum = 0.0;
    let mut large_runs = 0u32;
    let mut seed = 101u64;

    while large_runs < 10 {
        let mut net_rng = Rng::with_stream(seed, 1);
        let network = ContactNetwork::erdos_renyi(N, MEAN_DEGREE, &mut net_rng).expect("ER graph");
        let predicted = percolation_final_size(&network, t_dt);
        let cases = pick_random_index_cases(N, 3, &mut net_rng);
        let attack = run_network_outbreak(network, params, &cases, DT, seed);
        if attack >= 0.05 {
            observed_sum += attack;
            predicted_sum += predicted;
            large_runs += 1;
        }
        seed += 1;
        assert!(seed < 140, "too many minor outbreaks above threshold");
    }

    let mean_observed = observed_sum / f64::from(large_runs);
    let mean_predicted = predicted_sum / f64::from(large_runs);

    assert!(
        (mean_observed - mean_predicted).abs() <= 0.01,
        "required ±0.01: observed {mean_observed:.6} vs realised-degree percolation {mean_predicted:.6}"
    );
    assert!(
        (mean_observed - mean_predicted).abs() <= 0.003,
        "target ±0.003: observed {mean_observed:.6} vs realised-degree percolation {mean_predicted:.6}"
    );
    assert!(
        (mean_observed - EXPECTED_IDEAL).abs() <= 0.01,
        "required ±0.01: observed {mean_observed:.6} vs ideal Poisson percolation {EXPECTED_IDEAL:.6}"
    );
    assert!(
        (mean_observed - EXPECTED_IDEAL).abs() <= 0.003,
        "target ±0.003: observed {mean_observed:.6} vs ideal Poisson percolation {EXPECTED_IDEAL:.6}"
    );
}

/// Below the bond-percolation threshold (`beta = 0.02`, `gamma = 0.2`, `dt = 0.05`,
/// `c * T_dt ≈ 0.914 < 1`), every outbreak across 20 seeds stays minor (`<= 0.02`).
#[test]
fn network_sir_below_percolation_threshold_stays_minor() {
    const N: usize = 20_000;
    const MEAN_DEGREE: f64 = 10.0;
    const BETA: f64 = 0.02;
    const GAMMA: f64 = 0.2;
    const DT: f64 = 0.05;

    let params = NetworkEpidemicParams::new(BETA, GAMMA).expect("valid params");
    let t_dt = discrete_transmissibility(BETA, GAMMA, DT);
    let mut max_attack = 0.0f64;

    for i in 0..20u64 {
        let seed = 1 + i;
        let mut net_rng = Rng::with_stream(seed, 1);
        let network = ContactNetwork::erdos_renyi(N, MEAN_DEGREE, &mut net_rng).expect("ER graph");
        assert_eq!(
            percolation_final_size(&network, t_dt),
            0.0,
            "subcritical ER graph should have zero percolation giant component"
        );
        let mut case_rng = Rng::with_stream(seed, 3);
        let cases = pick_random_index_cases(N, 3, &mut case_rng);
        let attack = run_network_outbreak(network, params, &cases, DT, seed);
        max_attack = max_attack.max(attack);
    }

    assert!(
        max_attack <= 0.02,
        "expected every subcritical outbreak to stay <= 0.02, got max {max_attack:.6}"
    );
}

/// Calibrating an Erdős–Rényi network via `NetworkEpidemicParams::from_r0(2.5, 0.2, kappa)`
/// reproduces the discrete percolation attack rate `0.894270 ± 0.01` and agrees with the
/// well-mixed Kermack–McKendrick final size `z(2.5) = 0.892645`.
#[test]
fn calibrated_network_r0_matches_well_mixed_final_size() {
    const N: usize = 20_000;
    const MEAN_DEGREE: f64 = 10.0;
    const R0: f64 = 2.5;
    const GAMMA: f64 = 0.2;
    const DT: f64 = 0.05;
    const EXPECTED_DISCRETE: f64 = 0.894270;

    let mut observed_sum = 0.0;
    let mut predicted_sum = 0.0;
    let mut large_runs = 0u32;
    let mut seed = 801u64;

    while large_runs < 10 {
        let mut net_rng = Rng::with_stream(seed, 1);
        let network = ContactNetwork::erdos_renyi(N, MEAN_DEGREE, &mut net_rng).expect("ER graph");
        let params = NetworkEpidemicParams::from_r0(R0, GAMMA, network.excess_degree())
            .expect("valid calibrated params");
        let t_dt = discrete_transmissibility(params.beta_per_contact, GAMMA, DT);
        let predicted = percolation_final_size(&network, t_dt);
        let cases = pick_random_index_cases(N, 3, &mut net_rng);
        let attack = run_network_outbreak(network, params, &cases, DT, seed);
        if attack >= 0.05 {
            observed_sum += attack;
            predicted_sum += predicted;
            large_runs += 1;
        }
        seed += 1;
        assert!(seed < 840, "too many minor outbreaks at R0=2.5");
    }

    let mean_observed = observed_sum / f64::from(large_runs);
    let mean_predicted = predicted_sum / f64::from(large_runs);
    let well_mixed = final_size(R0).expect("valid R0");

    assert!(
        (mean_observed - EXPECTED_DISCRETE).abs() <= 0.01,
        "observed {mean_observed:.6} vs expected discrete {EXPECTED_DISCRETE:.6} (±0.01)"
    );
    assert!(
        (mean_observed - mean_predicted).abs() <= 0.01,
        "observed {mean_observed:.6} vs realised-degree percolation {mean_predicted:.6} (±0.01)"
    );
    assert!(
        (mean_observed - well_mixed).abs() <= 0.01,
        "observed {mean_observed:.6} vs well-mixed final_size(2.5) = {well_mixed:.6} (±0.01)"
    );
}

/// `NetworkEpidemicParams::from_r0(r0, gamma, excess_degree)` inverts `R0_net = T * kappa`
/// so continuous-time `T * excess_degree` equals the requested `r0` to `±1e-9` on both
/// Erdős–Rényi and Barabási–Albert graphs.
#[test]
fn from_r0_sets_network_r0_to_the_requested_value() {
    let mut er_rng = Rng::with_stream(31, 1);
    let er = ContactNetwork::erdos_renyi(2_000, 10.0, &mut er_rng).expect("ER graph");
    let mut ba_rng = Rng::with_stream(37, 1);
    let ba = ContactNetwork::barabasi_albert(2_000, 2, &mut ba_rng).expect("BA graph");

    for (label, net) in [("ER", &er), ("BA", &ba)] {
        let kappa = net.excess_degree();
        let params = NetworkEpidemicParams::from_r0(2.5, 0.2, kappa).expect("valid from_r0");
        let t = params.beta_per_contact / (params.beta_per_contact + params.gamma);
        let r0_net = t * kappa;
        assert!(
            (r0_net - 2.5).abs() <= 1e-9,
            "{label}: T * excess_degree = {r0_net:.12}, expected 2.5 ± 1e-9"
        );
        let t_tiny = discrete_transmissibility(params.beta_per_contact, params.gamma, 1e-8);
        assert!(
            (t_tiny * kappa - 2.5).abs() <= 1e-6,
            "{label}: discrete_transmissibility(dt->0) * kappa = {:.9}, expected 2.5",
            t_tiny * kappa
        );
    }
}

/// At `t = 0` with 3 of 20,000 individuals initially infected, `NetworkEpidemic::effective_r()`
/// equals `T * excess_degree * (S / N)` (`2.5 ± 0.01`).
#[test]
fn network_effective_r_at_start_equals_t_times_excess_degree() {
    let mut rng = Rng::with_stream(43, 1);
    let network = ContactNetwork::erdos_renyi(20_000, 10.0, &mut rng).expect("ER graph");
    let kappa = network.excess_degree();
    let params = NetworkEpidemicParams::from_r0(2.5, 0.2, kappa).expect("valid from_r0");
    let initial = [PersonId::new(0), PersonId::new(1), PersonId::new(2)];
    let sim = NetworkEpidemic::new(network, params, &initial, 44).expect("valid sim");

    let r_eff = sim.effective_r();
    let expected = 2.5 * (19_997.0 / 20_000.0);
    let t_tiny = discrete_transmissibility(params.beta_per_contact, params.gamma, 1e-8);
    assert!(
        (r_eff - 2.5).abs() <= 0.01,
        "initial effective_r() = {r_eff:.6}, expected 2.5 ± 0.01"
    );
    assert!(
        (r_eff - expected).abs() <= 1e-9,
        "initial effective_r() = {r_eff:.12}, expected {expected:.12}"
    );
    assert!(
        (r_eff - t_tiny * kappa * (19_997.0 / 20_000.0)).abs() <= 1e-6,
        "initial effective_r() = {r_eff:.9} drifted from discrete dt->0 limit"
    );
}
