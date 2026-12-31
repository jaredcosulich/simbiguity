use simbiguity_aurora_wasm::{AuroraView, PresetKind};
use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

/// Plan acceptance (`aurora_live_step_cost` warm allocs == 0): after warm-up,
/// `AuroraView::step(0.16)` allocates zero heap memory across all four presets
/// (`Quiet`, `Substorm`, `Sar`, `Dipole`), and warm fjord camera motion
/// (`orbit` / `zoom`) allocates zero heap memory when re-baking water.
#[test]
fn aurora_warm_live_step_allocates_nothing() {
    for kind in [
        PresetKind::Quiet,
        PresetKind::Substorm,
        PresetKind::Sar,
        PresetKind::Dipole,
    ] {
        let mut view = AuroraView::new(kind).expect("aurora view");
        for _ in 0..5 {
            view.step(0.16);
        }
        let _ = view.encode(320, 240);

        let (step_allocs, ()) = count_allocations(|| {
            for _ in 0..10 {
                view.step(0.16);
            }
        });
        assert_eq!(
            step_allocs, 0,
            "preset {kind:?}: warm AuroraView::step(0.16) allocated {step_allocs}x"
        );

        if kind.is_fjord() {
            // Warm one camera move so any scratch capacity is settled.
            view.orbit(0.05, -0.02);
            let (cam_allocs, ()) = count_allocations(|| {
                view.orbit(0.08, 0.03);
                view.zoom(0.95);
            });
            assert_eq!(
                cam_allocs, 0,
                "preset {kind:?}: warm fjord orbit/zoom allocated {cam_allocs}x"
            );
        }
    }
}
