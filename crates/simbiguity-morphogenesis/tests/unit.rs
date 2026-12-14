//! Unit tests for `simbiguity-morphogenesis` covering kinetic models, domain
//! geometries & growth, linear stability analysis, named presets, bilinear
//! point queries, `Simulation` / `Snapshot` / `Lockstep` integration, and
//! error validation.

use core::f64::consts::TAU;

use simbiguity_core::{FixedClock, Lockstep, Seconds, Simulation, Snapshot};
use simbiguity_morphogenesis::{
    critical_diffusion_ratio, dispersion, fastest_wavelength, fastest_wavenumber, growth_rate_at,
    presets, turing_unstable, unstable_band, Domain, GiererMeinhardt, GrayScott, Model,
    MorphogenesisError, Pattern, PatternInput, Preset, Schnakenberg,
};

/// Verifies exact steady states (`react == 0`) and finite-difference-checked
/// analytical Jacobians for Schnakenberg, Gray-Scott, and Gierer-Meinhardt.
#[test]
fn models_steady_states_and_jacobians_are_exact() {
    let sc = Schnakenberg::new(0.1, 0.9, 1.5, 1.0, 20.0).expect("valid Schnakenberg");
    let (u, v) = sc.steady_state();
    let (ru, rv) = sc.react(u, v);
    assert!(ru.abs() < 1e-12 && rv.abs() < 1e-12);
    let j = sc.jacobian();
    let eps = 1e-7;
    let (ru_du, rv_du) = sc.react(u + eps, v);
    let (ru_dv, rv_dv) = sc.react(u, v + eps);
    assert!(((ru_du - ru) / eps - j.f_u).abs() < 1e-5);
    assert!(((ru_dv - ru) / eps - j.f_v).abs() < 1e-5);
    assert!(((rv_du - rv) / eps - j.g_u).abs() < 1e-5);
    assert!(((rv_dv - rv) / eps - j.g_v).abs() < 1e-5);

    let gs = GrayScott::new(0.055, 0.062, 0.16, 0.08).expect("valid GrayScott");
    let (gu, gv) = gs.nontrivial_steady_state().expect("upper branch exists");
    let (gru, grv) = gs.react(gu, gv);
    assert!(gru.abs() < 1e-12 && grv.abs() < 1e-12);
    let gj = gs.jacobian();
    let (gru_du, grv_du) = gs.react(gu + eps, gv);
    assert!(((gru_du - gru) / eps - gj.f_u).abs() < 1e-5);
    assert!(((grv_du - grv) / eps - gj.g_u).abs() < 1e-5);

    // Parameter point beyond saddle-node boundary has only trivial steady state.
    let gs_trivial = GrayScott::new(0.01, 0.08, 0.16, 0.08).expect("valid GrayScott");
    assert!(gs_trivial.nontrivial_steady_state().is_none());

    let gm =
        GiererMeinhardt::new(0.02, 1.0, 1.5, 0.05, 1.0, 0.5, 15.0).expect("valid GiererMeinhardt");
    let (mu, mv) = gm.steady_state();
    let (mru, mrv) = gm.react(mu, mv);
    assert!(mru.abs() < 1e-11 && mrv.abs() < 1e-11);
    let mj = gm.jacobian();
    let (mru_du, mrv_du) = gm.react(mu + eps, mv);
    let (mru_dv, mrv_dv) = gm.react(mu, mv + eps);
    assert!(((mru_du - mru) / eps - mj.f_u).abs() < 1e-4);
    assert!(((mru_dv - mru) / eps - mj.f_v).abs() < 1e-4);
    assert!(((mrv_du - mrv) / eps - mj.g_u).abs() < 1e-4);
    assert!(((mrv_dv - mrv) / eps - mj.g_v).abs() < 1e-4);
}

/// Verifies invalid kinetic parameter rejection and live diffusion-ratio updates
/// across Turing and Gray-Scott models.
#[test]
fn model_validation_and_diffusion_ratio_updates() {
    assert!(matches!(
        GrayScott::new(0.0, 0.06, 0.16, 0.08),
        Err(MorphogenesisError::InvalidParameter { name: "feed", .. })
    ));
    assert!(matches!(
        Schnakenberg::new(-0.1, 0.9, 1.0, 1.0, 20.0),
        Err(MorphogenesisError::InvalidParameter { name: "a", .. })
    ));
    assert!(matches!(
        GiererMeinhardt::new(0.02, 0.0, 1.5, 0.0, 1.0, 0.5, 15.0),
        Err(MorphogenesisError::InvalidParameter { name: "mu_u", .. })
    ));

    let m = presets::leopard_model();
    assert!((m.diffusion_ratio() - 20.0).abs() < 1e-12);
    let m2 = m.with_diffusion_ratio(12.5).expect("valid ratio");
    assert!((m2.diffusion_ratio() - 12.5).abs() < 1e-12);
    assert!(m.with_diffusion_ratio(-1.0).is_err());

    let gs = presets::mitosis_model();
    assert!((gs.diffusion_ratio() - 2.0).abs() < 1e-12);
    let gs2 = gs.with_diffusion_ratio(4.0).expect("valid ratio");
    assert!((gs2.diffusion_ratio() - 4.0).abs() < 1e-12);
}

/// Verifies dispersion eigenvalues, unstable wavenumber band, fastest wavelength,
/// and the exact critical diffusion ratio threshold.
#[test]
fn stability_dispersion_matches_band_and_critical_ratio() {
    let model = presets::leopard_model();
    assert!(turing_unstable(&model));
    let (k_min, k_max) = unstable_band(&model).expect("band");
    let k_peak = fastest_wavenumber(&model).expect("peak");
    let wl = fastest_wavelength(&model).expect("wavelength");

    assert!(k_min > 0.0 && k_peak > k_min && k_peak < k_max);
    assert!((wl - TAU / k_peak).abs() < 1e-12);

    // Dispersion is negative at k = 0, positive inside (k_min, k_max), and peaks at k_peak.
    let pts = dispersion(&model, &[0.0, k_min * 0.5, k_peak, k_max * 1.5]);
    assert!(pts[0].growth_rate < 0.0);
    assert!(pts[1].growth_rate < 0.0);
    assert!(pts[2].growth_rate > 0.0);
    assert!(pts[3].growth_rate < 0.0);
    assert!(
        growth_rate_at(&model, k_peak).growth_rate
            >= growth_rate_at(&model, k_peak + 0.05).growth_rate
    );

    let d_c = critical_diffusion_ratio(&model).expect("d_c");
    let below = model.with_diffusion_ratio(d_c - 0.05).expect("below");
    let above = model.with_diffusion_ratio(d_c + 0.05).expect("above");
    assert!(!turing_unstable(&below));
    assert!(unstable_band(&below).is_none());
    assert!(fastest_wavelength(&below).is_none());
    assert!(turing_unstable(&above));
}

/// Verifies domain dimension validation, cylinder and tapered-tail metrics,
/// and growth-rate scaling.
#[test]
fn domain_geometry_metrics_and_validation() {
    assert!(matches!(
        Domain::plane(1, 8, 1.0),
        Err(MorphogenesisError::InvalidGridDimensions {
            width: 1,
            height: 8
        })
    ));
    assert!(Domain::plane(8, 8, -1.0).is_err());
    assert!(Domain::plane_extents(8, 8, 16.0, 12.0).is_ok());

    let cyl = Domain::cylinder(16, 8, 32.0, 10.0)
        .expect("cylinder")
        .with_growth_rate(0.05)
        .expect("growth");
    assert!(!cyl.periodic_x());
    assert!(!cyl.is_empty());
    assert_eq!(cyl.len(), 128);
    assert!((cyl.dx(2.0) - 4.0).abs() < 1e-12);
    assert!((cyl.circumference_at_col(5, 2.0) - 20.0).abs() < 1e-12);
    assert!((cyl.radius_at_col(0, 1.0) - 10.0 / TAU).abs() < 1e-12);

    let tail = Domain::tapered_cylinder(11, 8, 20.0, 24.0, 4.0).expect("tapered");
    assert!((tail.circumference_at_col(0, 1.0) - 24.0).abs() < 1e-12);
    assert!((tail.circumference_at_col(5, 1.0) - 14.0).abs() < 1e-12);
    assert!((tail.circumference_at_col(10, 1.0) - 4.0).abs() < 1e-12);
    assert!((tail.min_spacing(1.0) - 0.5).abs() < 1e-12);
}

/// Verifies bit-exact Snapshot save/restore (including RNG and growth scale)
/// and fixed-step Lockstep advancement.
#[test]
fn snapshot_restore_and_lockstep_are_bit_exact() {
    let model = presets::leopard_model();
    let domain = Domain::plane(16, 16, 1.0)
        .expect("plane")
        .with_growth_rate(0.01)
        .expect("growth");
    let mut pat = Pattern::new(model, domain, 77).expect("pattern");
    pat.apply(PatternInput::AddNoise { amplitude: 0.04 });
    pat.apply(PatternInput::PaintSpot {
        u: 0.5,
        v: 0.5,
        radius: 0.1,
    });
    pat.step(Seconds(0.25));

    let snap = pat.snapshot();
    for _ in 0..20 {
        pat.step(Seconds(0.05));
    }
    let after_first_u = pat.u_field().to_vec();
    let after_first_v = pat.v_field().to_vec();
    let scale_after = pat.scale();
    assert!(scale_after > 1.0);

    pat.restore(&snap);
    for _ in 0..20 {
        pat.step(Seconds(0.05));
    }
    assert_eq!(pat.u_field(), after_first_u.as_slice());
    assert_eq!(pat.v_field(), after_first_v.as_slice());
    assert_eq!(pat.scale(), scale_after);

    // Lockstep runs Pattern cleanly at fixed dt.
    let mut lockstep = Lockstep::new(FixedClock::new(Seconds(0.05)));
    let stepped = lockstep.advance(Seconds(0.15), &mut [&mut pat]);
    assert_eq!(stepped.steps, 3);
}

/// Verifies all named coat presets, bilinear point queries, reset_uniform,
/// and every MorphogenesisError variant and Display message.
#[test]
fn point_queries_set_fields_errors_and_presets_work() {
    let all_presets = [
        Preset::Leopard,
        Preset::Zebra,
        Preset::Cheetah,
        Preset::Giraffe,
        Preset::Pufferfish,
        Preset::Mitosis,
        Preset::GiererMeinhardtSpots,
    ];
    for p in all_presets {
        assert!(!p.name().is_empty());
        let mut pat = presets::from_preset(p, 16, 16, 42).expect("preset pattern");
        let dt = match p.model() {
            Model::GrayScott(_) => 1.0,
            _ => 0.05,
        };
        pat.step_dt(dt).expect("preset step");
        let (u, v) = pat.concentration_at(0.25, 0.75);
        assert!(u.is_finite() && v.is_finite());
        let act = pat.activator_at(0.25, 0.75);
        assert!(act.is_finite());
    }

    // Error paths: invalid dt, dimension mismatch, non-power-of-two FFT, and Display formatting.
    let domain = Domain::plane(12, 12, 1.0).expect("non-pow2 plane");
    let mut pat = Pattern::new(presets::leopard_model(), domain, 1).expect("pattern");
    let err_dt = pat.step_dt(-0.1).unwrap_err();
    assert!(format!("{err_dt}").contains("time step"));
    let err_fft = pat.dominant_wavelength().unwrap_err();
    assert!(format!("{err_fft}").contains("power-of-two"));
    let err_dim = pat.set_fields(&[1.0; 10], &[1.0; 144]).unwrap_err();
    assert!(format!("{err_dim}").contains("length mismatch"));

    // Reset uniform clears elapsed time, scale, and contrast.
    pat.seed_noise(0.05);
    pat.step_dt(0.05).expect("step");
    pat.reset_uniform();
    assert_eq!(pat.state().contrast, 0.0);
    assert_eq!(pat.state().elapsed, 0.0);
    assert_eq!(pat.scale(), 1.0);
}

/// Directly exercises every remaining public helper and preset constructor by
/// name: domain extents/spacing, model accessors, live set_model, seeding
/// routines, and every named coat preset function.
#[test]
fn all_public_helpers_and_presets_directly_exercised() {
    let tail = Domain::tapered_cylinder(16, 8, 32.0, 24.0, 8.0).expect("tapered tail");
    assert!((tail.length_x(1.5) - 48.0).abs() < 1e-12);
    assert!((tail.dy_at_col(0, 1.0) - 3.0).abs() < 1e-12);
    assert!((tail.dy_at_col(15, 1.0) - 1.0).abs() < 1e-12);

    let gs = GrayScott::new(0.028, 0.062, 0.16, 0.08).expect("valid gs");
    assert_eq!(gs.trivial_steady_state(), (1.0, 0.0));
    let j_triv = gs.jacobian_at(1.0, 0.0);
    assert!((j_triv.f_u + 0.028).abs() < 1e-12);

    let m_gs = Model::GrayScott(gs);
    assert_eq!(m_gs.diffusions(), (0.16, 0.08));
    assert_eq!(m_gs.activator_index(), 1);
    let m_sc = presets::leopard_model();
    assert_eq!(m_sc.activator_index(), 0);

    let plane = Domain::plane(16, 16, 1.0).expect("plane");
    let mut pat = Pattern::new(m_gs, plane, 11).expect("pattern");
    pat.seed_gray_scott_scattered(4, 1);
    assert!(pat.activator_field().iter().any(|&v| v > 0.1));
    pat.reset_uniform();
    pat.seed_gray_scott_stripes();
    assert!(pat.activator_field().iter().any(|&v| v > 0.1));
    pat.set_model(m_sc);
    assert_eq!(pat.model(), m_sc);

    assert_eq!(presets::zebra_model(), Preset::Zebra.model());
    assert_eq!(presets::cheetah_model(), Preset::Cheetah.model());
    assert_eq!(presets::giraffe_model(), Preset::Giraffe.model());
    assert_eq!(presets::pufferfish_model(), Preset::Pufferfish.model());

    assert_eq!(presets::cheetah(16, 16, 1).expect("cheetah").width(), 16);
    assert_eq!(presets::giraffe(16, 16, 2).expect("giraffe").width(), 16);
    assert_eq!(
        presets::pufferfish(16, 16, 3).expect("pufferfish").width(),
        16
    );
    assert_eq!(presets::mitosis(16, 16, 4).expect("mitosis").width(), 16);
}
