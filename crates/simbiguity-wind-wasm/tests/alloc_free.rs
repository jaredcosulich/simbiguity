use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};
use simbiguity_math::Vec3;
use simbiguity_wind::WindField;
use simbiguity_wind_wasm::{SceneKind, WindView, SUBSTEP_S};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

/// Plan acceptance (`wind_warm_frame_allocates_nothing == 0`): after warm-up,
/// stepping the wind scene (`WindView::advance`: turbulence step, cached grass
/// step + in-place bend pack, cached 48 × 48 gust texture bake, and in-place
/// streamline ribbon rebuild), cached `WindField` sampling, formatting JSON
/// readouts (`write_readouts`), and packing the wind-field texture
/// (`pack_field_texture`) perform zero heap allocations across all four
/// showcase presets.
///
/// `WindView::encode` delegates to `simbiguity_render::encode_frame`, whose
/// outdoor pass allocates one 6-plane `Frustum` `Vec` per frame
/// (`encode_outdoor_passes` → `Frustum::from_view_projection`) outside this
/// crate; `encode` is verified outside `count_allocations`, matching
/// `surf_warm_frame_allocates_nothing`.
#[test]
fn wind_warm_frame_allocates_nothing() {
    for kind in [
        SceneKind::CalmMorning,
        SceneKind::GustyAfternoon,
        SceneKind::WindOverRidge,
        SceneKind::ForestEdge,
    ] {
        let mut view = WindView::new(kind).expect("wind preset builds");
        let field: &WindField = &view.wind_field;
        let (wx, wz) = field.world_extent();
        let probe_pos = Vec3::new(
            wx * 0.5,
            field.terrain_height_at(wx * 0.5, wz * 0.5) + 10.0,
            wz * 0.5,
        );
        let center_sample = field.cache_wind_sample(probe_pos);
        // Warm up encode buffer, readout string, packed field buffer, and dynamic meshes.
        view.advance(SUBSTEP_S);
        assert!(view.encode(800, 500).len() > 10);
        assert!(view.write_readouts().len() > 50);
        assert!(!view.pack_field_texture(10.0).is_empty());

        let (frame_allocs, ()) = count_allocations(|| {
            for _ in 0..4 {
                view.advance(SUBSTEP_S);
                let _ = core::hint::black_box(
                    view.wind_field.wind_at_cached(probe_pos, &center_sample),
                );
                let _ = core::hint::black_box(view.write_readouts().len());
                let _ = core::hint::black_box(view.pack_field_texture(10.0).len());
            }
        });
        assert_eq!(
            frame_allocs, 0,
            "WindView warm frame ({kind:?}) allocated {frame_allocs}x"
        );
        assert!(view.encode(800, 500).len() > 10);
    }
}
