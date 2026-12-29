//! Physical acceptance tests for `simbiguity-aeolian`, matching the plan's
//! acceptance table: Bagnold threshold & cube-law flux, sub-threshold zero
//! transport, closed-domain mass conservation, angle-of-repose slumping,
//! inverse-height barchan migration speed, snow-fence lee drift, wind reversal,
//! and the 256x256 same-run ratio step regression guard.

use simbiguity_aeolian::{
    bagnold_flux, threshold_friction_velocity, AeolianInput, AeolianState, BoundaryMode, DuneField,
    GrainMaterial, DEFAULT_SEED,
};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::Vec2;

/// Bagnold's fluid threshold for 0.25 mm quartz sand (A = 0.1, rho_s = 2650,
/// rho = 1.225, g = 9.81) matches 0.230 m/s within +-0.002 m/s, and a
/// `DuneField` transitions from zero to positive flux across that threshold.
#[test]
fn sand_threshold_friction_velocity() {
    let sand = GrainMaterial::sand();
    let u_t = threshold_friction_velocity(&sand);
    assert!(
        (u_t - 0.230).abs() <= 0.002,
        "expected 0.230 +- 0.002 m/s, got {u_t:.6} m/s"
    );

    let flat = vec![0.5; 64];
    let mut field = DuneField::new(8, 8, &flat, 1.0, sand)
        .expect("construct field")
        .with_seed(DEFAULT_SEED);
    field.apply(AeolianInput::SetUniformWind {
        u_star: u_t - 0.005,
        wind_dir_xz: Vec2::new(1.0, 0.0),
    });
    field.step(Seconds(60.0));
    let below: &AeolianState = field.state();
    assert_eq!(below.mean_flux_kg_m_s, 0.0);

    field.apply(AeolianInput::SetUniformWind {
        u_star: u_t + 0.05,
        wind_dir_xz: Vec2::new(1.0, 0.0),
    });
    field.step(Seconds(60.0));
    let above: &AeolianState = field.state();
    assert!(
        above.mean_flux_kg_m_s > 0.0,
        "expected positive flux above u*t, got {}",
        above.mean_flux_kg_m_s
    );
}

/// Bagnold's equilibrium saltation mass flux for C = 1.8, d = D, u* = 0.4 m/s
/// matches 0.01439 kg/(m*s) within +-1e-4 and scales strictly as u*^3.
#[test]
fn bagnold_flux_cube_law() {
    let sand = GrainMaterial::sand();
    let q_04 = bagnold_flux(&sand, 0.4);
    assert!(
        (q_04 - 0.01439).abs() <= 1e-4,
        "expected 0.01439 +- 1e-4 kg/(m*s), got {q_04:.6}"
    );
    let q_08 = bagnold_flux(&sand, 0.8);
    let ratio = q_08 / q_04;
    assert!(
        (ratio - 8.0).abs() <= 1e-9,
        "doubling u* must multiply flux by 8 (cube law), got {ratio:.9}"
    );

    let flat = vec![0.5; 64];
    let mut field = DuneField::new(8, 8, &flat, 1.0, sand)
        .expect("construct field")
        .with_seed(DEFAULT_SEED);
    field.apply(AeolianInput::SetUniformWind {
        u_star: 0.4,
        wind_dir_xz: Vec2::new(1.0, 0.0),
    });
    field.step(Seconds(1.0));
    let s_04: &AeolianState = field.state();
    let flux_04 = s_04.mean_flux_kg_m_s;
    assert!(
        (flux_04 - q_04).abs() <= 1e-12,
        "field mean flux at u*=0.4 should equal Bagnold q_04"
    );

    field.apply(AeolianInput::SetUniformWind {
        u_star: 0.8,
        wind_dir_xz: Vec2::new(1.0, 0.0),
    });
    field.step(Seconds(1.0));
    let s_08: &AeolianState = field.state();
    let field_ratio = s_08.mean_flux_kg_m_s / flux_04;
    assert!(
        (field_ratio - 8.0).abs() <= 1e-9,
        "field mean flux must also obey cube law, got {field_ratio:.9}"
    );
}

/// Wind held below Bagnold's threshold friction velocity (u* < u*t) moves
/// strictly zero sand across the entire field.
#[test]
fn no_transport_below_threshold() {
    let nx = 32;
    let nz = 16;
    let mut heights = vec![0.4; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            let dx = ix as f64 - 14.0;
            let dz = iz as f64 - 8.0;
            heights[iz * nx + ix] += 1.6 * (-((dx * dx + dz * dz) / 36.0)).exp();
        }
    }
    let sand = GrainMaterial::sand();
    let u_t = threshold_friction_velocity(&sand);
    let mut field = DuneField::new(nx, nz, &heights, 1.0, sand).expect("construct dune field");
    field
        .set_uniform_friction_velocity(u_t * 0.92)
        .expect("set sub-threshold wind");
    let before = field.sand_depths().to_vec();

    for _ in 0..20 {
        field.advance(3600.0);
    }

    assert_eq!(field.sand_depths(), before.as_slice());
}

/// Closed-domain sand transport and avalanching conserve total sand mass to
/// within 1e-9 relative error across extended dune evolution.
#[test]
fn sand_mass_conserved() {
    let nx = 40;
    let nz = 24;
    let mut heights = vec![0.5; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            let dx = ix as f64 - 16.0;
            let dz = iz as f64 - 12.0;
            heights[iz * nx + ix] += 2.2 * (-((dx * dx + dz * dz) / 40.0)).exp();
        }
    }
    let mut field = DuneField::new(nx, nz, &heights, 1.0, GrainMaterial::sand())
        .expect("construct field")
        .with_boundary(BoundaryMode::Closed);
    field.set_uniform_friction_velocity(0.48).expect("set wind");
    let mass_initial = field.total_mass_kg();

    for _ in 0..40 {
        field.advance(7200.0);
    }

    let mass_final = field.total_mass_kg();
    let rel_err = (mass_final - mass_initial).abs() / mass_initial;
    assert!(
        rel_err <= 1e-9,
        "closed-domain relative mass drift {rel_err:.3e} exceeded 1e-9"
    );
}

/// Slopes across the entire dune field never exceed the 34-degree angle of
/// repose after avalanching, both from a steep initial spike and after wind transport.
#[test]
fn slopes_never_exceed_repose() {
    let nx = 32;
    let nz = 32;
    let mut heights = vec![0.5; nx * nz];
    heights[16 * nx + 16] = 8.0;

    let mut field = DuneField::new(nx, nz, &heights, 1.0, GrainMaterial::sand())
        .expect("construct field")
        .with_boundary(BoundaryMode::Closed);
    field.relax_avalanches();
    assert!(
        field.max_slope_deg() <= 34.0,
        "initial relaxed slope {:.2} deg exceeded 34 deg",
        field.max_slope_deg()
    );

    field.set_uniform_friction_velocity(0.50).expect("set wind");
    for _ in 0..30 {
        field.advance(7200.0);
        assert!(
            field.max_slope_deg() <= 34.0,
            "post-step slope {:.2} deg exceeded 34 deg",
            field.max_slope_deg()
        );
    }
}

/// Computes the circular-mean X centre of mass of loose sand on a periodic strip.
fn center_of_mass_x(field: &DuneField) -> f64 {
    let (nx, nz) = field.dimensions();
    let sand = field.sand_depths();
    let mut sum_wx = 0.0;
    let mut sum_w = 0.0;
    for iz in 0..nz {
        for ix in 0..nx {
            let h = sand[iz * nx + ix];
            sum_wx += (ix as f64 + 0.5) * h;
            sum_w += h;
        }
    }
    sum_wx / sum_w
}

/// Doubling a dune's height halves its downwind migration speed (`c ~ q / H`)
/// within the +-15% target tolerance.
#[test]
fn barchan_speed_inverse_to_height() {
    let run_migration = |peak_h: f64| -> f64 {
        let nx = 80;
        let nz = 12;
        let mut heights = vec![0.0; nx * nz];
        for iz in 0..nz {
            for ix in 0..nx {
                let dx = (ix as f64 - 22.0) / 8.0;
                let h = peak_h * (-(dx * dx)).exp();
                if h > 0.02 {
                    heights[iz * nx + ix] = h;
                }
            }
        }
        let mut field = DuneField::new(nx, nz, &heights, 1.0, GrainMaterial::sand())
            .expect("construct dune")
            .with_seed(4242)
            .with_boundary(BoundaryMode::Closed);
        field.set_uniform_friction_velocity(0.42).expect("set wind");
        let x0 = center_of_mass_x(&field);
        for _ in 0..24 {
            field.advance(1800.0);
        }
        let x1 = center_of_mass_x(&field);
        x1 - x0
    };

    let dx_short = run_migration(1.2);
    let dx_tall = run_migration(2.4);
    assert!(
        dx_short > 0.2,
        "short dune should migrate downwind, got {dx_short:.3} m"
    );
    assert!(
        dx_tall > 0.1,
        "tall dune should migrate downwind, got {dx_tall:.3} m"
    );

    let ratio = dx_tall / dx_short;
    assert!(
        (ratio - 0.5).abs() <= 0.15 * 0.5,
        "expected tall/short migration ratio 0.5 +- 15% (0.425..0.575), got {ratio:.4} (dx_tall={dx_tall:.3}, dx_short={dx_short:.3})"
    );
}

/// A snow fence collects a deeper alpine snow drift in its 15-degree lee shadow
/// than upwind, while preserving total snow mass.
#[test]
fn snow_fence_builds_lee_drift_and_conserves_snow() {
    let nx = 48;
    let nz = 24;
    let heights = vec![0.8; nx * nz];
    let mut obstacles = vec![0.0; nx * nz];
    for iz in 4..20 {
        obstacles[iz * nx + 16] = 2.5;
    }

    let mut field = DuneField::new(nx, nz, &heights, 1.0, GrainMaterial::fresh_snow())
        .expect("construct snow field")
        .with_obstacles(&obstacles)
        .expect("set snow fence");
    field
        .set_uniform_friction_velocity(0.32)
        .expect("set snow wind");
    let vol0 = field.total_volume_m3();

    for _ in 0..16 {
        field.advance(3600.0);
    }

    let rel_err = (field.total_volume_m3() - vol0).abs() / vol0;
    assert!(rel_err <= 1e-9, "snow volume drift {rel_err:.3e}");

    let depths = field.sand_depths();
    let lee_slice = &depths[(12 * nx + 17)..(12 * nx + 26)];
    let upwind_slice = &depths[(12 * nx + 4)..(12 * nx + 12)];
    let lee_peak = lee_slice.iter().copied().fold(0.0_f64, f64::max);
    let upwind_mean = upwind_slice.iter().copied().sum::<f64>() / upwind_slice.len() as f64;
    assert!(
        lee_peak > upwind_mean + 0.25,
        "lee snow drift peak ({lee_peak:.2} m) should clearly exceed upwind sheet ({upwind_mean:.2} m)"
    );
}

/// Reversing wind 180 degrees flips the 15-degree lee shadow zone to the
/// opposite side of a dune crest and drives migration back toward -X.
#[test]
fn wind_reversal_flips_shadow_and_migration_direction() {
    let nx = 48;
    let nz = 12;
    let mut heights = vec![0.1; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            let dx = (ix as f64 - 24.0) / 6.0;
            heights[iz * nx + ix] += 2.5 * (-(dx * dx)).exp();
        }
    }
    let mut field = DuneField::new(nx, nz, &heights, 1.0, GrainMaterial::sand())
        .expect("construct field")
        .with_boundary(BoundaryMode::Closed);
    field.set_uniform_friction_velocity(0.48).expect("set wind");

    for _ in 0..10 {
        field.advance(3600.0);
    }
    let x_after_east = center_of_mass_x(&field);
    assert!(x_after_east > 24.0);

    // Reverse wind 180 degrees to blow toward -X.
    field
        .set_wind_direction(Vec2::new(-1.0, 0.0))
        .expect("reverse wind");
    for _ in 0..15 {
        field.advance(3600.0);
    }
    let x_after_west = center_of_mass_x(&field);
    assert!(
        x_after_west < x_after_east - 0.1,
        "reversed wind should push dune center back toward -X ({x_after_east:.3} -> {x_after_west:.3})"
    );
}

/// Advisory performance regression guard: stepping a 256x256 dune field stays
/// within a machine-independent same-run ratio against
/// `throughput_reference_work_loop` across interleaved rounds.
///
/// Reference iterations (`800_000`) are sized to ~81% of 5 steps (~9.5 ms vs
/// ~11.8 ms on 2.20 GHz Broadwell x86_64) across 5 interleaved rounds so
/// parallel test contention lands evenly on both sides.
/// Measured x86_64 baseline: ~1.24× (`MAX_RATIO = 3.0`, ~2.4× headroom).
#[test]
#[ignore = "same_run_ratio"]
fn dune_field_256x256_step() {
    let nx = 256;
    let nz = 256;
    let mut heights = vec![0.4; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            let dx = (ix as f64 - 128.0) / 24.0;
            let dz = (iz as f64 - 128.0) / 24.0;
            heights[iz * nx + ix] += 2.0 * (-(dx * dx + dz * dz)).exp();
        }
    }
    let mut field = DuneField::new(nx, nz, &heights, 1.0, GrainMaterial::sand())
        .expect("256x256 field should construct");
    field
        .set_uniform_friction_velocity(0.45)
        .expect("set friction velocity");

    // Warm up caches before timing interleaved rounds.
    for _ in 0..5 {
        field.advance(1.0);
    }

    const ROUNDS: usize = 5;
    const STEPS_PER_ROUND: usize = 5;
    const REF_ITERS: u32 = 800_000;
    // Measured on Broadwell x86_64 (~1.24× median; ~11.8 ms vs ~9.5 ms ref);
    // 3.0× gives ~2.4× headroom across x86_64/ARM and parallel CI load.
    const MAX_RATIO: f64 = 3.0;

    let measurement = simbiguity_core::timing::measure_interleaved_ratio(
        ROUNDS,
        || {
            for _ in 0..STEPS_PER_ROUND {
                field.advance(1.0);
            }
        },
        || {
            let _ = simbiguity_core::timing::throughput_reference_work_loop(REF_ITERS);
        },
    );
    let com_x = center_of_mass_x(&field);
    assert!(com_x.is_finite() && com_x > 0.0);
    if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "dune_field_256x256_step",
    ) {
        panic!("{msg}");
    }
}
