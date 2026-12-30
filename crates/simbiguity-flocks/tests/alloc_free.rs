use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_flocks::{Bounds, Flock, Obstacle, Predator, Species};
use simbiguity_math::Vec3;

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

/// Plan acceptance (`flock_step_allocates_nothing == 0`): after warm-up,
/// stepping a 5,000-bird starling murmuration with an active falcon and
/// obstacle (and a smaller sardine school) performs zero heap allocations.
#[test]
fn flock_step_allocates_nothing() {
    let mut flock = Flock::new(Species::starling(), 5_000, Bounds::murmuration(), 42)
        .expect("valid 5000-bird flock")
        .with_predator(Predator::falcon(Vec3::new(-28.0, 32.0, -18.0)))
        .with_obstacle(Obstacle::Sphere {
            center: Vec3::new(0.0, 24.0, 0.0),
            radius: 3.0,
        });
    // Warm up reusable spatial index and scratch buffers.
    for _ in 0..3 {
        flock.step(Seconds(1.0 / 30.0));
    }

    let (allocs, ()) = count_allocations(|| {
        for _ in 0..5 {
            flock.step(Seconds(1.0 / 30.0));
        }
    });
    assert_eq!(
        allocs, 0,
        "Flock::step (5000 starlings) allocated {allocs}x after warm-up"
    );
    assert_eq!(flock.state().steps, 8);

    // Also verify smaller flocks (below the 256-bird pre-reserve threshold)
    // settle into zero allocations after warm-up.
    let mut school = Flock::new(Species::sardine(), 120, Bounds::school(), 7)
        .expect("valid sardine school")
        .with_predator(Predator::shark(Vec3::new(0.0, 0.0, 0.0)));
    for _ in 0..5 {
        school.step(Seconds(1.0 / 30.0));
    }
    let (school_allocs, ()) = count_allocations(|| {
        for _ in 0..5 {
            school.step(Seconds(1.0 / 30.0));
        }
    });
    assert_eq!(
        school_allocs, 0,
        "Flock::step (120 sardines) allocated {school_allocs}x after warm-up"
    );
}
