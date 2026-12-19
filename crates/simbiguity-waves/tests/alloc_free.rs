use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};
use simbiguity_waves::{
    Ocean, OceanCascades, OceanCascadesF32, OceanF32, OceanParams, DEFAULT_CASCADE_SIZES,
};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

/// Verifies that warmed-up `step` calls on `Ocean`, `OceanF32`,
/// `OceanCascades`, and `OceanCascadesF32` perform zero heap allocations
/// across uniform phasor recurrence steps, renormalisation boundaries, and
/// irregular `dt` reseeds.
#[test]
fn warm_ocean_step_allocates_nothing() {
    let params = OceanParams::open_sea(11.0, 80.0, 250.0, 64, 42);
    let mut ocean64 = Ocean::new(params).expect("f64 ocean");
    let mut ocean32 = OceanF32::new(params).expect("f32 ocean");
    let mut casc64 = OceanCascades::new(params, DEFAULT_CASCADE_SIZES).expect("f64 cascades");
    let mut casc32 = OceanCascadesF32::new(params, DEFAULT_CASCADE_SIZES).expect("f32 cascades");

    // Warm up one step.
    ocean64.step(0.05);
    ocean32.step(0.05);
    casc64.step(0.05);
    casc32.step(0.05);

    let (a64, ()) = count_allocations(|| {
        for s in 2..=70 {
            ocean64.step((s as f64) * 0.05);
        }
        ocean64.step(9.123);
    });
    assert_eq!(a64, 0, "Ocean::step allocated {a64}x");

    let (a32, ()) = count_allocations(|| {
        for s in 2..=25 {
            ocean32.step((s as f64) * 0.05);
        }
        ocean32.step(9.123);
    });
    assert_eq!(a32, 0, "OceanF32::step allocated {a32}x");

    let (ac64, ()) = count_allocations(|| {
        for s in 2..=10 {
            casc64.step((s as f64) * 0.05);
        }
    });
    assert_eq!(ac64, 0, "OceanCascades::step allocated {ac64}x");

    let (ac32, ()) = count_allocations(|| {
        for s in 2..=10 {
            casc32.step((s as f64) * 0.05);
        }
    });
    assert_eq!(ac32, 0, "OceanCascadesF32::step allocated {ac32}x");
}
