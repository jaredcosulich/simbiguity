//! Acceptance tests for shared SIMD stencil kernels (`simbiguity_math::stencil`)
//! and the 10 converted grid simulation engines: bit-identical parity (`0` diff)
//! against scalar twins and release SIMD-vs-scalar speedup floors.

use simbiguity_aeolian::{DuneField, GrainMaterial};
use simbiguity_avalanche::{
    AvalancheField, AvalancheInput, Boundary as AvalancheBoundary, VoellmyParams,
};
use simbiguity_core::{Rng, Seconds, Simulation};
use simbiguity_glaciers::{
    Boundary as GlacierBoundary, Glacier, GlacierParams, SlidingParams, SECONDS_PER_YEAR,
};
use simbiguity_hurricanes::{Storm, StormConfig, StormEnvironment};
use simbiguity_ice::{IcePack, PackForcing, PackParams};
use simbiguity_lava::{LavaFlow, LavaKind};
use simbiguity_life::spatial::{
    HabitatCell, HabitatGrid, LocalDynamics, RosenzweigMacArthurParams, SpatialPopulations,
    SpeciesConfig,
};
use simbiguity_math::float::cos;
use simbiguity_math::stencil::{
    cos_x2, for_each_stencil5_rows, for_each_stencil5_rows_scalar, for_each_zip2_stencil5_rows,
    for_each_zip2_stencil5_rows_scalar, gradient_2d, gradient_2d_scalar, laplacian_5pt,
    laplacian_5pt_aniso, laplacian_5pt_aniso_scalar, laplacian_5pt_scalar, laplacian_9pt,
    laplacian_9pt_scalar, map_slice, map_slice_scalar, max_d8_row_pair, max_d8_row_pair_scalar,
    stencil_9pt, stencil_9pt_scalar, step_diffusion_5pt, step_diffusion_5pt_scalar,
    upwind_advect_2d, upwind_advect_2d_scalar, upwind_advect_diffuse_2d,
    upwind_advect_diffuse_2d_scalar, weighted_5pt, weighted_5pt_scalar, zip2_slice,
    zip2_slice_scalar, zip3_slice, zip3_slice_scalar, EdgeMode, Halo, HAS_HW_SIMD,
};
use simbiguity_math::F64x2;
use simbiguity_morphogenesis::{presets, Domain, Pattern};
use simbiguity_surf::{SurfParams, SurfZone};
use simbiguity_wildfire::{TerrainGrid, Wildfire};

fn count_bit_diffs(a: &[f64], b: &[f64]) -> usize {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b.iter())
        .filter(|(x, y)| x.to_bits() != y.to_bits())
        .count()
}

fn rand_grid(seed: u64, len: usize, scale: f64, bias: f64) -> Vec<f64> {
    let mut rng = Rng::new(seed);
    (0..len).map(|_| rng.next_f64() * scale + bias).collect()
}

fn verify_math_1d_and_ops() -> usize {
    let mut diffs = 0usize;

    for len in [1, 2, 3, 15, 32, 65] {
        let a = rand_grid(0x100 + len as u64, len, 4.0, -2.0);
        let b = rand_grid(0x200 + len as u64, len, 4.0, -2.0);
        let c = rand_grid(0x300 + len as u64, len, 4.0, -2.0);
        let mut s_out = vec![0.0; len];
        let mut r_out = vec![0.0; len];

        map_slice(
            &a,
            &mut s_out,
            |v| v * F64x2::splat(1.75) + F64x2::splat(0.25),
            |x| x * 1.75 + 0.25,
        );
        map_slice_scalar(&a, &mut r_out, |x| x * 1.75 + 0.25);
        diffs += count_bit_diffs(&s_out, &r_out);

        zip2_slice(&a, &b, &mut s_out, |x, y| x * y - y, |x, y| x * y - y);
        zip2_slice_scalar(&a, &b, &mut r_out, |x, y| x * y - y);
        diffs += count_bit_diffs(&s_out, &r_out);

        zip3_slice(
            &a,
            &b,
            &c,
            &mut s_out,
            |x, y, z| (x + y) * z,
            |x, y, z| (x + y) * z,
        );
        zip3_slice_scalar(&a, &b, &c, &mut r_out, |x, y, z| (x + y) * z);
        diffs += count_bit_diffs(&s_out, &r_out);
    }

    let angles = rand_grid(0x9999, 64, 40.0, -20.0);
    for pair in angles.chunks_exact(2) {
        let [c0, c1] = cos_x2(F64x2::new(pair[0], pair[1])).to_array();
        diffs += usize::from(c0.to_bits() != cos(pair[0]).to_bits());
        diffs += usize::from(c1.to_bits() != cos(pair[1]).to_bits());
    }
    diffs
}

fn verify_math_2d_stencils() -> usize {
    let mut diffs = 0usize;
    let halos = [
        Halo::CLAMP,
        Halo::PERIODIC,
        Halo::new(EdgeMode::Periodic, EdgeMode::Clamp),
        Halo::new(EdgeMode::Clamp, EdgeMode::Periodic),
    ];
    for &(w, h) in &[(1, 1), (3, 4), (17, 13), (32, 18)] {
        let n = w * h;
        let f = rand_grid(0x1000 + n as u64, n, 3.0, -1.5);
        let g = rand_grid(0x2000 + n as u64, n, 3.0, -1.5);
        let u = rand_grid(0x3000 + n as u64, n, 2.0, -1.0);
        let v = rand_grid(0x4000 + n as u64, n, 2.0, -1.0);
        let mut s1 = vec![0.0; n];
        let mut r1 = vec![0.0; n];
        let mut s2 = vec![0.0; n];
        let mut r2 = vec![0.0; n];

        for &halo in &halos {
            for_each_stencil5_rows(
                &f,
                &mut s1,
                w,
                h,
                halo,
                |c, l, r, up, dn| l + r + up + dn - F64x2::splat(4.0) * c,
                |c, l, r, up, dn| l + r + up + dn - 4.0 * c,
            );
            for_each_stencil5_rows_scalar(&f, &mut r1, w, h, halo, |c, l, r, up, dn| {
                l + r + up + dn - 4.0 * c
            });
            diffs += count_bit_diffs(&s1, &r1);

            for_each_zip2_stencil5_rows(
                &f,
                &g,
                &mut s1,
                &mut s2,
                w,
                h,
                halo,
                |a, b| {
                    let la = a[1] + a[2] + a[3] + a[4] - F64x2::splat(4.0) * a[0];
                    let lb = b[1] + b[2] + b[3] + b[4] - F64x2::splat(4.0) * b[0];
                    (
                        a[0] + F64x2::splat(0.1) * la,
                        b[0] + F64x2::splat(0.05) * lb,
                    )
                },
                |a, b| {
                    let la = a[1] + a[2] + a[3] + a[4] - 4.0 * a[0];
                    let lb = b[1] + b[2] + b[3] + b[4] - 4.0 * b[0];
                    (a[0] + 0.1 * la, b[0] + 0.05 * lb)
                },
            );
            for_each_zip2_stencil5_rows_scalar(&f, &g, &mut r1, &mut r2, w, h, halo, |a, b| {
                let la = a[1] + a[2] + a[3] + a[4] - 4.0 * a[0];
                let lb = b[1] + b[2] + b[3] + b[4] - 4.0 * b[0];
                (a[0] + 0.1 * la, b[0] + 0.05 * lb)
            });
            diffs += count_bit_diffs(&s1, &r1) + count_bit_diffs(&s2, &r2);

            laplacian_5pt(&f, &mut s1, w, h, 0.25, halo);
            laplacian_5pt_scalar(&f, &mut r1, w, h, 0.25, halo);
            diffs += count_bit_diffs(&s1, &r1);
            laplacian_5pt_aniso(&f, &mut s1, w, h, 0.3, 0.7, halo);
            laplacian_5pt_aniso_scalar(&f, &mut r1, w, h, 0.3, 0.7, halo);
            diffs += count_bit_diffs(&s1, &r1);
            step_diffusion_5pt(&f, &mut s1, w, h, 0.12, halo);
            step_diffusion_5pt_scalar(&f, &mut r1, w, h, 0.12, halo);
            diffs += count_bit_diffs(&s1, &r1);
            weighted_5pt(&f, &mut s1, w, h, 0.4, 0.15, halo);
            weighted_5pt_scalar(&f, &mut r1, w, h, 0.4, 0.15, halo);
            diffs += count_bit_diffs(&s1, &r1);
            stencil_9pt(&f, &mut s1, w, h, -1.0, 0.2, 0.05, halo);
            stencil_9pt_scalar(&f, &mut r1, w, h, -1.0, 0.2, 0.05, halo);
            diffs += count_bit_diffs(&s1, &r1);
            laplacian_9pt(&f, &mut s1, w, h, 0.5, halo);
            laplacian_9pt_scalar(&f, &mut r1, w, h, 0.5, halo);
            diffs += count_bit_diffs(&s1, &r1);
            gradient_2d(&f, &mut s1, &mut s2, w, h, 0.5, halo);
            gradient_2d_scalar(&f, &mut r1, &mut r2, w, h, 0.5, halo);
            diffs += count_bit_diffs(&s1, &r1) + count_bit_diffs(&s2, &r2);
            upwind_advect_2d(&f, &u, &v, &mut s1, w, h, 0.5, 0.05, halo);
            upwind_advect_2d_scalar(&f, &u, &v, &mut r1, w, h, 0.5, 0.05, halo);
            diffs += count_bit_diffs(&s1, &r1);
            upwind_advect_diffuse_2d(&f, &u, &v, &mut s1, w, h, 0.5, 0.04, 0.02, halo);
            upwind_advect_diffuse_2d_scalar(&f, &u, &v, &mut r1, w, h, 0.5, 0.04, 0.02, halo);
            diffs += count_bit_diffs(&s1, &r1);
        }

        if w >= 2 && h >= 2 {
            for mode in [EdgeMode::Clamp, EdgeMode::Periodic] {
                let (mc_s, md_s) = max_d8_row_pair(&f[0..w], &f[w..2 * w], mode);
                let (mc_r, md_r) = max_d8_row_pair_scalar(&f[0..w], &f[w..2 * w], mode);
                diffs += usize::from(mc_s.to_bits() != mc_r.to_bits());
                diffs += usize::from(md_s.to_bits() != md_r.to_bits());
            }
        }
    }
    diffs
}

fn verify_morphogenesis_and_wildfire() -> usize {
    let mut diffs = 0usize;

    // 1. Morphogenesis
    let domain = Domain::plane(33, 25, 1.0).expect("plane domain");
    let mut pat_s = Pattern::new(presets::mitosis_model(), domain, 42).expect("pattern");
    pat_s.seed_spot(0.5, 0.5, 0.12);
    let mut pat_r = pat_s.clone();
    for _ in 0..8 {
        pat_s.step_dt(1.0).expect("simd");
        pat_r.step_dt_scalar(1.0).expect("scalar");
    }
    diffs += count_bit_diffs(pat_s.u_field(), pat_r.u_field());
    diffs += count_bit_diffs(pat_s.v_field(), pat_r.v_field());

    // 2. Wildfire
    let (w, h) = (29, 25);
    let heights: Vec<f64> = (0..w * h)
        .map(|i| 0.5 * (i % w) as f64 + 0.2 * (i / w) as f64)
        .collect();
    let mut fire_s =
        Wildfire::uniform(TerrainGrid::new(w, h, 4.0, heights).expect("grid"), 1, 77).expect("wf");
    fire_s.set_dead_moisture(0.06).expect("moisture");
    fire_s.set_wind(3.0, 0.5).expect("wind");
    fire_s.ignite_cell(10, 12).expect("ignite");
    let mut fire_r = fire_s.clone();
    for _ in 0..20 {
        fire_s.step(Seconds(1.0));
        fire_r.step_scalar(Seconds(1.0));
    }
    assert_eq!(fire_s.burn_states(), fire_r.burn_states());
    diffs += count_bit_diffs(fire_s.arrival_times(), fire_r.arrival_times());
    diffs += count_bit_diffs(fire_s.intensity_map(), fire_r.intensity_map());
    diffs += count_bit_diffs(fire_s.flame_length_map(), fire_r.flame_length_map());
    diffs
}

fn verify_lava_glaciers_avalanche_surf() -> usize {
    let mut diffs = 0usize;

    // 3. Lava
    let (nx, nz) = (25, 19);
    let bed: Vec<f64> = (0..nx * nz)
        .map(|i| {
            let dz = ((i / nx) as f64 - 9.0) * 0.1;
            0.12 * (nx - (i % nx)) as f64 + 0.5 * dz * dz
        })
        .collect();
    let mut lava_s = LavaFlow::new(nx, nz, &bed, 5.0, LavaKind::Basalt).expect("lava");
    lava_s.set_vent(5, 9, 14.0, 1440.0).expect("vent");
    let mut lava_r = lava_s.clone();
    for _ in 0..8 {
        lava_s.step(Seconds(0.5));
        lava_r.step_scalar(Seconds(0.5));
    }
    diffs += count_bit_diffs(lava_s.state().thickness(), lava_r.state().thickness());
    diffs += count_bit_diffs(lava_s.state().temperature(), lava_r.state().temperature());

    // 4. Glaciers
    let gbed: Vec<f64> = (0..nx * nz)
        .map(|i| {
            let dz = ((i / nx) as f64 - 9.0) / 9.0;
            3100.0 - 900.0 * ((i % nx) as f64 / (nx - 1) as f64) + 220.0 * dz * dz
        })
        .collect();
    let gparams = GlacierParams {
        sliding: SlidingParams {
            sliding_coeff: 2.0e-17,
            weertman_m: 2.0,
            abrasion_coeff: 1.0e-4,
        },
        ..GlacierParams::default()
    };
    let mut gl_s = Glacier::with_params(nx, nz, &gbed, 400.0, gparams).expect("glacier");
    gl_s.set_boundary(GlacierBoundary::OpenEnds);
    let seed: Vec<f64> = gbed
        .iter()
        .map(|&b| ((b - 2650.0) * 0.14).clamp(0.0, 80.0))
        .collect();
    gl_s.set_thickness(&seed).expect("seed");
    let mut gl_r = gl_s.clone();
    for _ in 0..3 {
        gl_s.step(Seconds(SECONDS_PER_YEAR));
        gl_r.step_scalar(Seconds(SECONDS_PER_YEAR));
    }
    diffs += count_bit_diffs(gl_s.thickness(), gl_r.thickness());
    diffs += count_bit_diffs(gl_s.bed(), gl_r.bed());

    // 5. Avalanche
    let av_bed: Vec<f64> = (0..nx * nz)
        .map(|i| {
            let dz = ((i / nx) as f64 - 9.0) / 9.0;
            2500.0 + (nx - (i % nx)) as f64 * 2.5 + 15.0 * dz * dz
        })
        .collect();
    let mut av_s =
        AvalancheField::new(nx, nz, &av_bed, 4.0, VoellmyParams::dry_snow(), 0xA7A1).expect("av");
    av_s.set_boundary(AvalancheBoundary::Closed);
    av_s.set_snowpack(&vec![1.2; nx * nz]).expect("snowpack");
    av_s.apply(AvalancheInput::ReleaseSlab {
        center_x: 24.0,
        center_z: 38.0,
        radius_x: 12.0,
        radius_z: 14.0,
        depth_m: 2.2,
    });
    let mut av_r = av_s.clone();
    for _ in 0..8 {
        av_s.step(Seconds(1.0 / 60.0));
        av_r.step_scalar(Seconds(1.0 / 60.0));
    }
    let av_st_s = av_s.state();
    let av_st_r = av_r.state();
    diffs += count_bit_diffs(&av_st_s.depth, &av_st_r.depth);
    diffs += count_bit_diffs(&av_st_s.qx, &av_st_r.qx);
    diffs += count_bit_diffs(&av_st_s.qz, &av_st_r.qz);
    diffs += count_bit_diffs(&av_st_s.powder_density, &av_st_r.powder_density);

    // 6. Surf
    let sparams = SurfParams {
        width: 25,
        height: 17,
        cell_size: 1.0,
        offshore_height: 1.5,
        wave_period: 9.0,
        offshore_angle_rad: 0.15,
        beach_slope: 0.06,
        ..SurfParams::default()
    };
    let mut surf_s = SurfZone::with_sandbar_rip(sparams, 0.9, 6.0).expect("surf");
    surf_s.inject_dye(12.0, 8.0, 4.0, 1.0);
    let mut surf_r = surf_s.clone();
    for _ in 0..4 {
        surf_s.step(Seconds(1.0 / 30.0));
        surf_r.step_scalar(Seconds(1.0 / 30.0));
    }
    diffs += count_bit_diffs(surf_s.setup(), surf_r.setup());
    diffs += count_bit_diffs(surf_s.vel_x(), surf_r.vel_x());
    diffs += count_bit_diffs(surf_s.vel_z(), surf_r.vel_z());
    diffs += count_bit_diffs(surf_s.surface_elevation(), surf_r.surface_elevation());
    diffs += count_bit_diffs(surf_s.foam(), surf_r.foam());
    diffs += count_bit_diffs(surf_s.dye(), surf_r.dye());
    diffs += count_bit_diffs(surf_s.wetness(), surf_r.wetness());
    diffs
}

fn verify_ice_hurricanes_aeolian_life() -> usize {
    let mut diffs = 0usize;

    // 7. Ice
    let mut ice_s = IcePack::new(25, 19, 0.85, 1.1, PackParams::default()).expect("ice");
    let mut ice_r = ice_s.clone();
    let forcing = PackForcing {
        wind_u: 10.0,
        wind_v: 3.0,
        wind_divergence_x: 2.0,
        air_temp_c: -18.0,
        refreeze_leads: true,
    };
    for _ in 0..5 {
        ice_s.step_with_forcing(1_800.0, forcing);
        ice_r.step_with_forcing_scalar(1_800.0, forcing);
    }
    diffs += count_bit_diffs(&ice_s.state().concentration, &ice_r.state().concentration);
    diffs += count_bit_diffs(&ice_s.state().thickness, &ice_r.state().thickness);
    diffs += count_bit_diffs(&ice_s.state().volume, &ice_r.state().volume);

    // 8. Hurricanes
    let hcfg = StormConfig {
        grid_width: 27,
        grid_height: 21,
        ..StormConfig::default()
    };
    let mut storm_s = Storm::new(hcfg, StormEnvironment::default(), 42).expect("storm");
    let mut storm_r = storm_s.clone();
    for _ in 0..4 {
        storm_s.try_step(Seconds(600.0)).expect("simd");
        storm_r.try_step_scalar(Seconds(600.0)).expect("scalar");
    }
    diffs += count_bit_diffs(storm_s.wind_speed(), storm_r.wind_speed());
    diffs += count_bit_diffs(storm_s.rain_rate_mm_h(), storm_r.rain_rate_mm_h());
    diffs += count_bit_diffs(storm_s.pressure_hpa(), storm_r.pressure_hpa());
    diffs += count_bit_diffs(storm_s.cloud_coverage(), storm_r.cloud_coverage());

    // 9. Aeolian
    let (nx, nz) = (27, 19);
    let h_init: Vec<f64> = (0..nx * nz)
        .map(|i| {
            let dx = ((i % nx) as f64 - 13.0) / 5.0;
            let dz = ((i / nx) as f64 - 9.0) / 5.0;
            0.4 + 1.8 * (-(dx * dx + dz * dz)).exp()
        })
        .collect();
    let mut dune_s = DuneField::new(nx, nz, &h_init, 1.0, GrainMaterial::sand()).expect("dune");
    dune_s.set_uniform_friction_velocity(0.45).expect("u_star");
    let mut dune_r = dune_s.clone();
    for _ in 0..5 {
        dune_s.advance(1.0);
        dune_r.advance_scalar(1.0);
    }
    diffs += count_bit_diffs(dune_s.sand_depths(), dune_r.sand_depths());
    assert_eq!(dune_s.shadow_mask(), dune_r.shadow_mask());

    // 10. Life
    let grid = HabitatGrid::new(25, 19, 1.0).expect("habitat");
    let habitat = vec![HabitatCell::uniform(1.0); grid.len()];
    let species = vec![
        SpeciesConfig::prey(0.20, 0.0, 0.45),
        SpeciesConfig::predator(0.20, 0.0, 0.25),
    ];
    let mut life_s = SpatialPopulations::with_dynamics(
        grid,
        habitat,
        species,
        LocalDynamics::RosenzweigMacArthur(RosenzweigMacArthurParams::spirals()),
    )
    .expect("life");
    let mut life_r = life_s.clone();
    for _ in 0..6 {
        life_s.try_step(Seconds(1.0 / 60.0)).expect("simd");
        life_r.try_step_scalar(Seconds(1.0 / 60.0)).expect("scalar");
    }
    diffs += count_bit_diffs(
        life_s.species_slice(0).expect("prey"),
        life_r.species_slice(0).expect("prey"),
    );
    diffs += count_bit_diffs(
        life_s.species_slice(1).expect("pred"),
        life_r.species_slice(1).expect("pred"),
    );
    diffs
}

/// Plan acceptance test verifying zero bit differences between SIMD stencil
/// kernels and scalar twins across all simbiguity-math stencil kernels and all
/// ten converted grid simulation engines.
#[test]
fn stencil_simd_matches_scalar() {
    let math_diffs = verify_math_1d_and_ops() + verify_math_2d_stencils();
    let mw_diffs = verify_morphogenesis_and_wildfire();
    let lga_diffs = verify_lava_glaciers_avalanche_surf();
    let iha_diffs = verify_ice_hurricanes_aeolian_life();
    let total_diffs = math_diffs + mw_diffs + lga_diffs + iha_diffs;
    assert_eq!(
        total_diffs, 0,
        "stencil SIMD diverged from scalar: math={math_diffs}, morph/wildfire={mw_diffs}, lava/glaciers/avalanche/surf={lga_diffs}, ice/hurricanes/aeolian/life={iha_diffs}"
    );
}

/// Plan acceptance test verifying 256x256 morphogenesis SIMD stencil speedup is
/// at least 1.5x over its bit-identical scalar twin in release mode.
#[test]
#[ignore = "xtask_perf"]
fn morphogenesis_256_simd_speedup() {
    const { assert!(HAS_HW_SIMD, "native acceptance test expects hardware SIMD") };
    let dom = Domain::plane(17, 13, 1.0).expect("dom");
    let mut simd = Pattern::new(presets::mitosis_model(), dom, 42).expect("pattern");
    simd.seed_spot(0.5, 0.5, 0.15);
    let mut scalar = simd.clone();
    simd.step_dt(0.5).expect("simd");
    scalar.step_dt_scalar(0.5).expect("scalar");
    assert_eq!(count_bit_diffs(simd.u_field(), scalar.u_field()), 0);
    let ratio = crate::simd_tests::measure_release_simd_speedup(
        "morphogenesis_256_simd_speedup",
        "morphogenesis_256_simd",
        "morphogenesis_256_scalar",
        1.5,
    );
    assert!(
        ratio >= 1.5,
        "morphogenesis_256_simd_speedup = {ratio:.2}x, expected >= 1.5x"
    );
}

/// Plan acceptance test verifying 512x512 wildfire SIMD MTT speedup is at least
/// 1.5x over its bit-identical scalar twin in release mode.
#[test]
#[ignore = "xtask_perf"]
fn wildfire_512_simd_speedup() {
    const { assert!(HAS_HW_SIMD, "native acceptance test expects hardware SIMD") };
    let heights = rand_grid(0x512, 17 * 13, 10.0, 0.0);
    let (mut gx_s, mut gy_s) = ([0.0; 221], [0.0; 221]);
    let (mut gx_r, mut gy_r) = ([0.0; 221], [0.0; 221]);
    gradient_2d(&heights, &mut gx_s, &mut gy_s, 17, 13, 0.25, Halo::CLAMP);
    gradient_2d_scalar(&heights, &mut gx_r, &mut gy_r, 17, 13, 0.25, Halo::CLAMP);
    assert_eq!(
        count_bit_diffs(&gx_s, &gx_r) + count_bit_diffs(&gy_s, &gy_r),
        0
    );
    let ratio = crate::simd_tests::measure_release_simd_speedup(
        "wildfire_512_simd_speedup",
        "wildfire_512_simd",
        "wildfire_512_scalar",
        1.5,
    );
    assert!(
        ratio >= 1.5,
        "wildfire_512_simd_speedup = {ratio:.2}x, expected >= 1.5x"
    );
}
