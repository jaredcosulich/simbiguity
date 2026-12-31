//! Steady-state zero-allocation verification for the caustics demo bridge and
//! single-pass dispersive RGB caustic solver.

use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};
use simbiguity_math::Vec3;
use simbiguity_optics::{
    caustic_irradiance_grid_rgb_into, SpectralCausticMap, WATER_DISPERSION_RGB,
};
use simbiguity_optics_wasm::{
    optics_caustics_eval_spectral, optics_caustics_render_frame, optics_pool_calm,
    optics_pool_drop, optics_pool_free, optics_pool_new, optics_pool_step,
};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

/// Plan acceptance (`caustics_map_steady_state_allocations == 0`): after
/// warm-up, neither `caustic_irradiance_grid_rgb_into` nor the full bridge
/// `optics_caustics_eval_spectral` + `optics_pool_step` performs any heap
/// allocations across animated or still frames.
#[test]
fn caustics_map_steady_state_allocations() {
    let n = 128usize;
    let cell = 0.015;
    let span = (n - 1) as f64 * cell;

    // 1. Direct optics solver: 0 allocations after warm-up.
    let heights = vec![0.0_f64; n * n];
    let sun = Vec3::new(0.25, 0.94, 0.22);
    let mut map = SpectralCausticMap::default();
    let mut scratch = Vec::new();
    caustic_irradiance_grid_rgb_into(
        &heights,
        n,
        n,
        cell,
        sun,
        1.0,
        WATER_DISPERSION_RGB,
        &mut map,
        &mut scratch,
    )
    .expect("warm up rgb_into");

    let (solver_allocs, ()) = count_allocations(|| {
        for _ in 0..8 {
            caustic_irradiance_grid_rgb_into(
                &heights,
                n,
                n,
                cell,
                sun,
                1.0,
                WATER_DISPERSION_RGB,
                &mut map,
                &mut scratch,
            )
            .expect("steady-state rgb_into");
        }
    });
    assert_eq!(
        solver_allocs, 0,
        "caustic_irradiance_grid_rgb_into allocated {solver_allocs}x after warm-up"
    );

    // 2. Full C-ABI bridge: optics_pool_step + optics_caustics_eval_spectral + render_frame.
    unsafe {
        let handle = optics_pool_new(n as u32, n as u32, cell);
        assert!(handle > 0);
        assert_eq!(
            optics_pool_drop(handle, span * 0.5, span * 0.5, 0.13, 0.032),
            0
        );
        assert_eq!(optics_pool_step(handle, 34), 0);
        // Warm-up initializes CausticsScene, spectral_cache, spectral_scratch, and OUT_F64.
        assert_eq!(
            optics_caustics_eval_spectral(handle, 75.0, 28.0, 1.0, 1.0),
            0
        );
        assert!(optics_caustics_render_frame(handle, 640, 400) > 0);

        let (animated_allocs, ()) = count_allocations(|| {
            for _ in 0..10 {
                assert_eq!(optics_pool_step(handle, 1), 0);
                assert_eq!(
                    optics_caustics_eval_spectral(handle, 75.0, 28.0, 1.0, 1.0),
                    0
                );
            }
        });
        assert_eq!(
            animated_allocs, 0,
            "animated optics_caustics_eval_spectral allocated {animated_allocs}x after warm-up"
        );

        // Still pool also allocates nothing across repeated evaluations.
        assert_eq!(optics_pool_calm(handle), 0);
        assert_eq!(
            optics_caustics_eval_spectral(handle, 75.0, 28.0, 1.0, 1.0),
            0
        );
        let (still_allocs, ()) = count_allocations(|| {
            for _ in 0..5 {
                assert_eq!(optics_pool_step(handle, 1), 0);
                assert_eq!(
                    optics_caustics_eval_spectral(handle, 75.0, 28.0, 1.0, 1.0),
                    0
                );
            }
        });
        assert_eq!(
            still_allocs, 0,
            "still optics_caustics_eval_spectral allocated {still_allocs}x after warm-up"
        );

        assert_eq!(optics_pool_free(handle), 0);
    }
}
