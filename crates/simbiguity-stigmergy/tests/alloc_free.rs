use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_stigmergy::{Colony, SlimeMould, TubeNetwork};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

/// Plan acceptance (`warm_step_allocates_nothing == 0`): after warm-up,
/// `TubeNetwork::step`, `Colony::step`, and `SlimeMould::step` each perform
/// zero heap allocations.
#[test]
fn warm_step_allocates_nothing() {
    // 1. Physarum Kirchhoff flow network (Nakagaki maze).
    let mut net = TubeNetwork::nakagaki_maze().expect("maze builds");
    net.step(Seconds(0.1));
    let (tube_allocs, ()) = count_allocations(|| {
        for _ in 0..10 {
            net.step(Seconds(0.1));
        }
    });
    assert_eq!(
        tube_allocs, 0,
        "TubeNetwork::step allocated {tube_allocs}x after warm-up"
    );
    assert!(net.state().steps >= 11);

    // 2. Deneubourg double-bridge ant colony.
    let mut colony = Colony::double_bridge(2.0, 80, 7).expect("colony builds");
    colony.step(Seconds(1.0 / 30.0));
    let (ant_allocs, ()) = count_allocations(|| {
        for _ in 0..5 {
            colony.step(Seconds(1.0 / 30.0));
        }
    });
    assert_eq!(
        ant_allocs, 0,
        "Colony::step allocated {ant_allocs}x after warm-up"
    );

    // 3. Jones motorised Physarum agent swarm.
    let mut mould = SlimeMould::oat_flake_network(200, 11).expect("slime mould builds");
    mould.step(Seconds(1.0 / 30.0));
    let (mould_allocs, ()) = count_allocations(|| {
        for _ in 0..5 {
            mould.step(Seconds(1.0 / 30.0));
        }
    });
    assert_eq!(
        mould_allocs, 0,
        "SlimeMould::step allocated {mould_allocs}x after warm-up"
    );
}
