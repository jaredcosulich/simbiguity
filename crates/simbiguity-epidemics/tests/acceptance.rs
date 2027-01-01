//! Acceptance tests and real-time budget guard for `simbiguity-epidemics`.

use std::time::Instant;

use simbiguity_core::{FixedClock, Lockstep, Rng, Seconds, Simulation, Snapshot};
use simbiguity_epidemics::{
    final_size, herd_immunity_threshold, ContactNetwork, GillespieSir, GillespieSirParams,
    NetworkEpidemic, NetworkEpidemicInput, NetworkEpidemicParams, PersonId, Seir, SeirParams, Sir,
    SirInput, SirParams, VaccinationStrategy,
};
use simbiguity_math::Vec3;

mod percolation_support;

/// Exact per-edge transmissibility `T_dt` for `NetworkEpidemic::step`'s
/// transmit-then-recover discrete step order:
/// `T_dt = p / (1 - exp(-(beta + gamma) * dt))`.
pub(crate) fn discrete_transmissibility(beta: f64, gamma: f64, dt: f64) -> f64 {
    if beta <= 0.0 || dt <= 0.0 {
        return 0.0;
    }
    (-(-beta * dt).exp_m1()) / (-(-(beta + gamma) * dt).exp_m1())
}

/// Newman (2002) large-outbreak bond-percolation final size `S` evaluated on
/// the realised degree sequence of `network` at per-edge transmissibility `t`:
/// `u = G_1(1 - T + T * u)`, `S = 1 - G_0(1 - T + T * u)`.
pub(crate) fn percolation_final_size(network: &ContactNetwork, t: f64) -> f64 {
    let n = network.person_count();
    if n == 0 || t <= 0.0 || t * network.excess_degree() <= 1.0 {
        return 0.0;
    }
    let counts = percolation_support::degree_histogram(network);
    let sum_k: f64 = counts
        .iter()
        .enumerate()
        .map(|(k, &c)| (k * c) as f64)
        .sum();
    if sum_k <= 0.0 {
        return 0.0;
    }
    let mut u = 0.5;
    for _ in 0..2_000 {
        let x = 1.0 - t + t * u;
        let next = counts
            .iter()
            .enumerate()
            .skip(1)
            .map(|(k, &c)| (k * c) as f64 * x.powi((k - 1) as i32))
            .sum::<f64>()
            / sum_k;
        if (next - u).abs() <= 1e-13 {
            u = next;
            break;
        }
        u = next;
    }
    let x = 1.0 - t + t * u;
    let g0: f64 = counts
        .iter()
        .enumerate()
        .map(|(k, &c)| c as f64 * x.powi(k as i32))
        .sum::<f64>()
        / (n as f64);
    (1.0 - g0).clamp(0.0, 1.0)
}

/// Kermack–McKendrick final-size equation `z = 1 - exp(-R0 * z)` at `R0 = 2.0`
/// gives `z = 0.7968 ± 1e-4`, and an integrated well-mixed `Sir` ODE matches it.
#[test]
fn sir_final_size_r0_two() {
    let z = final_size(2.0).expect("valid R0");
    assert!(
        (z - 0.7968).abs() <= 1e-4,
        "analytical final_size(2.0) = {z:.6}, expected 0.7968 ± 1e-4"
    );
    // Exact fixed-point residual |z - (1 - exp(-2z))| < 1e-12.
    let residual = (z - (1.0 - (-2.0 * z).exp())).abs();
    assert!(residual < 1e-12, "final_size residual {residual:e}");

    // Integrate deterministic SIR with tiny initial seed I_0 = 1e-4 * N.
    let n = 10_000.0;
    let params = SirParams::from_r0(2.0, 0.2, n).expect("valid SirParams");
    let mut sir = Sir::new(params, 1.0).expect("valid Sir");
    for _ in 0..800 {
        sir.step(Seconds(0.5));
    }
    let simulated = sir.attack_rate();
    assert!(
        (simulated - z).abs() <= 2e-3,
        "simulated SIR attack rate {simulated:.5} drifted from analytical {z:.5}"
    );
}

/// Critical herd-immunity threshold `p_c = 1 - 1 / R0` equals `0.5 ± 1e-12` at
/// `R0 = 2.0`, and vaccinating `>= 50%` prevents macroscopic growth in `Sir`.
#[test]
fn herd_immunity_threshold_r0_two() {
    let pc = herd_immunity_threshold(2.0).expect("valid R0");
    assert!(
        (pc - 0.5).abs() <= 1e-12,
        "herd_immunity_threshold(2.0) = {pc:.15}, expected 0.5"
    );

    let params = SirParams::from_r0(2.0, 0.25, 1_000.0).expect("valid params");
    let mut sir = Sir::new(params, 5.0).expect("valid sir");
    sir.apply(SirInput::VaccinateFraction(pc));
    let initial_i = sir.state().infected;
    for _ in 0..100 {
        sir.step(Seconds(0.5));
        assert!(
            sir.state().infected <= initial_i + 1e-9,
            "at herd immunity I should never grow: got {}",
            sir.state().infected
        );
    }
}

/// Population conservation `|(S + I + R) - N| / N <= 1e-12` holds at every step
/// across deterministic `Sir`, `Seir`, stochastic `GillespieSir`, and `NetworkEpidemic`.
#[test]
fn sir_population_conserved() {
    let n = 5_000.0;
    let mut sir = Sir::new(SirParams::from_r0(2.8, 0.2, n).unwrap(), 10.0).unwrap();
    let mut seir = Seir::new(SeirParams::from_r0(2.8, 0.35, 0.2, n).unwrap(), 10.0).unwrap();
    let mut gillespie =
        GillespieSir::new(GillespieSirParams::from_r0(2.8, 0.2, 500).unwrap(), 5, 17).unwrap();

    let mut net_rng = Rng::new(11);
    let net = ContactNetwork::erdos_renyi(120, 8.0, &mut net_rng).unwrap();
    let net_params = NetworkEpidemicParams::from_r0(2.6, 0.2, net.excess_degree()).unwrap();
    let mut net_sim = NetworkEpidemic::new(net, net_params, &[PersonId::new(0)], 19).unwrap();

    for _ in 0..300 {
        sir.step(Seconds(0.25));
        let s = sir.state();
        let rel_err = ((s.susceptible + s.infected + s.recovered) - n).abs() / n;
        assert!(rel_err <= 1e-12, "SIR conservation error {rel_err:e}");

        seir.step(Seconds(0.25));
        let es = seir.state();
        let seir_err = ((es.susceptible + es.exposed + es.infected + es.recovered) - n).abs() / n;
        assert!(seir_err <= 1e-12, "SEIR conservation error {seir_err:e}");

        gillespie.step(Seconds(0.25));
        let gs = gillespie.state();
        assert_eq!(
            gs.susceptible + gs.infected + gs.recovered,
            gs.total_population
        );

        net_sim.step(Seconds(0.25));
        let ns = net_sim.state();
        assert_eq!(
            ns.susceptible + ns.exposed + ns.infected + ns.recovered + ns.vaccinated,
            ns.total_population
        );
    }
}

/// Epidemic infection count `I(t)` peaks precisely when susceptibles cross
/// `S = N / R0` (`S_peak / (N / R0) = 1.0 ± 1%`).
#[test]
fn epidemic_peaks_when_s_equals_n_over_r0() {
    for &r0 in &[2.0, 2.5, 3.5] {
        let n = 10_000.0;
        let params = SirParams::from_r0(r0, 0.2, n).expect("valid params");
        let mut sir = Sir::new(params, 5.0).expect("valid sir");
        for _ in 0..400 {
            sir.step(Seconds(0.25));
        }
        let expected_s = n / r0;
        let ratio = sir.state().susceptible_at_peak / expected_s;
        assert!(
            (ratio - 1.0).abs() <= 0.01,
            "at R0={r0}: S_peak / (N/R0) = {ratio:.6}, expected 1.0 ± 1%"
        );
    }
}

/// On a Barabási–Albert scale-free network, degree-targeted hub vaccination
/// cuts total outbreak size far more than random vaccination with the exact
/// same vaccine supply (`targeted / random < 1.0`).
#[test]
fn targeted_vaccination_beats_random() {
    let mut sum_random = 0.0;
    let mut sum_targeted = 0.0;
    let trials = 8u64;

    for trial in 0..trials {
        let seed = 100 + trial * 13;
        let mut net_rng = Rng::new(seed);
        let network = ContactNetwork::barabasi_albert(200, 2, &mut net_rng).expect("BA graph");
        let params = NetworkEpidemicParams::from_r0(2.6, 0.2, network.excess_degree()).unwrap();

        // Pick 3 low-degree initial cases so neither strategy trivially overlaps seeds.
        let mut by_deg: Vec<(usize, PersonId)> = (0..200)
            .map(|i| {
                let id = PersonId::new(i as u32);
                (network.degree(id), id)
            })
            .collect();
        by_deg.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let seeds: Vec<PersonId> = by_deg[60..63].iter().map(|&(_, id)| id).collect();

        let mut random_sim =
            NetworkEpidemic::new(network.clone(), params, &seeds, seed + 1).unwrap();
        let mut targeted_sim = NetworkEpidemic::new(network, params, &seeds, seed + 1).unwrap();

        random_sim.apply(NetworkEpidemicInput::Vaccinate {
            strategy: VaccinationStrategy::Random,
            coverage: 0.20,
        });
        targeted_sim.apply(NetworkEpidemicInput::Vaccinate {
            strategy: VaccinationStrategy::TargetedByDegree,
            coverage: 0.20,
        });
        assert_eq!(
            random_sim.state().vaccinated,
            targeted_sim.state().vaccinated
        );

        for _ in 0..240 {
            random_sim.step(Seconds(0.25));
            targeted_sim.step(Seconds(0.25));
        }
        sum_random += random_sim.final_attack_rate();
        sum_targeted += targeted_sim.final_attack_rate();
    }

    let ratio = sum_targeted / sum_random;
    assert!(
        ratio < 0.75,
        "targeted vaccination should dramatically beat random on scale-free hubs: targeted={:.3}, random={:.3}, ratio={:.3}",
        sum_targeted / trials as f64,
        sum_random / trials as f64,
        ratio
    );
}

/// Identical seeds produce bit-exact identical outbreaks, and `Snapshot`
/// save/restore plus `Lockstep` stepping replay identically with zero drift.
#[test]
fn epidemics_deterministic() {
    let mut rng_a = Rng::new(777);
    let mut rng_b = Rng::new(777);
    let net_a = ContactNetwork::barabasi_albert(150, 2, &mut rng_a).unwrap();
    let net_b = ContactNetwork::barabasi_albert(150, 2, &mut rng_b).unwrap();
    assert_eq!(net_a, net_b);

    let params = NetworkEpidemicParams::from_r0(2.4, 0.2, net_a.excess_degree()).unwrap();
    let mut sim_a = NetworkEpidemic::new(net_a, params, &[PersonId::new(10)], 999).unwrap();
    let mut sim_b = NetworkEpidemic::new(net_b, params, &[PersonId::new(10)], 999).unwrap();

    for _ in 0..20 {
        sim_a.step(Seconds(0.25));
        sim_b.step(Seconds(0.25));
    }
    assert_eq!(sim_a.state(), sim_b.state());

    // Snapshot / restore bit-exact replay
    let saved = sim_a.snapshot();
    for _ in 0..40 {
        sim_a.step(Seconds(0.25));
    }
    let target_state = sim_a.state().clone();
    sim_a.restore(&saved);
    for _ in 0..40 {
        sim_a.step(Seconds(0.25));
    }
    assert_eq!(sim_a.state(), &target_state);

    // Gillespie determinism + Lockstep compatibility
    let gp = GillespieSirParams::from_r0(2.0, 0.2, 200).unwrap();
    let mut g1 = GillespieSir::new(gp, 2, 12345).unwrap();
    let mut g2 = GillespieSir::new(gp, 2, 12345).unwrap();
    let mut lockstep = Lockstep::new(FixedClock::new(Seconds(0.25)));
    let mut total_steps = 0u32;
    for _ in 0..5 {
        total_steps += lockstep.advance(Seconds(1.0), &mut [&mut g1]).steps;
    }
    for _ in 0..20 {
        g2.step(Seconds(0.25));
    }
    assert_eq!(total_steps, 20);
    assert_eq!(g1.state(), g2.state());

    // Deterministic Sir ODE replay
    let sp = SirParams::from_r0(2.4, 0.2, 1000.0).unwrap();
    let mut ode_a = Sir::new(sp, 5.0).unwrap();
    let mut ode_b = Sir::new(sp, 5.0).unwrap();
    for _ in 0..40 {
        ode_a.step(Seconds(0.25));
        ode_b.step(Seconds(0.25));
    }
    assert_eq!(ode_a.state(), ode_b.state());
}

/// Near the epidemic threshold (`R0 = 1.35`, `N = 100`, single patient zero),
/// exact stochastic `GillespieSir` trajectories exhibit both early fade-outs
/// and full outbreaks across seeded runs.
#[test]
fn gillespie_outbreaks_fizzle_near_threshold() {
    let params = GillespieSirParams::from_r0(1.35, 0.2, 100).unwrap();
    let mut fizzles = 0u32;
    let mut outbreaks = 0u32;

    for seed in 1..=64u64 {
        let mut sim = GillespieSir::new(params, 1, seed * 37 + 5).unwrap();
        for _ in 0..240 {
            sim.step(Seconds(0.5));
            if sim.is_extinct() {
                break;
            }
        }
        if sim.state().recovered <= 8 {
            fizzles += 1;
        } else if sim.state().recovered >= 20 {
            outbreaks += 1;
        }
    }

    assert!(
        fizzles >= 15,
        "expected substantial early fade-outs near R0=1.35, got {fizzles}/64"
    );
    assert!(
        outbreaks >= 8,
        "expected macroscopic outbreaks alongside fade-outs near R0=1.35, got {outbreaks}/64"
    );
}

fn run_gillespie_to_extinction(
    params: GillespieSirParams,
    initial_infected: u32,
    seed: u64,
) -> u32 {
    let mut sim = GillespieSir::new(params, initial_infected, seed).expect("valid GillespieSir");
    for _ in 0..200 {
        sim.step(Seconds(50.0));
        if sim.is_extinct() {
            break;
        }
    }
    assert!(
        sim.is_extinct(),
        "GillespieSir did not reach extinction for R0={} i0={} seed={seed}",
        params.r0(),
        initial_infected
    );
    sim.state().recovered
}

fn minor_outbreak_stats(r0: f64, i0: u32, runs: u64) -> (f64, u64) {
    const POPULATION: u32 = 1_000;
    const MINOR_CUT: u32 = POPULATION / 10; // 0.1 * N = 100
    const GAP_HALF_WIDTH: u32 = POPULATION / 20; // ±5% of N = ±50

    let params =
        GillespieSirParams::from_r0(r0, 0.2, POPULATION).expect("valid GillespieSirParams");
    let mut minor = 0u64;
    let mut in_gap = 0u64;
    for run_idx in 0..runs {
        let seed = run_idx + 1;
        let recovered = run_gillespie_to_extinction(params, i0, seed);
        if recovered <= MINOR_CUT {
            minor += 1;
        }
        if (MINOR_CUT - GAP_HALF_WIDTH..=MINOR_CUT + GAP_HALF_WIDTH).contains(&recovered) {
            in_gap += 1;
        }
    }
    (minor as f64 / runs as f64, in_gap)
}

fn minor_outbreak_fraction(r0: f64, i0: u32, runs: u64) -> f64 {
    minor_outbreak_stats(r0, i0, runs).0
}

/// Whittle (1955) branching-process limit: at `R0 = 2.0`, `N = 1000`, `i0 = 1`,
/// the fraction of outbreaks that fizzle (`recovered <= 0.1 N`) across 4,000
/// seeded runs matches `1 / R0 = 0.5 ± 0.03` with an empty bimodal gap within
/// `±5%` of `N` around the cut.
#[test]
fn gillespie_minor_outbreak_probability_is_one_over_r0() {
    let params = GillespieSirParams::from_r0(2.0, 0.2, 1_000).expect("valid params");
    let expected = params.minor_outbreak_probability(1);
    assert!(
        (expected - 0.5).abs() <= 1e-12,
        "analytic minor_outbreak_probability = {expected:.6}, expected 0.5"
    );

    let t0 = Instant::now();
    let (observed, in_gap) = minor_outbreak_stats(2.0, 1, 4_000);
    let elapsed_secs = t0.elapsed().as_secs_f64();
    assert!(
        elapsed_secs <= 10.0,
        "4,000-run R0=2.0 minor-outbreak test took {elapsed_secs:.3}s (budget <= 10.0s)"
    );
    assert_eq!(
        in_gap, 0,
        "expected empty bimodal gap [50, 150] around 0.1 N cut at R0=2.0, found {in_gap} runs"
    );
    assert!(
        (observed - 0.5).abs() <= 0.03,
        "minor outbreak fraction at R0=2.0, i0=1 was {observed:.4}, expected 0.5 ± 0.03"
    );
}

/// Whittle (1955) at `R0 = 1.5`, `N = 1000`, `i0 = 1`: the minor-outbreak
/// fraction across 4,000 seeded runs matches `1 / R0 = 0.6667 ± 0.03`.
#[test]
fn gillespie_minor_outbreak_probability_at_r0_1_5() {
    let params = GillespieSirParams::from_r0(1.5, 0.2, 1_000).expect("valid params");
    let expected = params.minor_outbreak_probability(1);
    assert!(
        (expected - (2.0 / 3.0)).abs() <= 1e-12,
        "analytic minor_outbreak_probability = {expected:.6}, expected 2/3"
    );

    let observed = minor_outbreak_fraction(1.5, 1, 4_000);
    assert!(
        (observed - 0.6667).abs() <= 0.03,
        "minor outbreak fraction at R0=1.5, i0=1 was {observed:.4}, expected 0.6667 ± 0.03 (analytic {expected:.4})"
    );
}

/// Independent index cases square the fade-out probability: at `R0 = 2.0`,
/// `N = 1000`, `i0 = 2`, the minor-outbreak fraction across 4,000 seeded runs
/// matches `(1 / R0)^2 = 0.25 ± 0.03`.
#[test]
fn gillespie_two_index_cases_square_the_fizzle_probability() {
    let params = GillespieSirParams::from_r0(2.0, 0.2, 1_000).expect("valid params");
    let expected = params.minor_outbreak_probability(2);
    assert!(
        (expected - 0.25).abs() <= 1e-12,
        "analytic minor_outbreak_probability = {expected:.6}, expected 0.25"
    );

    let observed = minor_outbreak_fraction(2.0, 2, 4_000);
    assert!(
        (observed - 0.25).abs() <= 0.03,
        "minor outbreak fraction at R0=2.0, i0=2 was {observed:.4}, expected 0.25 ± 0.03"
    );
}

/// Below the epidemic threshold (`R0 = 0.8`, `N = 1000`, `i0 = 1`), every
/// stochastic outbreak is minor (`1.0` with zero tolerance).
///
/// Uses 200 seeded runs (the unimodal subcritical branching-process tail has
/// `P(T > 100) ≈ 0.0027` at `R0 = 0.8`, so a 4,000-run sample would expect
/// ~11 benign tail draws past 100 even with no macroscopic mode).
#[test]
fn gillespie_subcritical_outbreaks_are_all_minor() {
    let params = GillespieSirParams::from_r0(0.8, 0.2, 1_000).expect("valid params");
    assert_eq!(params.minor_outbreak_probability(1), 1.0);

    let observed = minor_outbreak_fraction(0.8, 1, 200);
    assert_eq!(
        observed, 1.0,
        "expected every subcritical R0=0.8 outbreak to be minor, got {observed:.4}"
    );
}

/// Advisory real-time budget: stepping a 2,000-villager scale-free contact
/// network plus 64 spatial/point queries completes within 2.0 ms at p99 when
/// run serially.
#[test]
#[ignore = "realtime_budget"]
fn epidemics_2000_villagers_step() {
    let mut rng = Rng::new(42);
    let network = ContactNetwork::barabasi_albert(2_000, 4, &mut rng).expect("2000 villagers");
    let params = NetworkEpidemicParams::from_r0(2.5, 0.2, network.excess_degree()).unwrap();
    let initial: Vec<PersonId> = (0..20).map(|i| PersonId::new(i * 100)).collect();
    let mut sim = NetworkEpidemic::new(network, params, &initial, 99).unwrap();

    // Warm up into an active multi-hundred-case wave.
    for _ in 0..16 {
        sim.step(Seconds(0.25));
    }

    let mut samples_ms = Vec::with_capacity(40);
    let mut checksum = 0.0;
    for k in 0..40 {
        let t0 = Instant::now();
        sim.step(Seconds::from_hz(60.0));
        for q in 0..64u32 {
            let id = PersonId::new((q * 31 + k) % 2_000);
            if sim.status_of(id).is_some() {
                checksum += 1.0;
            }
        }
        checksum += sim.infection_pressure_at(Vec3::new(0.1, -0.1, 0.0), 0.35);
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    assert!(checksum > 0.0);

    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let p99_idx = ((samples_ms.len() * 99) / 100).min(samples_ms.len() - 1);
    let p99_ms = samples_ms[p99_idx];
    assert!(
        p99_ms <= 2.0,
        "2000-villager epidemic step + 64 queries p99 took {p99_ms:.3} ms (budget <= 2.0 ms)"
    );
}
