use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};
use simbiguity_surf_wasm::{PresetKind, SurfView};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

/// Plan acceptance (`surf_warm_frame_allocates_nothing == 0`): after warm-up,
/// stepping the surf scene (`SurfView::step`: physics, buoys, 3D curling water
/// mesh update, spray/buoy markers, cached beach and water texture bakes, and
/// JSON readout formatting) performs zero heap allocations across all four
/// presets.
#[test]
fn surf_warm_frame_allocates_nothing() {
    for kind in [
        PresetKind::Spilling,
        PresetKind::Plunging,
        PresetKind::Rip,
        PresetKind::Longshore,
    ] {
        let mut view = SurfView::new(kind).expect("surf preset builds");
        view.step(0.22);
        assert!(view.encode(800, 500) > 0);

        let (step_allocs, ()) = count_allocations(|| {
            for _ in 0..4 {
                view.step(0.22);
            }
        });
        assert_eq!(
            step_allocs, 0,
            "SurfView::step ({kind:?}) allocated {step_allocs}x after warm-up"
        );
        assert!(view.encode(800, 500) > 0);
    }
}
