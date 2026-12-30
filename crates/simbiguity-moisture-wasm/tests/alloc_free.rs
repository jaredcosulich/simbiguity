use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};
use simbiguity_moisture_wasm::{MoistureView, SceneKind};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

/// Plan acceptance (`warm_advance_allocates_nothing == 0`): after warm-up,
/// `MoistureView::advance(0.1)` (stepping plus full albedo and roughness
/// texture rebake) performs zero heap allocations across all four scene kinds.
#[test]
fn warm_advance_allocates_nothing() {
    for kind in [
        SceneKind::Paper,
        SceneKind::Cloth,
        SceneKind::Glass,
        SceneKind::Plaster,
    ] {
        let mut view = MoistureView::new(kind).expect("scene builds");
        view.advance(0.1).expect("warmup advance");
        let (allocs, steps) = count_allocations(|| {
            let mut total = 0u32;
            for _ in 0..5 {
                total += view.advance(0.1).expect("warm advance");
            }
            total
        });
        assert!(steps >= 5);
        assert_eq!(
            allocs, 0,
            "MoistureView::advance({:?}) allocated {allocs}x after warm-up",
            kind
        );
    }
}
