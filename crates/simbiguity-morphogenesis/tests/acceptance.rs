//! Physical acceptance tests for `simbiguity-morphogenesis`, matching the
//! plan's acceptance table: exact uniform steady state, Schnakenberg FFT
//! wavelength vs linear Turing theory, sub-threshold decay to uniform,
//! Murray's narrow-tail rings vs wide-body spots, bit-exact determinism, and
//! the 256x256 same-run ratio step regression guard.

use simbiguity_morphogenesis::{
    critical_diffusion_ratio, fastest_wavelength, presets, turing_unstable, Domain, Model, Pattern,
    Schnakenberg,
};

/// Exact homogeneous steady state remains bit-for-bit uniform with zero drift
/// when stepped without symmetry-breaking noise (all three kinetic models).
#[test]
fn uniform_state_stays_uniform_without_noise() {
    let models = [
        presets::leopard_model(),
        presets::mitosis_model(),
        presets::gierer_meinhardt_spots_model(),
    ];
    for model in models {
        let domain = Domain::plane(32, 32, 1.0).expect("valid plane");
        let mut pat = Pattern::new(model, domain, 42).expect("construct pattern");
        let (u0, v0) = model.steady_state();
        let dt = match model {
            Model::GrayScott(_) => 1.0,
            _ => 0.05,
        };
        for _ in 0..100 {
            pat.step_dt(dt).expect("step");
        }
        let max_u_diff = pat
            .u_field()
            .iter()
            .map(|&val| (val - u0).abs())
            .fold(0.0_f64, f64::max);
        let max_v_diff = pat
            .v_field()
            .iter()
            .map(|&val| (val - v0).abs())
            .fold(0.0_f64, f64::max);
        assert_eq!(max_u_diff, 0.0, "u drifted from exact steady state");
        assert_eq!(max_v_diff, 0.0, "v drifted from exact steady state");
    }
}

/// Dominant pattern wavelength measured by 2D FFT on a matured Schnakenberg
/// coat matches the linear-stability prediction `2π / k_peak` within ±10%.
#[test]
fn pattern_wavelength_matches_linear_theory() {
    let model = presets::leopard_model();
    assert!(turing_unstable(&model));
    let lambda_theory = fastest_wavelength(&model).expect("unstable Schnakenberg has lambda*");

    let domain = Domain::plane(64, 64, 1.0).expect("valid 64x64 plane");
    let mut pat = Pattern::new(model, domain, 42).expect("construct pattern");
    pat.seed_noise(0.05);
    for _ in 0..380 {
        pat.step_dt(0.05).expect("step");
    }

    let lambda_fft = pat.dominant_wavelength().expect("power-of-two FFT");
    let ratio = lambda_fft / lambda_theory;
    assert!(
        (ratio - 1.0).abs() <= 0.10,
        "expected FFT/theory wavelength ratio in 0.90..1.10, got {ratio:.4} (fft={lambda_fft:.3}, theory={lambda_theory:.3})"
    );
}

/// Perturbations in a parameter regime outside the Turing band (`d < d_c`)
/// decay smoothly back to uniform (`contrast <= 1e-6`).
#[test]
fn stable_parameters_decay_to_uniform() {
    let base = presets::leopard_model();
    let d_c = critical_diffusion_ratio(&base).expect("Schnakenberg has finite d_c");
    assert!(d_c > 8.0 && d_c < 9.0, "expected d_c ~ 8.59, got {d_c:.4}");

    let stable_model = base
        .with_diffusion_ratio(4.0)
        .expect("positive diffusion ratio");
    assert!(!turing_unstable(&stable_model));

    let domain = Domain::plane(32, 32, 1.0).expect("valid plane");
    let mut pat = Pattern::new(stable_model, domain, 7).expect("construct pattern");
    pat.seed_noise(0.05);
    assert!(
        pat.u_field()
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max)
            - pat.u_field().iter().copied().fold(f64::INFINITY, f64::min)
            > 0.01
    );

    for _ in 0..1200 {
        pat.step_dt(0.05).expect("step");
    }
    let contrast = simbiguity_core::Simulation::state(&pat).contrast;
    assert!(
        contrast <= 1e-6,
        "expected sub-threshold contrast <= 1e-6, got {contrast:.3e}"
    );
}

/// Murray (1981): identical Schnakenberg kinetics produce isotropic spots on a
/// wide body (low anisotropy) and transverse rings on a narrow tail cylinder
/// whose circumference is smaller than `λ*` (high anisotropy near 1).
#[test]
fn narrow_tail_makes_stripes_body_makes_spots() {
    let model = presets::leopard_model();
    let lambda_star = fastest_wavelength(&model).expect("Schnakenberg wavelength");

    let body_domain = Domain::plane(64, 64, 1.0).expect("wide body");
    let mut body = Pattern::new(model, body_domain, 42).expect("body pattern");
    body.seed_noise(0.05);

    let narrow_c = 4.5;
    assert!(
        narrow_c < lambda_star,
        "tail circumference {narrow_c} must lie below lambda* {lambda_star:.2}"
    );
    let tail_domain = Domain::tapered_cylinder(72, 12, 72.0, 26.0, narrow_c).expect("tapered tail");
    let mut tail = Pattern::new(model, tail_domain, 42 ^ 0x5A17_9E37).expect("tail pattern");
    tail.seed_noise(0.05);

    for _ in 0..420 {
        body.step_dt(0.05).expect("step body");
        tail.step_dt(0.05).expect("step tail");
    }

    let body_aniso = body.anisotropy();
    let tail_tip_aniso = tail.region_anisotropy(54, 72);
    assert!(
        body_aniso < 0.25,
        "wide body should form isotropic spots (anisotropy < 0.25), got {body_aniso:.3}"
    );
    assert!(
        tail_tip_aniso > 0.90,
        "narrow tail tip should form transverse rings (anisotropy > 0.90), got {tail_tip_aniso:.3}"
    );

    // Pure narrow cylinder also aligns strictly into transverse rings (+1 alignment).
    let pure_tail_domain = Domain::cylinder(64, 12, 64.0, narrow_c).expect("narrow cylinder");
    let mut pure_tail = Pattern::new(model, pure_tail_domain, 99).expect("pure tail");
    pure_tail.seed_noise(0.05);
    for _ in 0..420 {
        pure_tail.step_dt(0.05).expect("step pure tail");
    }
    assert!(
        pure_tail.stripe_alignment() > 0.95,
        "expected transverse rings (+1 alignment), got {:.3}",
        pure_tail.stripe_alignment()
    );
}

/// Identical seeds produce bit-exact identical concentration fields across
/// repeated runs on planes and tapering cylinders.
#[test]
fn patterns_deterministic() {
    let model = Model::Schnakenberg(
        Schnakenberg::new(0.1, 0.9, 1.0, 1.0, 20.0).expect("valid Schnakenberg"),
    );
    let plane = Domain::plane(32, 32, 1.0).expect("plane");
    let mut a = Pattern::new(model, plane, 12345).expect("a");
    let mut b = Pattern::new(model, plane, 12345).expect("b");
    a.seed_noise(0.05);
    b.seed_noise(0.05);

    for _ in 0..120 {
        a.step_dt(0.05).expect("step a");
        b.step_dt(0.05).expect("step b");
    }
    assert_eq!(a.u_field(), b.u_field());
    assert_eq!(a.v_field(), b.v_field());

    let tail = Domain::tapered_cylinder(36, 10, 36.0, 20.0, 4.5)
        .expect("tapered tail")
        .with_growth_rate(0.01)
        .expect("growth");
    let mut ta = Pattern::new(model, tail, 9876).expect("ta");
    let mut tb = Pattern::new(model, tail, 9876).expect("tb");
    ta.seed_noise(0.05);
    tb.seed_noise(0.05);
    for _ in 0..80 {
        ta.step_dt(0.05).expect("step ta");
        tb.step_dt(0.05).expect("step tb");
    }
    assert_eq!(ta.u_field(), tb.u_field());
    assert_eq!(ta.v_field(), tb.v_field());
}

/// Advisory performance regression guard: stepping a 256x256 explicit
/// reaction-diffusion grid stays within a machine-independent same-run ratio
/// against `throughput_reference_work_loop` across interleaved rounds.
///
/// Reference iterations (`800_000`) are sized to ~68% of 5 steps (~9.5 ms vs
/// ~14.0 ms on 2.20 GHz Broadwell x86_64) across 5 interleaved rounds so
/// parallel test contention lands evenly on both sides.
/// Measured x86_64 baseline: ~1.46× (`MAX_RATIO = 3.0`, ~2.1× headroom).
#[test]
#[ignore = "same_run_ratio"]
fn pattern_256x256_step() {
    let model = presets::mitosis_model();
    let domain = Domain::plane(256, 256, 1.0).expect("256x256 plane");
    let mut pat = Pattern::new(model, domain, 42).expect("256x256 pattern");
    pat.seed_spot(0.5, 0.5, 0.08);

    // Warm up caches before timing interleaved rounds.
    for _ in 0..5 {
        pat.step_dt(1.0).expect("warmup step");
    }

    const ROUNDS: usize = 5;
    const STEPS_PER_ROUND: usize = 5;
    const REF_ITERS: u32 = 800_000;
    // Measured on Broadwell x86_64 (~1.46× median; ~14.0 ms vs ~9.5 ms ref);
    // 3.0× gives ~2.1× headroom across x86_64/ARM and parallel CI load.
    const MAX_RATIO: f64 = 3.0;

    let measurement = simbiguity_core::timing::measure_interleaved_ratio(
        ROUNDS,
        || {
            for _ in 0..STEPS_PER_ROUND {
                pat.step_dt(1.0).expect("timed step");
            }
        },
        || {
            let _ = simbiguity_core::timing::throughput_reference_work_loop(REF_ITERS);
        },
    );
    assert!(pat.u_field().iter().all(|v| v.is_finite()));
    assert!(pat.v_field().iter().all(|v| v.is_finite()));
    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "pattern_256x256_step",
    ) {
        panic!("{msg}");
    }
}

/// Plan acceptance test: implicit ADI advances a stiff Schnakenberg Turing
/// pattern at least 3× faster than explicit CFL-limited substeps while
/// matching the explicit trajectory at matched accuracy.
#[test]
#[ignore = "same_run_ratio"]
fn morphogenesis_step_speedup_implicit() {
    // Stiff Schnakenberg regime on a fine 64x64 grid (dx = 0.5, d_v = 20):
    // explicit CFL bound is 0.42 / (20 * (4 + 4)) = 0.002625, forcing ~20
    // explicit substeps per dt = 0.05 whereas implicit ADI takes 1 step.
    let model = presets::leopard_model();
    let domain = Domain::plane(64, 64, 0.5).expect("valid 64x64 fine plane");
    let mut implicit_pat = Pattern::new(model, domain, 42).expect("implicit pattern");
    implicit_pat.seed_noise(0.05);

    let (d_u, d_v) = model.diffusions();
    let dx = domain.dx(1.0);
    let inv_dx2 = 1.0 / (dx * dx);
    let dt = 0.05;
    let dt_cfl = 0.42 / (d_v.max(d_u) * 2.0 * inv_dx2);
    let substeps = ((dt / dt_cfl).ceil() as usize).max(1);
    let sub_dt = dt / (substeps as f64);

    let mut exp_u = implicit_pat.u_field().to_vec();
    let mut exp_v = implicit_pat.v_field().to_vec();
    let mut exp_u_next = exp_u.clone();
    let mut exp_v_next = exp_v.clone();

    let w = domain.width;
    let h = domain.height;
    let du = d_u * inv_dx2;
    let dv = d_v * inv_dx2;
    const ROUNDS: usize = 5;
    const STEPS_PER_ROUND: usize = 8;
    // Implicit ADI must be >= 3x faster than CFL-limited explicit substeps
    // (implicit / explicit <= 1 / 3).
    const MAX_RATIO: f64 = 1.0 / 3.0;

    let measurement = simbiguity_core::timing::measure_interleaved_ratio(
        ROUNDS,
        || {
            for _ in 0..STEPS_PER_ROUND {
                implicit_pat.step_dt(dt).expect("implicit step");
            }
        },
        || {
            for _ in 0..STEPS_PER_ROUND {
                for _ in 0..substeps {
                    for y in 0..h {
                        let row = y * w;
                        let row_up = (if y == 0 { h - 1 } else { y - 1 }) * w;
                        let row_dn = (if y + 1 == h { 0 } else { y + 1 }) * w;
                        for x in 0..w {
                            let xl = if x == 0 { w - 1 } else { x - 1 };
                            let xr = if x + 1 == w { 0 } else { x + 1 };
                            let i = row + x;
                            let uc = exp_u[i];
                            let vc = exp_v[i];
                            let lap_u = du
                                * (exp_u[row + xl]
                                    + exp_u[row + xr]
                                    + exp_u[row_up + x]
                                    + exp_u[row_dn + x]
                                    - 4.0 * uc);
                            let lap_v = dv
                                * (exp_v[row + xl]
                                    + exp_v[row + xr]
                                    + exp_v[row_up + x]
                                    + exp_v[row_dn + x]
                                    - 4.0 * vc);
                            let (ru, rv) = model.react(uc, vc);
                            exp_u_next[i] = uc + sub_dt * (ru + lap_u);
                            exp_v_next[i] = vc + sub_dt * (rv + lap_v);
                        }
                    }
                    core::mem::swap(&mut exp_u, &mut exp_u_next);
                    core::mem::swap(&mut exp_v, &mut exp_v_next);
                }
            }
        },
    );

    // Matched accuracy against explicit reference trajectory after all rounds.
    let max_u_err = implicit_pat
        .u_field()
        .iter()
        .zip(&exp_u)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f64, f64::max);
    let max_v_err = implicit_pat
        .v_field()
        .iter()
        .zip(&exp_v)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f64, f64::max);
    assert!(
        max_u_err < 0.05 && max_v_err < 0.05,
        "implicit ADI diverged from explicit reference: max_u_err={max_u_err:.4}, max_v_err={max_v_err:.4}"
    );

    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "morphogenesis_step_speedup_implicit",
    ) {
        panic!("{msg}");
    }
}
