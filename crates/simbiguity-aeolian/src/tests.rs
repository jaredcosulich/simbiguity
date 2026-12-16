//! Unit tests for `simbiguity-aeolian` Bagnold transport laws, Werner slab
//! hopping, 15-degree lee shadow zones, angle-of-repose avalanching, point
//! queries, and `Simulation` / `Snapshot` / `Lockstep` integration.

use alloc::format;
use alloc::vec;

use simbiguity_core::{FixedClock, Lockstep, Seconds, Simulation, Snapshot};
use simbiguity_math::Vec2;

use crate::{
    bagnold_flux, compute_shadow_zone, max_slope_deg, relax_repose, saltation_hop_cells,
    snow_age_cohesion_pa, step_slab_transport, threshold_friction_velocity, volumetric_flux,
    AeolianError, AeolianInput, BoundaryMode, DuneField, GrainMaterial,
    BAGNOLD_REFERENCE_DIAMETER_M, DEFAULT_SEED, SHADOW_ANGLE_DEG, STANDARD_AIR_DENSITY,
    STANDARD_GRAVITY, TAN_SHADOW_ANGLE,
};

/// Verifies every built-in grain material preset validates cleanly and builder
/// helpers update their respective fields while preserving other properties.
#[test]
fn grain_material_presets_and_builders_validate() {
    let sand = GrainMaterial::sand();
    let fine = GrainMaterial::fine_sand();
    let fresh = GrainMaterial::fresh_snow();
    let old = GrainMaterial::old_snow();

    for mat in [sand, fine, fresh, old] {
        assert!(mat.validate().is_ok());
    }

    let custom = sand
        .with_age_hours(12.0)
        .with_cohesion_pa(0.05)
        .with_angle_of_repose_deg(31.5)
        .with_grain_diameter_m(0.000_30);
    assert_eq!(custom.age_hours, 12.0);
    assert_eq!(custom.cohesion_pa, 0.05);
    assert_eq!(custom.angle_of_repose_deg, 31.5);
    assert_eq!(custom.grain_diameter_m, 0.000_30);
    assert!(custom.validate().is_ok());
}

/// Verifies `GrainMaterial::validate` rejects non-positive, non-finite, and
/// out-of-range physical properties with typed `AeolianError::InvalidParameter`.
#[test]
fn grain_material_validate_rejects_invalid_parameters() {
    let base = GrainMaterial::sand();
    let bad_cases = [
        base.with_grain_diameter_m(0.0),
        base.with_grain_diameter_m(-0.001),
        base.with_grain_diameter_m(f64::NAN),
        GrainMaterial {
            grain_density_kg_m3: base.air_density_kg_m3,
            ..base
        },
        GrainMaterial {
            bulk_density_kg_m3: 0.0,
            ..base
        },
        GrainMaterial {
            air_density_kg_m3: -1.0,
            ..base
        },
        GrainMaterial {
            gravity_m_s2: 0.0,
            ..base
        },
        GrainMaterial {
            bagnold_a: 0.0,
            ..base
        },
        GrainMaterial {
            bagnold_c: -0.5,
            ..base
        },
        base.with_angle_of_repose_deg(2.0),
        base.with_angle_of_repose_deg(85.0),
        base.with_cohesion_pa(-0.01),
        base.with_age_hours(-1.0),
        GrainMaterial {
            p_deposit_bed: 0.01,
            ..base
        },
        GrainMaterial {
            p_deposit_bare: 1.5,
            ..base
        },
    ];
    for bad in bad_cases {
        let err = bad.validate().expect_err("invalid material must fail");
        assert!(matches!(err, AeolianError::InvalidParameter { .. }));
        assert!(!format!("{err}").is_empty());
    }
}

/// Verifies `AeolianError::Display` formats both dimension and parameter errors
/// clearly for callers and diagnostics.
#[test]
fn aeolian_error_display_formats_both_variants() {
    let dim_err = AeolianError::InvalidDimensions {
        reason: "nx and nz must both be >= 2",
    };
    let dim_text = format!("{dim_err}");
    assert!(dim_text.contains("dimensions"));
    assert!(dim_text.contains("nx and nz"));

    let param_err = AeolianError::InvalidParameter {
        name: "cell_size",
        value: -1.0,
        expected: "finite and > 0",
    };
    let param_text = format!("{param_err}");
    assert!(param_text.contains("cell_size"));
    assert!(param_text.contains("finite and > 0"));
}

/// Verifies `snow_age_cohesion_pa` returns zero for non-positive or NaN ages
/// and rises monotonically toward its 0.18 Pa sintering asymptote.
#[test]
fn snow_age_cohesion_pa_increases_with_age_and_saturates() {
    assert_eq!(snow_age_cohesion_pa(0.0), 0.0);
    assert_eq!(snow_age_cohesion_pa(-10.0), 0.0);
    assert_eq!(snow_age_cohesion_pa(f64::NAN), 0.0);

    let c6 = snow_age_cohesion_pa(6.0);
    let c24 = snow_age_cohesion_pa(24.0);
    let c72 = snow_age_cohesion_pa(72.0);
    let c1000 = snow_age_cohesion_pa(1000.0);
    assert!(c6 > 0.0);
    assert!(c6 < c24 && c24 < c72 && c72 < c1000);
    assert!((c1000 - 0.18).abs() < 1e-6);
}

/// Verifies `threshold_friction_velocity` orders fine sand, fresh snow, quartz
/// sand, and sintered old snow physically and returns 0 on invalid materials.
#[test]
fn threshold_friction_velocity_handles_presets_cohesion_and_invalid_inputs() {
    let ut_sand = threshold_friction_velocity(&GrainMaterial::sand());
    let ut_fine = threshold_friction_velocity(&GrainMaterial::fine_sand());
    let ut_fresh = threshold_friction_velocity(&GrainMaterial::fresh_snow());
    let ut_old = threshold_friction_velocity(&GrainMaterial::old_snow());

    assert!((ut_sand - 0.2303).abs() < 0.002);
    assert!(ut_fine < ut_sand);
    assert!(ut_fresh < ut_sand);
    assert!(ut_old > ut_fresh);
    assert!(ut_old > ut_sand);

    let aged = GrainMaterial::fresh_snow().with_age_hours(24.0);
    assert!(threshold_friction_velocity(&aged) > ut_fresh);

    let invalid = GrainMaterial {
        grain_diameter_m: -1.0,
        ..GrainMaterial::sand()
    };
    assert_eq!(threshold_friction_velocity(&invalid), 0.0);
}

/// Verifies `bagnold_flux`, `volumetric_flux`, and `saltation_hop_cells` obey
/// threshold cutoffs, cube-law scaling, grain-diameter scaling, and clamping.
#[test]
fn bagnold_flux_volumetric_flux_and_hop_cells_behaviour() {
    let sand = GrainMaterial::sand();
    let ut = threshold_friction_velocity(&sand);

    // Zero at or below threshold, negative, zero, and NaN.
    assert_eq!(bagnold_flux(&sand, 0.0), 0.0);
    assert_eq!(bagnold_flux(&sand, -0.5), 0.0);
    assert_eq!(bagnold_flux(&sand, f64::NAN), 0.0);
    assert_eq!(bagnold_flux(&sand, ut - 1e-4), 0.0);
    assert_eq!(volumetric_flux(&sand, ut - 1e-4), 0.0);
    assert_eq!(saltation_hop_cells(&sand, ut - 1e-4), 0);
    assert_eq!(saltation_hop_cells(&sand, f64::NAN), 0);

    // Cube-law scaling above threshold.
    let q1 = bagnold_flux(&sand, 0.30);
    let q2 = bagnold_flux(&sand, 0.60);
    assert!(q1 > 0.0);
    assert!(((q2 / q1) - 8.0).abs() < 1e-9);

    // Grain size scaling: sqrt(d / D).
    let coarse = sand.with_grain_diameter_m(4.0 * BAGNOLD_REFERENCE_DIAMETER_M);
    let q_coarse = bagnold_flux(&coarse, 0.60);
    assert!(((q_coarse / q2) - 2.0).abs() < 1e-9);

    // Volumetric flux divides mass flux by bulk density; zero on invalid bulk density.
    let qv = volumetric_flux(&sand, 0.40);
    assert!((qv - bagnold_flux(&sand, 0.40) / sand.bulk_density_kg_m3).abs() < 1e-12);
    let bad_bulk = GrainMaterial {
        bulk_density_kg_m3: 0.0,
        ..sand
    };
    assert_eq!(volumetric_flux(&bad_bulk, 0.40), 0.0);

    // Hop cells rise with wind and clamp to 1..=4.
    assert_eq!(saltation_hop_cells(&sand, ut), 1);
    assert!(saltation_hop_cells(&sand, 0.50) >= 2);
    assert_eq!(saltation_hop_cells(&sand, 5.0), 4);
}

/// Verifies `compute_shadow_zone` casts a 15-degree downwind shadow behind a
/// ridge or obstacle, returns 0 on flat ground or zero wind, and flips with wind.
#[test]
fn compute_shadow_zone_respects_15_deg_ray_and_wind_direction() {
    let nx = 24;
    let nz = 8;
    let n = nx * nz;
    let bedrock = vec![0.0; n];
    let sand = vec![0.0; n];
    let mut obstacles = vec![0.0; n];
    let mut shadow_buf = vec![0.0; n];
    let mut in_shadow = vec![0u8; n];

    // Flat bed casts no shadow.
    let flat_count = compute_shadow_zone(
        nx,
        nz,
        1.0,
        1.0,
        0.0,
        BoundaryMode::Closed,
        &bedrock,
        &sand,
        &obstacles,
        &mut shadow_buf,
        &mut in_shadow,
    );
    assert_eq!(flat_count, 0);

    // Place a 2.0 m fence at x = 8 across all z. Expected 15-deg shadow length ~ 2 / tan(15 deg) = 7.46 m -> 7 cells.
    for iz in 0..nz {
        obstacles[iz * nx + 8] = 2.0;
    }

    // Zero wind returns 0 shadowed cells.
    assert_eq!(
        compute_shadow_zone(
            nx,
            nz,
            1.0,
            0.0,
            0.0,
            BoundaryMode::Closed,
            &bedrock,
            &sand,
            &obstacles,
            &mut shadow_buf,
            &mut in_shadow,
        ),
        0
    );

    // +X wind casts shadow at x = 9..=15 (7 cells per row).
    let count_pos = compute_shadow_zone(
        nx,
        nz,
        1.0,
        1.0,
        0.0,
        BoundaryMode::Closed,
        &bedrock,
        &sand,
        &obstacles,
        &mut shadow_buf,
        &mut in_shadow,
    );
    assert_eq!(count_pos, 7 * nz);
    assert_eq!(in_shadow[4 * nx + 9], 1);
    assert_eq!(in_shadow[4 * nx + 15], 1);
    assert_eq!(in_shadow[4 * nx + 16], 0);
    assert_eq!(in_shadow[4 * nx + 7], 0);

    // -X wind flips the shadow to the opposite side (x = 1..=7).
    let count_neg = compute_shadow_zone(
        nx,
        nz,
        1.0,
        -1.0,
        0.0,
        BoundaryMode::Closed,
        &bedrock,
        &sand,
        &obstacles,
        &mut shadow_buf,
        &mut in_shadow,
    );
    assert_eq!(count_neg, 7 * nz);
    assert_eq!(in_shadow[4 * nx + 7], 1);
    assert_eq!(in_shadow[4 * nx + 9], 0);
    assert!((SHADOW_ANGLE_DEG - 15.0).abs() < 1e-12);
    assert!((TAN_SHADOW_ANGLE - 15.0_f64.to_radians().tan()).abs() < 1e-12);
}

/// Verifies `relax_repose` and `max_slope_deg` slump an over-steepened spire
/// below the angle of repose while strictly conserving loose sand and leaving
/// bedrock untouched.
#[test]
fn relax_repose_slumps_spire_conserves_volume_and_handles_tiny_grids() {
    assert_eq!(
        max_slope_deg(1, 4, 1.0, BoundaryMode::Closed, &[0.0; 4], &[1.0; 4]),
        0.0
    );

    let nx = 17;
    let nz = 17;
    let n = nx * nz;
    let bedrock = vec![0.0; n];
    let mut sand = vec![0.0; n];
    sand[8 * nx + 8] = 6.0;
    let vol_before: f64 = sand.iter().sum();

    let slope_before = max_slope_deg(nx, nz, 1.0, BoundaryMode::Closed, &bedrock, &sand);
    assert!(slope_before > 70.0);

    let mut active = vec![];
    let mut next_active = vec![];
    let mut in_active = vec![0u8; n];
    relax_repose(
        nx,
        nz,
        1.0,
        33.0,
        BoundaryMode::Closed,
        &bedrock,
        &mut sand,
        &mut active,
        &mut next_active,
        &mut in_active,
        true,
    );

    let slope_after = max_slope_deg(nx, nz, 1.0, BoundaryMode::Closed, &bedrock, &sand);
    let vol_after: f64 = sand.iter().sum();
    assert!(
        slope_after <= 33.05,
        "relaxed slope should be <= 33 deg, got {slope_after:.2}"
    );
    assert!(
        (vol_after - vol_before).abs() / vol_before <= 1e-12,
        "volume drift: before={vol_before}, after={vol_after}"
    );

    // Guard path: nx < 2 returns immediately without mutating sand.
    let mut tiny_sand = vec![2.0, 0.0];
    relax_repose(
        1,
        2,
        1.0,
        33.0,
        BoundaryMode::Closed,
        &[0.0; 2],
        &mut tiny_sand,
        &mut active,
        &mut next_active,
        &mut [0u8; 2],
        true,
    );
    assert_eq!(tiny_sand, vec![2.0, 0.0]);
}

/// Verifies `step_slab_transport` conserves volume, moves sand downwind when
/// above threshold, and does nothing when `dt <= 0` or `u* < u*t`.
#[test]
fn step_slab_transport_moves_sand_downwind_and_conserves_volume() {
    let nx = 20;
    let nz = 10;
    let n = nx * nz;
    let bedrock = vec![0.0; n];
    let obstacles = vec![0.0; n];
    let in_shadow = vec![0u8; n];
    let mut sand = vec![0.0; n];
    for iz in 3..7 {
        for ix in 4..8 {
            sand[iz * nx + ix] = 1.0;
        }
    }
    let vol_before: f64 = sand.iter().sum();
    let u_star = vec![0.45; n];
    let mut delta = vec![0.0; n];
    let mut active = vec![];
    let mut in_active = vec![0u8; n];
    let mut rng = simbiguity_core::Rng::new(DEFAULT_SEED);

    // Zero dt produces no movement.
    let (q0, moved0) = step_slab_transport(
        nx,
        nz,
        1.0,
        1.0,
        0.0,
        0.0,
        &GrainMaterial::sand(),
        BoundaryMode::Closed,
        &u_star,
        &bedrock,
        &obstacles,
        &in_shadow,
        &mut sand,
        &mut delta,
        &mut active,
        &mut in_active,
        &mut rng,
    );
    assert_eq!(q0, 0.0);
    assert!(!moved0);

    // Active wind moves sand downwind (+X) and preserves total volume.
    let (q, moved) = step_slab_transport(
        nx,
        nz,
        1.0,
        1.0,
        0.0,
        3600.0,
        &GrainMaterial::sand(),
        BoundaryMode::Closed,
        &u_star,
        &bedrock,
        &obstacles,
        &in_shadow,
        &mut sand,
        &mut delta,
        &mut active,
        &mut in_active,
        &mut rng,
    );
    assert!(moved);
    assert!(q > 0.0);
    assert!(!active.is_empty());
    let vol_after: f64 = sand.iter().sum();
    assert!((vol_after - vol_before).abs() / vol_before <= 1e-12);
    // Sand arrived downwind of x = 7.
    let downwind: f64 = (8..nx).map(|ix| sand[5 * nx + ix]).sum();
    assert!(downwind > 0.0);
}

/// Verifies `DuneField::new`, builder methods, mutators, validation error paths,
/// and all point queries / slice accessors.
#[test]
fn dune_field_construction_validation_mutators_and_queries() {
    let mat = GrainMaterial::sand();

    // Dimension and parameter validation errors.
    assert!(DuneField::new(1, 4, &[0.0; 4], 1.0, mat).is_err());
    assert!(DuneField::new(4, 1, &[0.0; 4], 1.0, mat).is_err());
    assert!(DuneField::new(4, 4, &[0.0; 15], 1.0, mat).is_err());
    assert!(DuneField::new(4, 4, &[0.0; 16], 0.0, mat).is_err());
    assert!(DuneField::new(4, 4, &[-0.1; 16], 1.0, mat).is_err());

    let mut heights = vec![1.0; 64];
    heights[3 * 8 + 3] = 5.0; // Steep spire to test relax_avalanches and shadow query.
    let bedrock = vec![0.5; 64];
    let mut obstacles = vec![0.0; 64];
    obstacles[4 * 8 + 2] = 2.0;

    let mut field = DuneField::new(8, 8, &heights, 2.0, mat)
        .expect("valid field")
        .with_seed(99)
        .with_boundary(BoundaryMode::Closed)
        .with_wind_direction(Vec2::new(3.0, 4.0))
        .expect("valid wind dir")
        .with_bedrock(&bedrock)
        .expect("valid bedrock")
        .with_obstacles(&obstacles)
        .expect("valid obstacles");

    assert_eq!(field.dimensions(), (8, 8));
    assert_eq!(field.cell_size(), 2.0);
    assert_eq!(field.material(), mat);
    assert_eq!(field.boundary(), BoundaryMode::Closed);
    assert!((field.wind_direction().x - 0.6).abs() < 1e-12);
    assert!((field.wind_direction().y - 0.8).abs() < 1e-12);
    assert_eq!(field.sand_depths().len(), 64);
    assert_eq!(field.bedrock().len(), 64);
    assert_eq!(field.obstacles().len(), 64);
    assert_eq!(field.friction_velocities().len(), 64);
    assert_eq!(field.shadow_mask().len(), 64);

    // Invalid mutator arguments.
    assert!(field.clone().with_bedrock(&[0.0; 3]).is_err());
    assert!(field.clone().with_bedrock(&[f64::NAN; 64]).is_err());
    assert!(field.set_obstacles(&[0.0; 3]).is_err());
    assert!(field.set_obstacles(&[-1.0; 64]).is_err());
    assert!(field.set_friction_velocity(&[0.3; 3]).is_err());
    assert!(field.set_friction_velocity(&[-0.1; 64]).is_err());
    assert!(field.set_uniform_friction_velocity(-0.1).is_err());
    assert!(field.set_wind_direction(Vec2::ZERO).is_err());
    assert!(field.set_wind_direction(Vec2::new(f64::NAN, 1.0)).is_err());
    assert!(field.set_material(mat.with_grain_diameter_m(-1.0)).is_err());

    // Valid mutators and point queries.
    let u_grid = vec![0.45; 64];
    field.set_friction_velocity(&u_grid).expect("set grid u*");
    field
        .set_wind_direction(Vec2::new(1.0, 0.0))
        .expect("set +X");
    assert!(field.height_at(7.0, 7.0) > 1.0);
    assert!(field.sand_depth_at(7.0, 7.0) > 0.5);
    assert!(field.in_shadow_at(7.0, 9.0)); // Downwind of obstacle at (2, 4) -> x=6..8, z=8..10
    assert_eq!(field.flux_at(7.0, 9.0), 0.0); // Zero inside shadow
    assert!(field.flux_at(1.0, 1.0) > 0.0); // Positive outside shadow
    assert_eq!(field.height_at(f64::NAN, 1.0), 0.0);
    assert!(!field.in_shadow_at(f64::NAN, 1.0));
    assert_eq!(field.flux_at(f64::NAN, 1.0), 0.0);

    // Total mass equals volume * bulk density.
    let expected_mass = field.total_volume_m3() * mat.bulk_density_kg_m3;
    assert!((field.total_mass_kg() - expected_mass).abs() < 1e-9);

    // Explicit avalanche relaxation reduces steep spire slope.
    assert!(field.max_slope_deg() > 35.0);
    field.relax_avalanches();
    assert!(field.max_slope_deg() <= 33.1);

    // Zero / negative / NaN dt advance is a no-op.
    let before = field.sand_depths().to_vec();
    field.advance(0.0);
    field.advance(-10.0);
    field.advance(f64::NAN);
    assert_eq!(field.sand_depths(), before.as_slice());

    // Constants sanity.
    assert_eq!(STANDARD_GRAVITY, 9.81);
    assert_eq!(STANDARD_AIR_DENSITY, 1.225);
}

/// Verifies `Simulation`, `Snapshot`, and `Lockstep` integration produce
/// bit-exact save/restore replay and apply every `AeolianInput` variant.
#[test]
fn simulation_snapshot_and_lockstep_are_bit_exact() {
    let nx = 16;
    let nz = 12;
    let mut heights = vec![0.6; nx * nz];
    heights[6 * nx + 6] = 2.0;
    let mut field = DuneField::new(nx, nz, &heights, 1.0, GrainMaterial::sand())
        .expect("construct field")
        .with_seed(12345);

    field.apply(AeolianInput::SetUniformWind {
        u_star: 0.45,
        wind_dir_xz: Vec2::new(1.0, 0.0),
    });
    field.step(Seconds(1800.0));
    let snap = field.snapshot();

    // Advance further via Lockstep, then restore and replay identically.
    let mut locked_field = field.clone();
    let mut locked = Lockstep::new(FixedClock::new(Seconds(600.0)));
    let count = locked.advance(Seconds(1800.0), &mut [&mut locked_field]);
    assert_eq!(count.steps, 3);
    let after_lockstep = locked_field.sand_depths().to_vec();

    field.apply(AeolianInput::SetWindField {
        u_star: vec![0.50; nx * nz],
        wind_dir_xz: Vec2::new(0.0, 1.0),
    });
    field.apply(AeolianInput::SetWindDirection(Vec2::new(-1.0, 0.0)));
    field.apply(AeolianInput::SetMaterial(GrainMaterial::fresh_snow()));
    field.step(Seconds(3600.0));
    assert_ne!(field.sand_depths(), after_lockstep.as_slice());

    field.restore(&snap);
    for _ in 0..3 {
        field.step(Seconds(600.0));
    }
    assert_eq!(field.sand_depths(), after_lockstep.as_slice());
    assert!(field.state().elapsed_s > 0.0);
}

/// Verifies DuneField::set_friction_velocity_from_field rasterizes any
/// ScalarField2 at cell centres to match set_friction_velocity bit-for-bit and
/// rejects negative friction velocities.
#[test]
fn set_friction_velocity_from_field_matches_slice_setter() {
    use simbiguity_core::field::{from_fn, ConstantField2};

    let nx = 8;
    let nz = 6;
    let dx = 4.0;
    let sand = vec![0.5; nx * nz];
    let mut via_field = DuneField::new(nx, nz, &sand, dx, GrainMaterial::sand()).expect("dune");
    let mut via_slice = DuneField::new(nx, nz, &sand, dx, GrainMaterial::sand()).expect("dune");

    let field_fn = from_fn(|x, z| 0.25 + 0.005 * x + 0.002 * z);
    via_field
        .set_friction_velocity_from_field(&field_fn)
        .expect("field setter should succeed");
    let mut expected = vec![0.0; nx * nz];
    for row in 0..nz {
        for col in 0..nx {
            let x = (col as f64 + 0.5) * dx;
            let z = (row as f64 + 0.5) * dx;
            expected[row * nx + col] = 0.25 + 0.005 * x + 0.002 * z;
        }
    }
    via_slice
        .set_friction_velocity(&expected)
        .expect("slice setter should succeed");

    assert_eq!(
        via_field.friction_velocities(),
        via_slice.friction_velocities()
    );
    assert!(via_field
        .set_friction_velocity_from_field(&ConstantField2(-0.1))
        .is_err());
}
