use simbiguity_core::alloc_count::{count_allocations, CountingAllocator};
use simbiguity_math::Vec2;
use simbiguity_moisture::{AmbientAir, Boundary, Sheet, SheetMaterial};

#[global_allocator]
static ALLOC: CountingAllocator = CountingAllocator::new();

/// Plan acceptance (`warm_step_allocates_nothing == 0`): after warm-up,
/// `Sheet::step_seconds` allocates zero heap memory across 2D porous sheets
/// (paper, cotton, plaster), 1D `SaturatedLeft` columns, and non-porous glass.
#[test]
fn warm_step_allocates_nothing() {
    // 1. 2D anisotropic porous paper sheet with solute drip.
    let catalog_paper = simbiguity_materials::find("paper").expect("paper in catalog");
    let paper_mat = SheetMaterial::from_material(catalog_paper, 0.12e-3)
        .expect("paper material")
        .with_grain_anisotropy(3.2, 0.55)
        .expect("anisotropy");
    let mut paper = Sheet::new(37, 37, 1.6e-3, paper_mat)
        .expect("paper sheet")
        .with_air(AmbientAir::ROOM)
        .expect("room air");
    let (pw, ph) = paper.physical_size();
    paper
        .drip_solute(Vec2::new(pw * 0.5, ph * 0.5), 6.0e-9, 1.5, 4.2e-3)
        .expect("drip");
    paper.step_seconds(0.1);

    let (paper_allocs, ()) = count_allocations(|| {
        for _ in 0..5 {
            paper.step_seconds(0.1);
        }
    });
    assert_eq!(
        paper_allocs, 0,
        "2D porous Sheet::step_seconds allocated {paper_allocs}x after warm-up"
    );

    // 2. 1D SaturatedLeft column (Thomas algorithm path).
    let col_mat = SheetMaterial::porous(0.40, 0.1e-3, 0.35, 1.0e-3).expect("col mat");
    let mut col = Sheet::new(40, 1, 0.1e-3, col_mat)
        .expect("col sheet")
        .with_boundary(Boundary::SaturatedLeft);
    col.step_seconds(0.5);
    let (col_allocs, ()) = count_allocations(|| {
        for _ in 0..5 {
            col.step_seconds(0.5);
        }
    });
    assert_eq!(
        col_allocs, 0,
        "1D Thomas Sheet::step_seconds allocated {col_allocs}x after warm-up"
    );

    // 3. Non-porous glass sheet with beaded surface drops.
    let mut glass = Sheet::from_catalog(37, 37, 1.5e-3, 0.40e-3, "glass").expect("glass");
    let (gw, gh) = glass.physical_size();
    glass
        .drip_solute(Vec2::new(gw * 0.5, gh * 0.5), 2.0e-8, 1.0, 7.0e-3)
        .expect("glass drip");
    glass.step_seconds(0.1);
    let (glass_allocs, ()) = count_allocations(|| {
        for _ in 0..5 {
            glass.step_seconds(0.1);
        }
    });
    assert_eq!(
        glass_allocs, 0,
        "Glass Sheet::step_seconds allocated {glass_allocs}x after warm-up"
    );
}
