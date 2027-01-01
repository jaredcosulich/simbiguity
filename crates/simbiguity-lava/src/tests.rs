//! Unit tests for `simbiguity-lava` covering every public function, type, and invariant.

use alloc::format;
use alloc::vec;

use simbiguity_core::{FixedClock, Lockstep, Seconds, Simulation, Snapshot};

use crate::{
    bingham_flux, bingham_velocity, conductive_heat_flux, convective_heat_flux,
    cool_and_grow_crust, crust_conductive_heat_flux, crust_surface_temp, crystal_fraction,
    crystal_fraction_slope, effective_viscosity, jeffreys_velocity, open_crust_fraction,
    radiative_heat_flux, sin_slope, total_heat_flux, vft_melt_viscosity, yield_stress,
    yield_thickness, Boundary, LavaError, LavaFlow, LavaInput, LavaKind, LavaParams, Vent,
    DEFAULT_SEED, GRAVITY, H_DRY, MAX_VISCOSITY_PA_S, MAX_YIELD_STRESS_PA, STEFAN_BOLTZMANN,
};

/// Verifies Bingham/Jeffreys velocity, flux, slope sine, and critical yield
/// thickness across zero, negative, sub-yield, and positive inputs.
#[test]
fn bingham_helpers_handle_zero_negative_yield_and_positive_cases() {
    assert_eq!(GRAVITY, 9.81);
    const { assert!(H_DRY > 0.0) };

    // sin_slope edge cases and exact 45-degree check
    assert_eq!(sin_slope(0.0), 0.0);
    assert_eq!(sin_slope(-1.0), 0.0);
    assert_eq!(sin_slope(f64::NAN), 0.0);
    assert!((sin_slope(1.0) - core::f64::consts::FRAC_1_SQRT_2).abs() < 1.0e-12);

    // jeffreys_velocity edge cases and formula
    assert_eq!(jeffreys_velocity(0.0, 2.0, 1000.0, 0.1), 0.0);
    assert_eq!(jeffreys_velocity(2600.0, 0.0, 1000.0, 0.1), 0.0);
    assert_eq!(jeffreys_velocity(2600.0, 2.0, 0.0, 0.1), 0.0);
    assert_eq!(jeffreys_velocity(2600.0, 2.0, 1000.0, 0.0), 0.0);
    let uj = jeffreys_velocity(2600.0, 2.0, 1000.0, 5.0_f64.to_radians().sin());
    assert!((uj - 2.964).abs() < 0.005);

    // yield_thickness edge cases
    assert_eq!(yield_thickness(0.0, 2600.0, 0.1), 0.0);
    assert_eq!(yield_thickness(-5.0, 2600.0, 0.1), 0.0);
    assert!(yield_thickness(1000.0, 2600.0, 0.0).is_infinite());
    let hc = yield_thickness(1000.0, 2600.0, 5.0_f64.to_radians().sin());
    assert!((hc - 0.450).abs() < 0.01);

    // bingham_velocity and bingham_flux match Newtonian at tau_y = 0 and vanish below h_c
    let sin5 = 5.0_f64.to_radians().sin();
    assert!((bingham_velocity(2600.0, 2.0, 1000.0, 0.0, sin5) - uj).abs() < 1.0e-12);
    assert_eq!(bingham_velocity(2600.0, 0.40, 1000.0, 1000.0, sin5), 0.0);
    assert_eq!(bingham_velocity(2600.0, hc, 1000.0, 1000.0, sin5), 0.0);
    assert_eq!(bingham_velocity(2600.0, 0.0, 1000.0, 0.0, sin5), 0.0);
    let ub = bingham_velocity(2600.0, 2.0, 1000.0, 1000.0, sin5);
    assert!(ub > 0.0 && ub < uj);
    assert!((bingham_flux(2600.0, 2.0, 1000.0, 1000.0, sin5) - 2.0 * ub).abs() < 1.0e-12);
    assert_eq!(bingham_flux(2600.0, 0.3, 1000.0, 1000.0, sin5), 0.0);
}

/// Verifies basalt/andesite/isothermal presets, crystallinity curves, VFT melt
/// viscosity, Einstein-Roscoe stiffening, yield stress, and parameter validation.
#[test]
fn rheology_curves_presets_and_validation() {
    let basalt = LavaKind::Basalt.params();
    let andesite = LavaKind::Andesite.params();
    let iso = LavaParams::isothermal(2600.0, 500.0, 250.0);
    assert_eq!(LavaKind::Custom(iso).params(), iso);
    assert!(basalt.validate().is_ok());
    assert!(andesite.validate().is_ok());
    assert!(iso.validate().is_ok());

    // Crystal fraction & slope endpoints and monotonicity
    assert_eq!(crystal_fraction(basalt.liquidus_temp + 10.0, &basalt), 0.0);
    assert_eq!(crystal_fraction(f64::NAN, &basalt), 0.0);
    assert_eq!(
        crystal_fraction(basalt.solidus_temp - 10.0, &basalt),
        basalt.max_crystal_fraction
    );
    let mid_t = 0.5 * (basalt.liquidus_temp + basalt.solidus_temp);
    assert!((crystal_fraction(mid_t, &basalt) - 0.5 * basalt.max_crystal_fraction).abs() < 1.0e-12);
    assert_eq!(crystal_fraction_slope(basalt.liquidus_temp, &basalt), 0.0);
    assert_eq!(crystal_fraction_slope(basalt.solidus_temp, &basalt), 0.0);
    assert!(crystal_fraction_slope(mid_t, &basalt) > 0.0);

    // VFT viscosity rises steeply on cooling; andesite >> basalt at eruption temps
    let mu_b_hot = vft_melt_viscosity(1440.0, &basalt);
    let mu_b_cool = vft_melt_viscosity(1220.0, &basalt);
    let mu_a_hot = vft_melt_viscosity(1273.0, &andesite);
    assert!(mu_b_hot > 50.0 && mu_b_hot < 500.0);
    assert!(mu_b_cool > mu_b_hot * 10.0);
    assert!(mu_a_hot > mu_b_hot * 50.0);
    assert_eq!(
        vft_melt_viscosity(basalt.vft_c, &basalt),
        MAX_VISCOSITY_PA_S
    );
    assert_eq!(vft_melt_viscosity(f64::NAN, &basalt), MAX_VISCOSITY_PA_S);

    // Effective viscosity & yield stress respect fixed overrides and solidify at solidus
    assert_eq!(effective_viscosity(1200.0, &iso), 500.0);
    assert_eq!(yield_stress(1200.0, &iso), 250.0);
    assert_eq!(
        effective_viscosity(basalt.solidus_temp, &basalt),
        MAX_VISCOSITY_PA_S
    );
    assert!(effective_viscosity(1250.0, &basalt) > effective_viscosity(1440.0, &basalt));
    assert!(yield_stress(1200.0, &basalt) > yield_stress(1440.0, &basalt));
    assert!(yield_stress(1000.0, &basalt) <= MAX_YIELD_STRESS_PA);

    // Parameter validation rejects bad invariants
    let mut bad = basalt;
    bad.emissivity = 1.5;
    assert!(matches!(
        bad.validate(),
        Err(LavaError::InvalidParameter {
            name: "emissivity",
            ..
        })
    ));

    let mut bad_sol = basalt;
    bad_sol.solidus_temp = bad_sol.liquidus_temp;
    assert!(matches!(
        bad_sol.validate(),
        Err(LavaError::InvalidParameter {
            name: "solidus_temp",
            ..
        })
    ));

    let mut bad_vft = basalt;
    bad_vft.vft_a = f64::NAN;
    assert!(bad_vft.validate().is_err());

    let mut bad_phi = basalt;
    bad_phi.max_crystal_fraction = 1.0;
    assert!(bad_phi.validate().is_err());

    let mut bad_fixed = iso;
    bad_fixed.fixed_viscosity = Some(-1.0);
    assert!(bad_fixed.validate().is_err());

    let mut bad_ty = iso;
    bad_ty.fixed_yield_stress = Some(-1.0);
    assert!(bad_ty.validate().is_err());
}

/// Verifies radiative, conductive, and convective heat fluxes plus shear-moderated
/// crust growth and cooling-disabled edge cases.
#[test]
fn cooling_fluxes_and_crust_growth_behave_physically() {
    let p = LavaParams::basalt();
    assert!((STEFAN_BOLTZMANN - 5.670_374_419e-8).abs() < 1.0e-18);

    // Open crust fraction decays monotonically with crust thickness
    assert_eq!(open_crust_fraction(0.0), 1.0);
    assert_eq!(open_crust_fraction(-0.1), 1.0);
    let f1 = open_crust_fraction(0.1);
    let f2 = open_crust_fraction(0.5);
    assert!(f1 < 1.0 && f2 < f1 && f2 > 0.04);

    // Crust surface temperature drops with thicker crust and clamps at ambient
    assert_eq!(crust_surface_temp(250.0, 0.1, 295.0), 295.0);
    let ts0 = crust_surface_temp(1440.0, 0.0, 295.0);
    let ts1 = crust_surface_temp(1440.0, 0.2, 295.0);
    assert!((ts0 - 1440.0).abs() < 1.0e-9);
    assert!(ts1 > 295.0 && ts1 < 1440.0);

    // Individual & total heat fluxes
    let q_rad_bare = radiative_heat_flux(1440.0, 0.0, &p);
    let q_rad_crust = radiative_heat_flux(1440.0, 0.3, &p);
    assert!(q_rad_bare > q_rad_crust && q_rad_crust > 0.0);
    assert_eq!(radiative_heat_flux(p.ambient_temp, 0.0, &p), 0.0);

    let q_cond = conductive_heat_flux(1440.0, 1.0, &p);
    assert!(q_cond > 0.0);
    assert_eq!(conductive_heat_flux(p.ambient_temp, 1.0, &p), 0.0);

    let q_conv = convective_heat_flux(1440.0, 0.1, &p);
    assert!(q_conv > 0.0);
    assert_eq!(convective_heat_flux(p.ambient_temp, 0.1, &p), 0.0);

    let q_tot = total_heat_flux(1440.0, 1.0, 0.1, &p);
    assert!((q_tot - (radiative_heat_flux(1440.0, 0.1, &p) + q_cond + q_conv)).abs() < 1.0e-9);

    // Cooling drops temperature and grows crust; stagnant lava grows crust faster than fast channel
    let (t_stagnant, c_stagnant) = cool_and_grow_crust(1440.0, 1.0, 0.0, 0.0, 10.0, &p);
    let (t_fast, c_fast) = cool_and_grow_crust(1440.0, 1.0, 0.0, 2.0, 10.0, &p);
    assert!(t_stagnant < 1440.0 && t_fast < 1440.0);
    assert!(c_stagnant > c_fast && c_fast > 0.0);

    // Dry cell and disabled-cooling edge cases
    assert_eq!(
        cool_and_grow_crust(1440.0, 0.0, 0.0, 0.0, 1.0, &p),
        (p.ambient_temp, 0.0)
    );
    let mut no_cool = p;
    no_cool.cooling_enabled = false;
    assert_eq!(
        cool_and_grow_crust(1440.0, 1.0, 0.2, 0.0, 10.0, &no_cool),
        (1440.0, 0.2)
    );
}

/// Verifies `crust_conductive_heat_flux` handles zero/cold/non-conductive edge
/// cases, clamps bare surfaces at the minimum conduction depth, obeys `1 / δ`
/// Stefan scaling, and caps surface radiative extraction once a crust forms.
#[test]
fn crust_conductive_heat_flux_handles_edge_cases_and_stefan_scaling() {
    let p = LavaParams::basalt();

    // Cold or ambient core and zero conductivity yield zero flux.
    assert_eq!(crust_conductive_heat_flux(p.ambient_temp, 0.1, &p), 0.0);
    assert_eq!(
        crust_conductive_heat_flux(p.ambient_temp - 50.0, 0.1, &p),
        0.0
    );
    let mut no_k = p;
    no_k.thermal_conductivity = 0.0;
    assert_eq!(crust_conductive_heat_flux(1440.0, 0.1, &no_k), 0.0);

    // Bare and negative crust thicknesses clamp to the same finite minimum depth (0.01 m).
    let q_bare = crust_conductive_heat_flux(1440.0, 0.0, &p);
    let q_neg = crust_conductive_heat_flux(1440.0, -0.05, &p);
    let q_cm = crust_conductive_heat_flux(1440.0, 0.01, &p);
    assert!(q_bare.is_finite() && q_bare > 0.0);
    assert_eq!(q_bare, q_neg);
    assert_eq!(q_bare, q_cm);

    // Exact 1 / δ Stefan scaling in the conductive regime.
    let q_10cm = crust_conductive_heat_flux(1440.0, 0.10, &p);
    let q_20cm = crust_conductive_heat_flux(1440.0, 0.20, &p);
    assert!((q_10cm / q_20cm - 2.0).abs() < 1.0e-12);

    // Once an 8 cm basalt crust forms, conduction limits growth below surface radiation + convection.
    let q_surf = radiative_heat_flux(1440.0, 0.08, &p) + convective_heat_flux(1440.0, 0.08, &p);
    let q_cond = crust_conductive_heat_flux(1440.0, 0.08, &p);
    assert!(q_cond < q_surf);
}

/// A stalled basalt sheet should freeze from the top like a Stefan problem:
/// crust thickness grows as √t (16 h is 4× the 1 h crust) and matches Hon
/// et al. 1994's Hawaiian fit C = 0.0779 √t_hours m within 30% at 1 h.
#[test]
fn stalled_basalt_crust_grows_as_root_time() {
    let p = LavaParams::basalt();
    let dt = 10.0;
    // Use a 30 m ponded sheet so core cooling stays far above bulk solidification
    // over 16 hours and the measurement isolates top-down surface crust growth.
    let thickness = 30.0;
    let (mut t, mut c) = (p.eruption_temp, 0.0);
    let mut at_1h = 0.0;
    let mut at_4h = 0.0;
    for step in 1..=(16 * 360) {
        let next = cool_and_grow_crust(t, thickness, c, 0.0, dt, &p);
        t = next.0;
        c = next.1;
        if step == 360 {
            at_1h = c;
        }
        if step == 4 * 360 {
            at_4h = c;
        }
    }
    let rel_phi = crystal_fraction(t, &p) / p.max_crystal_fraction;
    let bulk_floor = thickness * rel_phi * rel_phi;
    assert!(
        bulk_floor < c,
        "bulk solidification floor ({bulk_floor:.3} m) overtook surface crust ({c:.3} m)"
    );
    let ratio = c / at_1h;
    assert!(
        (ratio - 4.0).abs() <= 1.0,
        "16 h / 1 h crust ratio {ratio:.2}, expected 4 ± 1"
    );
    let hon_1h = 0.0779;
    assert!(
        (at_1h - hon_1h).abs() / hon_1h <= 0.3,
        "1 h crust {at_1h:.3} m vs Hon 0.078 m"
    );
    let hon_4h = hon_1h * 2.0;
    assert!(
        (at_4h - hon_4h).abs() / hon_4h <= 0.3,
        "4 h crust {at_4h:.3} m vs Hon {hon_4h:.3} m"
    );
}

/// Verifies every `LavaError` Display format and `LavaFlow::new` input guards.
#[test]
fn error_display_and_constructor_validation() {
    let e1 = LavaError::InvalidDimensions {
        reason: "too small",
    };
    let e2 = LavaError::SliceLengthMismatch {
        expected: 16,
        actual: 4,
    };
    let e3 = LavaError::InvalidParameter {
        name: "cell_size",
        value: -1.0,
    };
    let e4 = LavaError::OutOfBounds {
        x: 9,
        z: 9,
        width: 4,
        height: 4,
    };
    let e5 = LavaError::InvalidCellValue {
        index: 2,
        value: f64::NAN,
    };
    assert!(format!("{e1}").contains("too small"));
    assert!(format!("{e2}").contains("expected 16"));
    assert!(format!("{e3}").contains("cell_size"));
    assert!(format!("{e4}").contains("(9, 9)"));
    assert!(format!("{e5}").contains("index 2"));

    assert!(matches!(
        LavaFlow::new(1, 4, &[0.0; 4], 1.0, LavaKind::Basalt),
        Err(LavaError::InvalidDimensions { .. })
    ));
    assert!(matches!(
        LavaFlow::new(4, 4, &[0.0; 4], 1.0, LavaKind::Basalt),
        Err(LavaError::SliceLengthMismatch { .. })
    ));
    assert!(matches!(
        LavaFlow::new(4, 4, &[0.0; 16], 0.0, LavaKind::Basalt),
        Err(LavaError::InvalidParameter {
            name: "cell_size",
            ..
        })
    ));
    let mut nan_bed = vec![0.0; 16];
    nan_bed[5] = f64::INFINITY;
    assert!(matches!(
        LavaFlow::new(4, 4, &nan_bed, 1.0, LavaKind::Basalt),
        Err(LavaError::InvalidCellValue { index: 5, .. })
    ));
}

/// Verifies bilinear point queries, `LavaInput` variants, bit-exact `Snapshot`
/// save/restore, and deterministic `Lockstep` stepping.
#[test]
fn flow_queries_inputs_snapshot_restore_and_lockstep_determinism() {
    let w = 10;
    let h = 10;
    let dx = 4.0;
    let mut bed = vec![0.0; w * h];
    for iz in 0..h {
        for ix in 0..w {
            bed[iz * w + ix] = 10.0 - 0.5 * ix as f64;
        }
    }

    let mut flow = LavaFlow::new(w, h, &bed, dx, LavaKind::Basalt)
        .expect("flow constructs")
        .with_seed(DEFAULT_SEED)
        .with_boundary(Boundary::Closed)
        .with_cooling(true)
        .with_params(LavaParams::basalt())
        .expect("valid params");

    assert_eq!(flow.boundary(), Boundary::Closed);
    assert_eq!(flow.vents().len(), 0);
    assert_eq!(flow.state().width(), w);
    assert_eq!(flow.state().height(), h);
    assert_eq!(flow.state().cell_size(), dx);
    assert_eq!(flow.state().bed().len(), w * h);
    assert_eq!(flow.state().vx().len(), w * h);
    assert_eq!(flow.state().vz().len(), w * h);
    assert_eq!(flow.state().crust().len(), w * h);
    assert_eq!(flow.state().mean_crust_fraction(), 0.0);
    assert_eq!(flow.heat_flux_at(10.0, 10.0), 0.0);
    let _r = flow.rng().next_u64();

    // Vent validation errors
    assert!(matches!(
        flow.set_vent(w, 0, 10.0, 1440.0),
        Err(LavaError::OutOfBounds { .. })
    ));
    assert!(flow.set_vent(2, 5, -1.0, 1440.0).is_err());
    assert!(flow.set_vent(2, 5, 10.0, 0.0).is_err());
    assert!(flow.set_initial_sheet(&[0.0; 3], 1440.0).is_err());
    assert!(flow.set_initial_sheet(&vec![0.0; w * h], -10.0).is_err());
    assert!(flow.set_initial_sheet(&vec![-1.0; w * h], 1440.0).is_err());

    // Direct add_vent and set_lava_kind methods
    flow.set_lava_kind(LavaKind::Andesite)
        .expect("switch to andesite");
    assert_eq!(
        flow.params().eruption_temp,
        LavaParams::andesite().eruption_temp
    );
    flow.set_lava_kind(LavaKind::Basalt)
        .expect("switch back to basalt");
    flow.add_vent(3, 5, 6.0, 1440.0).expect("add direct vent");
    assert_eq!(flow.vents().len(), 1);

    // Apply all LavaInput variants
    flow.apply(LavaInput::SetVent {
        x: 2,
        z: 5,
        effusion_rate: 10.0,
        temperature: 1440.0,
    });
    flow.apply(LavaInput::AddVent(Vent {
        x: 2,
        z: 4,
        effusion_rate: 4.0,
        temperature: 1440.0,
    }));
    assert_eq!(flow.vents().len(), 2);
    flow.apply(LavaInput::SetCooling(true));
    flow.apply(LavaInput::SetBoundary(Boundary::Open));
    assert_eq!(flow.boundary(), Boundary::Open);
    flow.apply(LavaInput::SetLavaKind(LavaKind::Basalt));

    // Zero/negative dt is a clean no-op
    flow.step(Seconds(0.0));
    assert_eq!(flow.state().substeps_last_step(), 0);
    assert_eq!(flow.state().time(), 0.0);

    // Step and verify point queries
    flow.advance(5.0);
    assert!(flow.state().substeps_last_step() >= 1);
    assert!((flow.state().time() - 5.0).abs() < 1.0e-9);
    let wx = 2.5 * dx;
    let wz = 5.5 * dx;
    assert!(flow.thickness_at(wx, wz) > 0.0);
    assert!(flow.temperature_at(wx, wz) > 1000.0);
    assert!(flow.state().max_temperature() > 1000.0);
    assert!(flow.crust_at(wx, wz) >= 0.0);
    assert!(flow.surface_at(wx, wz) > flow.bed_at(wx, wz));
    assert!(flow.heat_flux_at(wx, wz) > 1000.0);
    assert!(flow.state().outflow_volume_m3() >= 0.0);

    // Snapshot & restore must be bit-exact
    let snap = flow.snapshot();
    flow.advance(10.0);
    let state_after_first_run = flow.state().clone();
    flow.restore(&snap);
    flow.advance(10.0);
    assert_eq!(flow.state(), &state_after_first_run);

    // ClearVents input works
    flow.apply(LavaInput::ClearVents);
    assert!(flow.vents().is_empty());

    // Lockstep stepping of two identical LavaFlow engines stays bit-identical
    let mut a = LavaFlow::new(w, h, &bed, dx, LavaKind::Basalt).expect("a");
    let mut b = LavaFlow::new(w, h, &bed, dx, LavaKind::Basalt).expect("b");
    a.set_vent(2, 5, 12.0, 1440.0).expect("va");
    b.set_vent(2, 5, 12.0, 1440.0).expect("vb");
    let mut lockstep = Lockstep::new(FixedClock::new(Seconds(0.5)));
    lockstep.advance(Seconds(5.0), &mut [&mut a, &mut b]);
    assert_eq!(a.state(), b.state());
}

fn build_test_flank_bed(n: usize, dx: f64, compare: bool) -> alloc::vec::Vec<f64> {
    let mut bed = vec![0.0; n * n];
    let domain = (n as f64) * dx;
    for iz in 0..n {
        let wz = (iz as f64 + 0.5) * dx;
        for ix in 0..n {
            let wx = (ix as f64 + 0.5) * dx;
            let u = wx / domain;
            let base_slope = 23.0 * (1.0 - u) + 5.0 * (1.0 - u) * (1.0 - u);
            let rough = 0.45 * simbiguity_math::float::sin(wx * 0.048 + wz * 0.036)
                + 0.30 * simbiguity_math::float::cos(wx * 0.082 - wz * 0.068);
            let elev = if compare {
                let dz_l = wz - 71.0;
                let dz_r = wz - 193.0;
                let dz_mid = wz - 132.0;
                let chute_l =
                    -2.2 * simbiguity_math::float::exp(-(dz_l * dz_l) / (2.0 * 22.0 * 22.0));
                let chute_r =
                    -2.2 * simbiguity_math::float::exp(-(dz_r * dz_r) / (2.0 * 22.0 * 22.0));
                let divider =
                    5.5 * simbiguity_math::float::exp(-(dz_mid * dz_mid) / (2.0 * 11.0 * 11.0));
                base_slope + chute_l + chute_r + divider + 0.35 * rough
            } else {
                let z_center = 0.5 * domain + 14.0 * simbiguity_math::float::sin((u - 0.12) * 3.8);
                let dz = wz - z_center;
                let gully = -2.4 * simbiguity_math::float::exp(-(dz * dz) / (2.0 * 24.0 * 24.0));
                let dx_c = wx - 16.0;
                let dz_c = wz - 0.5 * domain;
                let rim = 3.8
                    * simbiguity_math::float::exp(
                        -(dx_c * dx_c + dz_c * dz_c) / (2.0 * 22.0 * 22.0),
                    );
                base_slope + gully + rim + rough
            };
            bed[iz * n + ix] = elev;
        }
    }
    bed
}

fn count_differing_state_words(a: &LavaFlow, b: &LavaFlow) -> usize {
    let sa = a.state();
    let sb = b.state();
    let mut diffs = 0usize;
    let slices: [(&[f64], &[f64]); 5] = [
        (sa.thickness(), sb.thickness()),
        (sa.temperature(), sb.temperature()),
        (sa.crust(), sb.crust()),
        (sa.vx(), sb.vx()),
        (sa.vz(), sb.vz()),
    ];
    for (xs, ys) in slices {
        for (&x, &y) in xs.iter().zip(ys.iter()) {
            if x.to_bits() != y.to_bits() {
                diffs += 1;
            }
        }
    }
    for (x, y) in [
        (sa.time(), sb.time()),
        (sa.vent_input_volume_m3(), sb.vent_input_volume_m3()),
        (sa.outflow_volume_m3(), sb.outflow_volume_m3()),
    ] {
        if x.to_bits() != y.to_bits() {
            diffs += 1;
        }
    }
    if sa.substeps_last_step() != sb.substeps_last_step() {
        diffs += 1;
    }
    diffs
}

/// Target acceptance test `lava_active_region_substeps_match_full_grid`: proves
/// active-region substeps produce zero differing state words against the
/// full-grid reference across every preset's warm-up, 200 live seconds with a
/// mid-way vent shutoff, Open and Closed boundaries, ambient-temp changes, and
/// both SIMD and scalar paths.
#[test]
fn lava_active_region_substeps_match_full_grid() {
    let n = 48;
    let dx = 5.5;
    let channel_bed = build_test_flank_bed(n, dx, false);
    let compare_bed = build_test_flank_bed(n, dx, true);

    // 1. Channel warm-up (35 x 6 s) + 200 live s with vent shut mid-way (SIMD + scalar).
    let mut ch_act = LavaFlow::new(n, n, &channel_bed, dx, LavaKind::Basalt)
        .expect("channel active")
        .with_boundary(Boundary::Closed);
    ch_act.set_vent(7, 24, 12.0, 1440.0).expect("vent");
    let mut ch_ref = ch_act.clone();
    let mut ch_sca = ch_act.clone();
    for _ in 0..35 {
        ch_act.step(Seconds(6.0));
        ch_ref.step_full_grid_reference(Seconds(6.0));
        ch_sca.step_scalar(Seconds(6.0));
    }
    assert_eq!(count_differing_state_words(&ch_act, &ch_ref), 0);
    assert_eq!(count_differing_state_words(&ch_sca, &ch_ref), 0);
    for _ in 0..20 {
        ch_act.step(Seconds(5.0));
        ch_ref.step_full_grid_reference(Seconds(5.0));
    }
    ch_act.clear_vents();
    ch_ref.clear_vents();
    for _ in 0..20 {
        ch_act.step(Seconds(5.0));
        ch_ref.step_full_grid_reference(Seconds(5.0));
    }
    assert_eq!(count_differing_state_words(&ch_act, &ch_ref), 0);

    // 2. Stall warm-up (18 x 5 s + 36 x 10 s vent shut) + 200 live s.
    let mut st_act = LavaFlow::new(n, n, &channel_bed, dx, LavaKind::Basalt)
        .expect("stall active")
        .with_boundary(Boundary::Closed);
    st_act.set_vent(7, 24, 14.0, 1365.0).expect("vent");
    let mut st_ref = st_act.clone();
    for _ in 0..18 {
        st_act.step(Seconds(5.0));
        st_ref.step_full_grid_reference(Seconds(5.0));
    }
    st_act.clear_vents();
    st_ref.clear_vents();
    for _ in 0..36 {
        st_act.step(Seconds(10.0));
        st_ref.step_full_grid_reference(Seconds(10.0));
    }
    assert_eq!(count_differing_state_words(&st_act, &st_ref), 0);
    for _ in 0..20 {
        st_act.step(Seconds(10.0));
        st_ref.step_full_grid_reference(Seconds(10.0));
    }
    assert_eq!(count_differing_state_words(&st_act, &st_ref), 0);

    // 3. Compare warm-up (basalt + andesite, 36 x 5 s) + 200 live s with vent shut mid-way.
    for (kind, vz, temp) in [
        (LavaKind::Basalt, 13, 1440.0),
        (LavaKind::Andesite, 35, 1273.0),
    ] {
        let mut cmp_act = LavaFlow::new(n, n, &compare_bed, dx, kind)
            .expect("compare active")
            .with_boundary(Boundary::Closed);
        cmp_act.set_vent(7, vz, 14.0, temp).expect("vent");
        let mut cmp_ref = cmp_act.clone();
        for _ in 0..36 {
            cmp_act.step(Seconds(5.0));
            cmp_ref.step_full_grid_reference(Seconds(5.0));
        }
        assert_eq!(count_differing_state_words(&cmp_act, &cmp_ref), 0);
        for _ in 0..20 {
            cmp_act.step(Seconds(5.0));
            cmp_ref.step_full_grid_reference(Seconds(5.0));
        }
        cmp_act.clear_vents();
        cmp_ref.clear_vents();
        for _ in 0..20 {
            cmp_act.step(Seconds(5.0));
            cmp_ref.step_full_grid_reference(Seconds(5.0));
        }
        assert_eq!(count_differing_state_words(&cmp_act, &cmp_ref), 0);
    }

    // 4. Open boundary edge drainage + ambient temperature sync + initial sheet.
    let small_n = 12;
    let mut slope_bed = vec![0.0; small_n * small_n];
    for iz in 0..small_n {
        for ix in 0..small_n {
            slope_bed[iz * small_n + ix] = 12.0 - 0.8 * ix as f64 - 0.2 * iz as f64;
        }
    }
    let mut open_act = LavaFlow::new(small_n, small_n, &slope_bed, 4.0, LavaKind::Basalt)
        .expect("open active")
        .with_boundary(Boundary::Open);
    open_act.set_vent(2, 2, 35.0, 1440.0).expect("open vent");
    let mut open_ref = open_act.clone();
    for _ in 0..12 {
        open_act.step(Seconds(5.0));
        open_ref.step_full_grid_reference(Seconds(5.0));
    }
    let mut custom = LavaParams::basalt();
    custom.ambient_temp = 310.0;
    open_act = open_act.with_params(custom).expect("custom act");
    open_ref = open_ref.with_params(custom).expect("custom ref");
    open_act.clear_vents();
    open_ref.clear_vents();
    for _ in 0..6 {
        open_act.step(Seconds(5.0));
        open_ref.step_full_grid_reference(Seconds(5.0));
    }
    assert_eq!(count_differing_state_words(&open_act, &open_ref), 0);
    assert!(open_act.state().outflow_volume_m3() > 0.0);
}
