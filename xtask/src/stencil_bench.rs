//! Native SIMD-vs-scalar benchmark fixtures for the 10 grid simulation engines
//! built on `simbiguity_math::stencil` and `simbiguity_math::simd`.

use simbiguity_aeolian::{DuneField, GrainMaterial};
use simbiguity_avalanche::{
    AvalancheField, AvalancheInput, Boundary as AvalancheBoundary, VoellmyParams,
};
use simbiguity_core::{Seconds, Simulation};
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
use simbiguity_morphogenesis::{presets, Domain, Pattern};
use simbiguity_surf::{SurfParams, SurfZone};
use simbiguity_wildfire::{TerrainGrid, Wildfire};

use crate::bench_fixtures::{bench_with_counts, bench_with_setup, BenchResult};

/// Fixture names run by `bench_fixtures::run_all` for the 10 grid engines.
pub const STENCIL_BENCH_NAMES: &[&str] = &[
    "morphogenesis_256_simd",
    "morphogenesis_256_scalar",
    "wildfire_512_simd",
    "wildfire_512_scalar",
    "lava_256_simd",
    "lava_256_scalar",
    "glaciers_256_simd",
    "glaciers_256_scalar",
    "avalanche_128_simd",
    "avalanche_128_scalar",
    "surf_128_simd",
    "surf_128_scalar",
    "ice_256_simd",
    "ice_256_scalar",
    "hurricanes_256_simd",
    "hurricanes_256_scalar",
    "aeolian_256_simd",
    "aeolian_256_scalar",
    "life_256_simd",
    "life_256_scalar",
];

/// Runs a single stencil-engine benchmark fixture if `name` matches one of the
/// 10 grid-simulation SIMD/scalar pairs.
pub fn run_single(name: &str) -> Option<BenchResult> {
    match name {
        "morphogenesis_256_simd" => Some(bench_morphogenesis_256(name, true)),
        "morphogenesis_256_scalar" => Some(bench_morphogenesis_256(name, false)),
        "wildfire_512_simd" => Some(bench_wildfire_512(name, true)),
        "wildfire_512_scalar" => Some(bench_wildfire_512(name, false)),
        "lava_256_simd" => Some(bench_lava_256(name, true)),
        "lava_256_scalar" => Some(bench_lava_256(name, false)),
        "glaciers_256_simd" => Some(bench_glaciers_256(name, true)),
        "glaciers_256_scalar" => Some(bench_glaciers_256(name, false)),
        "avalanche_128_simd" => Some(bench_avalanche_128(name, true)),
        "avalanche_128_scalar" => Some(bench_avalanche_128(name, false)),
        "surf_128_simd" => Some(bench_surf_128(name, true)),
        "surf_128_scalar" => Some(bench_surf_128(name, false)),
        "ice_256_simd" => Some(bench_ice_256(name, true)),
        "ice_256_scalar" => Some(bench_ice_256(name, false)),
        "hurricanes_256_simd" => Some(bench_hurricanes_256(name, true)),
        "hurricanes_256_scalar" => Some(bench_hurricanes_256(name, false)),
        "aeolian_256_simd" => Some(bench_aeolian_256(name, true)),
        "aeolian_256_scalar" => Some(bench_aeolian_256(name, false)),
        "life_256_simd" => Some(bench_life_256(name, true)),
        "life_256_scalar" => Some(bench_life_256(name, false)),
        _ => None,
    }
}

fn bench_morphogenesis_256(name: &str, use_simd: bool) -> BenchResult {
    let model = presets::mitosis_model();
    let domain = Domain::plane(256, 256, 1.0).expect("256x256 plane");
    let mut pat = Pattern::new(model, domain, 42).expect("256x256 pattern");
    pat.seed_spot(0.5, 0.5, 0.08);
    for _ in 0..5 {
        pat.step_dt(1.0).expect("warmup step");
    }
    bench_with_counts(name, 2, 11, || {
        for _ in 0..10 {
            if use_simd {
                pat.step_dt(1.0).expect("simd step");
            } else {
                pat.step_dt_scalar(1.0).expect("scalar step");
            }
        }
        std::hint::black_box(pat.state().mean_activator);
    })
}

fn bench_wildfire_512(name: &str, use_simd: bool) -> BenchResult {
    let grid = TerrainGrid::flat(512, 512, 4.0).expect("512x512 grid");
    let mut base = Wildfire::uniform(grid, 1, 0xB0D6_0512).expect("wildfire");
    base.set_dead_moisture(0.06).expect("moisture");
    base.set_wind(3.0, 0.5).expect("wind");
    base.ignite_cell(128, 256).expect("ignite");
    for _ in 0..40 {
        base.step(Seconds(1.0));
    }
    bench_with_setup(
        name,
        1,
        7,
        || base.clone(),
        |fire| {
            for _ in 0..20 {
                if use_simd {
                    fire.step(Seconds(1.0));
                } else {
                    fire.step_scalar(Seconds(1.0));
                }
            }
            std::hint::black_box(fire.state().affected_area_m2);
        },
    )
}

fn bench_lava_256(name: &str, use_simd: bool) -> BenchResult {
    let nx = 256;
    let nz = 256;
    let dx = 5.0;
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            let dz = (iz as f64 - 128.0) * 0.02;
            bed[iz * nx + ix] = 0.08 * (nx - ix) as f64 + 0.4 * dz * dz;
        }
    }
    let mut flow = LavaFlow::new(nx, nz, &bed, dx, LavaKind::Basalt).expect("256x256 grid");
    flow.set_vent(32, 128, 18.0, 1440.0).expect("vent");
    for _ in 0..10 {
        flow.step(Seconds(1.0));
    }
    bench_with_counts(name, 2, 11, || {
        for _ in 0..8 {
            if use_simd {
                flow.step(Seconds::from_hz(60.0));
            } else {
                flow.step_scalar(Seconds::from_hz(60.0));
            }
        }
        std::hint::black_box(flow.thickness_at(160.0, 640.0));
    })
}

fn bench_glaciers_256(name: &str, use_simd: bool) -> BenchResult {
    let nx = 256;
    let nz = 256;
    let dx = 400.0;
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        let dz = (iz as f64 - 127.5) / 127.5;
        for ix in 0..nx {
            let ux = ix as f64 / (nx - 1) as f64;
            bed[iz * nx + ix] = 3200.0 - 1100.0 * ux + 260.0 * dz * dz;
        }
    }
    let params = GlacierParams {
        sliding: SlidingParams {
            sliding_coeff: 2.0e-17,
            weertman_m: 2.0,
            abrasion_coeff: 1.0e-4,
        },
        ..GlacierParams::default()
    };
    let mut glacier = Glacier::with_params(nx, nz, &bed, dx, params).expect("256x256 glacier");
    glacier.set_boundary(GlacierBoundary::OpenEnds);
    let seed: Vec<f64> = bed
        .iter()
        .map(|&b| ((b - 2700.0) * 0.14).clamp(0.0, 90.0))
        .collect();
    glacier.set_thickness(&seed).expect("seed");
    glacier.step(Seconds(SECONDS_PER_YEAR));
    bench_with_counts(name, 2, 9, || {
        for _ in 0..3 {
            if use_simd {
                glacier.step(Seconds(SECONDS_PER_YEAR));
            } else {
                glacier.step_scalar(Seconds(SECONDS_PER_YEAR));
            }
        }
        std::hint::black_box(glacier.thickness()[0]);
    })
}

fn bench_avalanche_128(name: &str, use_simd: bool) -> BenchResult {
    let width = 128;
    let height = 128;
    let dx = 4.0;
    let half_z = 0.5 * (height as f64) * dx;
    let mut bed = Vec::with_capacity(width * height);
    for iz in 0..height {
        let wz = (iz as f64 + 0.5) * dx;
        let dz = (wz - half_z) / half_z;
        for ix in 0..width {
            let wx = (ix as f64 + 0.5) * dx;
            let steep = if wx < 140.0 {
                (140.0 - wx) * 0.72 + 45.0
            } else {
                45.0 * (-(wx - 140.0) / 70.0).exp()
            };
            let fan = ((width as f64 * dx) - wx) * 0.04;
            let walls = 28.0 * dz * dz;
            bed.push(2500.0 + steep + fan + walls);
        }
    }
    let params = VoellmyParams::dry_snow();
    let mut base = AvalancheField::new(width, height, &bed, dx, params, 0x1280_A7A1)
        .expect("128x128 avalanche");
    base.set_boundary(AvalancheBoundary::Closed);
    base.set_snowpack(&vec![1.4; width * height])
        .expect("snowpack");
    base.apply(AvalancheInput::ReleaseSlab {
        center_x: 92.0,
        center_z: 256.0,
        radius_x: 38.0,
        radius_z: 56.0,
        depth_m: 2.6,
    });
    for _ in 0..20 {
        base.step(Seconds(1.0 / 60.0));
    }
    bench_with_setup(
        name,
        2,
        9,
        || base.clone(),
        |field| {
            for _ in 0..6 {
                if use_simd {
                    field.step(Seconds(1.0 / 60.0));
                } else {
                    field.step_scalar(Seconds(1.0 / 60.0));
                }
            }
            std::hint::black_box(field.state().elapsed_s);
        },
    )
}

fn bench_surf_128(name: &str, use_simd: bool) -> BenchResult {
    let params = SurfParams {
        width: 128,
        height: 128,
        cell_size: 1.0,
        offshore_height: 1.5,
        wave_period: 9.0,
        offshore_angle_rad: 0.15,
        beach_slope: 0.06,
        ..SurfParams::default()
    };
    let mut sim = SurfZone::with_sandbar_rip(params, 1.5, 7.0).expect("128x128 surf zone");
    for _ in 0..10 {
        sim.step(Seconds(1.0 / 60.0));
    }
    bench_with_counts(name, 2, 11, || {
        for _ in 0..6 {
            if use_simd {
                sim.step(Seconds(1.0 / 60.0));
            } else {
                sim.step_scalar(Seconds(1.0 / 60.0));
            }
        }
        std::hint::black_box(sim.state().max_setup);
    })
}

fn bench_ice_256(name: &str, use_simd: bool) -> BenchResult {
    let mut pack = IcePack::new(256, 256, 0.88, 1.1, PackParams::default()).expect("256x256 ice");
    let forcing = PackForcing {
        wind_u: 10.0,
        wind_v: 3.0,
        wind_divergence_x: 2.0,
        air_temp_c: -18.0,
        refreeze_leads: true,
    };
    pack.step_with_forcing(1_800.0, forcing);
    bench_with_counts(name, 2, 11, || {
        for _ in 0..5 {
            if use_simd {
                pack.step_with_forcing(1_800.0, forcing);
            } else {
                pack.step_with_forcing_scalar(1_800.0, forcing);
            }
        }
        std::hint::black_box(pack.state().elapsed_s);
    })
}

fn bench_hurricanes_256(name: &str, use_simd: bool) -> BenchResult {
    let config = StormConfig {
        grid_width: 256,
        grid_height: 256,
        ..StormConfig::default()
    };
    let env = StormEnvironment::default();
    let mut storm = Storm::new(config, env, 42).expect("256x256 storm");
    storm.step(Seconds(600.0));
    bench_with_counts(name, 2, 11, || {
        for _ in 0..8 {
            if use_simd {
                storm.try_step(Seconds(600.0)).expect("simd step");
            } else {
                storm.try_step_scalar(Seconds(600.0)).expect("scalar step");
            }
        }
        std::hint::black_box(storm.wind_speed()[0]);
    })
}

fn bench_aeolian_256(name: &str, use_simd: bool) -> BenchResult {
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
    let mut field = DuneField::new(nx, nz, &heights, 1.0, GrainMaterial::sand()).expect("256x256");
    field.set_uniform_friction_velocity(0.45).expect("u_star");
    for _ in 0..5 {
        field.advance(1.0);
    }
    bench_with_counts(name, 2, 11, || {
        for _ in 0..8 {
            if use_simd {
                field.advance(1.0);
            } else {
                field.advance_scalar(1.0);
            }
        }
        std::hint::black_box(field.state().total_volume_m3);
    })
}

fn bench_life_256(name: &str, use_simd: bool) -> BenchResult {
    let grid = HabitatGrid::new(256, 256, 1.0).expect("256x256 habitat");
    let habitat = vec![HabitatCell::uniform(1.0); grid.len()];
    let species = vec![
        SpeciesConfig::prey(0.20, 0.0, 0.45),
        SpeciesConfig::predator(0.20, 0.0, 0.25),
    ];
    let mut sim = SpatialPopulations::with_dynamics(
        grid,
        habitat,
        species,
        LocalDynamics::RosenzweigMacArthur(RosenzweigMacArthurParams::spirals()),
    )
    .expect("256x256 spatial");
    for _ in 0..5 {
        sim.try_step(Seconds(1.0 / 60.0)).expect("warmup");
    }
    bench_with_counts(name, 2, 11, || {
        for _ in 0..8 {
            if use_simd {
                sim.try_step(Seconds(1.0 / 60.0)).expect("simd step");
            } else {
                sim.try_step_scalar(Seconds(1.0 / 60.0))
                    .expect("scalar step");
            }
        }
        std::hint::black_box(sim.time());
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies STENCIL_BENCH_NAMES registers all 10 SIMD/scalar fixture pairs
    /// and run_single returns None for unknown fixture names.
    #[test]
    fn stencil_bench_names_and_unknown_lookup() {
        assert_eq!(STENCIL_BENCH_NAMES.len(), 20);
        assert!(run_single("nonexistent_stencil_fixture").is_none());
    }
}
