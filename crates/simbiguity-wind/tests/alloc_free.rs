use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::Vec3;
use simbiguity_wind::{SurfaceCover, WindField, WindInput};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

fn hill_heights(nx: usize, nz: usize, cell: f64) -> Vec<f64> {
    let cx = nx as f64 * 0.5 * cell;
    let cz = nz as f64 * 0.5 * cell;
    let mut heights = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            let dx = (ix as f64 + 0.5) * cell - cx;
            let dz = (iz as f64 + 0.5) * cell - cz;
            let r2 = (dx * dx + dz * dz) / (120.0 * 120.0);
            heights[iz * nx + ix] = 45.0 / (1.0 + r2);
        }
    }
    heights
}

/// Plan acceptance (`warm_step_allocates_nothing == 0`): after warm-up,
/// stepping a 3D mass-consistent `WindField` (both steady advection and dirty
/// re-solves after wind/roughness changes) performs zero heap allocations.
#[test]
fn warm_step_allocates_nothing() {
    let (nx, nz, cell) = (20, 20, 25.0);
    let heights = hill_heights(nx, nz, cell);
    let mut wf = WindField::uniform_roughness(nx, nz, &heights, cell, 0.03, 17)
        .expect("wind field constructs");
    wf.set_mean_wind(12.0, 270.0, 10.0).expect("warm-up solve");
    wf.step(Seconds(0.05));

    // 1. Plain warmed-up simulation steps allocate nothing.
    let (step_allocs, ()) = count_allocations(|| {
        for _ in 0..5 {
            wf.step(Seconds(0.05));
        }
    });
    assert_eq!(step_allocs, 0, "WindField::step allocated {step_allocs}x");

    // 2. Dirty mass-consistent re-solve inside step() allocates nothing.
    let (dirty_allocs, ()) = count_allocations(|| {
        wf.apply(WindInput::SetMeanWind {
            speed_m_s: 15.0,
            from_deg: 225.0,
            reference_height_m: 10.0,
        });
        wf.step(Seconds(0.05));
    });
    assert_eq!(
        dirty_allocs, 0,
        "WindField dirty re-solve step allocated {dirty_allocs}x"
    );
    assert!(wf.max_divergence() <= 1e-6);

    // 3. Updating roughness map and re-solving allocates nothing.
    let new_z0 = vec![SurfaceCover::Forest.roughness_length_m(); nx * nz];
    let (rough_allocs, res) = count_allocations(|| wf.set_roughness_map(&new_z0, None));
    assert!(res.is_ok());
    assert_eq!(
        rough_allocs, 0,
        "WindField::set_roughness_map allocated {rough_allocs}x"
    );

    // 4. Sampling instantaneous wind allocates nothing.
    let (sample_allocs, v) = count_allocations(|| wf.wind_at(Vec3::new(250.0, 55.0, 250.0)));
    assert_eq!(
        sample_allocs, 0,
        "WindField::wind_at allocated {sample_allocs}x"
    );
    assert!(v.x.is_finite() && v.y.is_finite() && v.z.is_finite());
}

/// Verifies reusing scratch across multiple `set_mean_wind` calls leaves zero
/// stale state: a re-solved field matches a freshly constructed field bit for bit.
#[test]
fn reused_scratch_solve_is_bit_identical_to_fresh_solve() {
    let (nx, nz, cell) = (16, 16, 25.0);
    let heights = hill_heights(nx, nz, cell);
    let mut reused = WindField::uniform_roughness(nx, nz, &heights, cell, 0.03, 99).expect("ok");
    reused.set_mean_wind(8.0, 135.0, 10.0).expect("first");
    reused.set_mean_wind(14.0, 290.0, 10.0).expect("second");

    let mut fresh = WindField::uniform_roughness(nx, nz, &heights, cell, 0.03, 99).expect("ok");
    fresh.set_mean_wind(14.0, 290.0, 10.0).expect("fresh");

    assert_eq!(reused.fingerprint(), fresh.fingerprint());
    assert_eq!(
        reused.max_divergence().to_bits(),
        fresh.max_divergence().to_bits()
    );
}
