use super::*;

/// Flat untextured `render_material` for `"oak"` matches the catalog
/// `Look::albedo` channel-for-channel within `1e-6` (acceptance value).
#[test]
fn render_material_matches_catalog_albedo() {
    let entry = find_material("oak").expect("oak in catalog");
    let look = entry.look.expect("oak has look");
    let mat = render_material("oak", Finish::Raw, 0.0, 0).expect("render oak");
    let max_err = mat
        .color
        .iter()
        .zip(look.albedo.value)
        .map(|(&got, want)| (f64::from(got) - want).abs())
        .fold(0.0f64, f64::max);
    assert!(
        max_err <= 1e-6,
        "oak albedo max_err={max_err} > 1e-6: got {:?}, catalog {:?}",
        mat.color,
        look.albedo.value
    );
    assert!(mat.maps.albedo.is_none());
    assert_eq!(mat.maps.uv_offset, [0.0, 0.0]);
}

/// Requesting `"pine"` twenty times with distinct per-crate seeds bakes the
/// procedural pine texture set exactly once (acceptance value: 1 generation,
/// tolerance 0), while giving each crate its own UV offset and subtle variation.
#[test]
fn texture_cache_generates_each_preset_once() {
    let mut scene = Scene::new();
    let mut cache = MaterialCache::new(16);
    let mut mats = alloc::vec::Vec::new();
    for seed in 1..=20u64 {
        let m = cache
            .material(&mut scene, "pine", Finish::Raw, 0.0, seed)
            .expect("pine material");
        mats.push(m);
    }
    assert_eq!(cache.generations(), 1);
    assert_eq!(cache.len(), 1);
    assert!(!cache.is_empty());
    // One baked set registers 3 GPU textures (albedo, metal_rough, normal).
    assert_eq!(scene.textures.len(), 3);
    // Every crate shares the cached texture ids, with distinct per-seed offsets.
    let first_albedo = mats[0].maps.albedo;
    assert!(first_albedo.is_some());
    assert!(mats.iter().all(|m| m.maps.albedo == first_albedo));
    assert_ne!(mats[0].maps.uv_offset, mats[1].maps.uv_offset);
    assert_ne!(mats[0].color, mats[1].color);
}

/// Triplanar blend weights are always non-negative and sum to `1.0` within
/// `1e-9` for any normal — axis-aligned, diagonal, arbitrary, negative, zero,
/// or non-finite (acceptance value).
#[test]
fn triplanar_weights_sum_to_one() {
    let normals = [
        Vec3::X,
        -Vec3::X,
        Vec3::Y,
        -Vec3::Y,
        Vec3::Z,
        -Vec3::Z,
        Vec3::new(1.0, 1.0, 1.0).normalize().unwrap(),
        Vec3::new(1.0, 1.0, 0.0).normalize().unwrap(),
        Vec3::new(-0.37, 0.82, -0.44).normalize().unwrap(),
        Vec3::new(3.0, -7.0, 11.0),
        Vec3::ZERO,
        Vec3::new(f64::NAN, 1.0, 0.0),
        Vec3::new(f64::INFINITY, 0.0, 0.0),
    ];
    for n in normals {
        let w = triplanar_weights(n);
        assert!(
            w.iter().all(|&c| c.is_finite() && c >= 0.0),
            "n={n:?} w={w:?}"
        );
        let sum = w[0] + w[1] + w[2];
        assert!(
            (sum - 1.0).abs() <= 1e-9,
            "triplanar weights for {n:?} sum to {sum}, expected 1.0 ± 1e-9"
        );
    }
    assert_eq!(triplanar_weights(Vec3::Y), [0.0, 1.0, 0.0]);
    assert_eq!(triplanar_weights(Vec3::X), [1.0, 0.0, 0.0]);
    assert_eq!(triplanar_weights(Vec3::ZERO), [0.0, 1.0, 0.0]);
}

/// Material-aware bevel radii classify hard optical surfaces, metals/stone,
/// soft plaster/cloth, and everyday timber defaults.
#[test]
fn bevel_radius_for_scales_with_material_class() {
    assert_eq!(bevel_radius_for("glass"), 0.0015);
    assert_eq!(bevel_radius_for("porcelain"), 0.0015);
    assert_eq!(bevel_radius_for("brass"), 0.002);
    assert_eq!(bevel_radius_for("marble"), 0.002);
    assert_eq!(bevel_radius_for("lime-plaster"), 0.004);
    assert_eq!(bevel_radius_for("leather"), 0.004);
    assert_eq!(bevel_radius_for("oak"), DEFAULT_BEVEL_RADIUS);
    assert_eq!(bevel_radius_for("pine"), DEFAULT_BEVEL_RADIUS);
}

/// Seed 0 is canonical (zero UV offset, neutral variation); non-zero seeds
/// produce deterministic, bounded per-instance offsets and colour/roughness shifts.
#[test]
fn seed_helpers_are_deterministic_and_bounded() {
    assert_eq!(seed_uv_offset(0), [0.0, 0.0]);
    assert_eq!(seed_variation(0), ([1.0, 1.0, 1.0], 1.0));

    let off1 = seed_uv_offset(42);
    assert_eq!(off1, seed_uv_offset(42));
    assert_ne!(off1, seed_uv_offset(43));
    assert!(off1[0] >= 0.0 && off1[0] < 1.0 && off1[1] >= 0.0 && off1[1] < 1.0);

    let (c1, r1) = seed_variation(42);
    assert_eq!((c1, r1), seed_variation(42));
    assert!(c1.iter().all(|&v| v > 0.85 && v < 1.15));
    assert!((0.94..=1.06).contains(&r1));
}

/// `MaterialCache::floorboards` and `material_triplanar` attach cached maps,
/// enable triplanar projection with positive world-space scale, and darken +
/// add clearcoat gloss when wetness rises.
#[test]
fn cache_floorboards_triplanar_and_wetness_behaviour() {
    let mut scene = Scene::new();
    let mut cache = MaterialCache::new(16);

    let floor = cache
        .floorboards(&mut scene, Finish::Raw, 0.0, 1, true)
        .expect("floorboards");
    assert!(floor.maps.triplanar);
    assert!(floor.maps.triplanar_scale > 0.0);
    assert!(floor.maps.albedo.is_some());
    assert!(floor.maps.metal_rough.is_some());
    assert!(floor.maps.normal.is_some());

    let dry_plaster = cache
        .material_triplanar(&mut scene, "lime-plaster", Finish::Raw, 0.0, 2)
        .expect("dry plaster");
    let wet_plaster = cache
        .material_triplanar(&mut scene, "lime-plaster", Finish::Raw, 1.0, 2)
        .expect("wet plaster");
    assert!(dry_plaster.maps.triplanar);
    assert!(wet_plaster.maps.triplanar);
    // Dry and wet plaster reuse the same cached plaster texture set.
    assert_eq!(cache.generations(), 2);
    // Wet plaster darkens, becomes smoother, and gains a water clearcoat.
    assert!(wet_plaster.color[0] < dry_plaster.color[0]);
    assert!(wet_plaster.roughness < dry_plaster.roughness);
    assert!(wet_plaster.clearcoat > dry_plaster.clearcoat);

    // Unknown catalog ids fail cleanly on `render_material` and fall back on `catalog_material`.
    assert!(render_material("not-a-real-material", Finish::Raw, 0.0, 0).is_err());
    let fallback = catalog_material("not-a-real-material", Finish::Raw, 0.0, 0);
    assert!(fallback.roughness > 0.0);
}

/// `TextureRecipe::from_catalog_id`, `TextureRecipe::from_key`,
/// `MaterialCache::with_base_seed`, and `MaterialCache::get_or_bake` resolve
/// catalog/recipe keys and cache baked tiles by `(recipe, seed, size)`.
#[test]
fn texture_recipe_lookup_and_cache_direct_api() {
    assert_eq!(
        TextureRecipe::from_catalog_id("pine"),
        Some(TextureRecipe::Pine)
    );
    assert_eq!(
        TextureRecipe::from_catalog_id("floorboards"),
        Some(TextureRecipe::Floorboards)
    );
    assert_eq!(
        TextureRecipe::from_catalog_id("oak"),
        Some(TextureRecipe::Oak)
    );
    assert_eq!(TextureRecipe::from_catalog_id("glass"), None);

    assert_eq!(TextureRecipe::from_key("pine"), Some(TextureRecipe::Pine));
    assert_eq!(
        TextureRecipe::from_key("brushed-steel"),
        Some(TextureRecipe::BrushedSteel)
    );
    assert_eq!(
        TextureRecipe::from_key("damask wallpaper"),
        Some(TextureRecipe::Damask)
    );
    assert_eq!(TextureRecipe::from_key("unknown-key"), None);

    let mut scene = Scene::new();
    let mut cache = MaterialCache::new(16).with_base_seed(77);
    let a = cache
        .get_or_bake(&mut scene, TextureRecipe::Pine, 77, 16)
        .expect("bake pine");
    let b = cache
        .get_or_bake(&mut scene, TextureRecipe::Pine, 77, 16)
        .expect("cached pine");
    assert_eq!(a, b);
    assert_eq!(cache.generations(), 1);
    assert!(a.tile_metres > 0.0);
}

/// `Material` builder helpers (`with_roughness`, `with_metallic`, `with_tint`,
/// `with_triplanar`, `with_uv_offset`, `has_triplanar`) clamp and update
/// surface and triplanar flags deterministically.
#[test]
fn material_builder_modifiers_and_triplanar_flags() {
    let base = catalog_material("oak", Finish::Raw, 0.0, 0);
    assert!(!base.has_triplanar());

    let styled = base
        .with_roughness(0.35)
        .with_metallic(0.8)
        .with_tint([0.5, 0.25, 1.0]);
    assert!((styled.roughness - 0.35).abs() < 1e-6);
    assert!((styled.metallic - 0.8).abs() < 1e-6);
    assert!((styled.color[0] - base.color[0] * 0.5).abs() < 1e-6);
    assert!((styled.color[1] - base.color[1] * 0.25).abs() < 1e-6);
    assert!((styled.color[2] - base.color[2]).abs() < 1e-6);

    let offset_only = base.with_uv_offset([0.25, 0.5]);
    assert_eq!(offset_only.maps.uv_offset, [0.25, 0.5]);
    assert!(offset_only.has_triplanar());

    let tri = base.with_triplanar(2.5);
    assert!(tri.maps.triplanar);
    assert!((tri.maps.triplanar_scale - 2.5).abs() < 1e-6);
    assert!(tri.has_triplanar());

    let glow = Material::emissive([1.0, 0.8, 0.4], 0.25, 12.0);
    assert_eq!(glow.color, [1.0, 0.8, 0.4]);
    assert!((glow.roughness - 0.25).abs() < 1e-6);
    assert_eq!(glow.metallic, 0.0);
    assert!((glow.emissive - 12.0).abs() < 1e-6);
    let floored = Material::emissive([1.0, 1.0, 1.0], 0.5, 0.0);
    assert!((floored.emissive - 0.01).abs() < 1e-6);
}

/// Photograph-calibrated `wool-carpet`, `primed-canvas`, `pine-floorboards`
/// and worn `"brass"` resolve to their dedicated `TextureRecipe` variants and
/// bake distinct cached texture sets.
#[test]
fn calibrated_recipes_wire_wool_canvas_pine_floorboards_and_worn_brass() {
    assert_eq!(
        TextureRecipe::from_catalog_id("wool-carpet"),
        Some(TextureRecipe::Wool)
    );
    assert_eq!(
        TextureRecipe::from_catalog_id("primed-canvas"),
        Some(TextureRecipe::Canvas)
    );
    assert_eq!(
        TextureRecipe::from_catalog_id("pine-floorboards"),
        Some(TextureRecipe::PineFloorboards)
    );
    assert_eq!(
        TextureRecipe::from_key("aged brass"),
        Some(TextureRecipe::TarnishedBrass)
    );

    let mut scene = Scene::new();
    let mut cache = MaterialCache::new(16);
    let wool = cache
        .material(&mut scene, "wool-carpet", Finish::Raw, 0.0, 1)
        .expect("wool-carpet material");
    let canvas = cache
        .material(&mut scene, "primed-canvas", Finish::Raw, 0.0, 2)
        .expect("primed-canvas material");
    let pine_floor = cache
        .pine_floorboards(&mut scene, Finish::Worn, 0.0, 3, true)
        .expect("pine floorboards");
    let brass_new = cache
        .material(&mut scene, "brass", Finish::Polished, 0.0, 4)
        .expect("polished brass");
    let brass_worn = cache
        .material(&mut scene, "brass", Finish::Worn, 0.0, 4)
        .expect("worn brass");

    assert!(wool.maps.albedo.is_some());
    assert!(canvas.maps.albedo.is_some());
    assert!(pine_floor.maps.albedo.is_some());
    assert!(pine_floor.maps.triplanar);
    assert_ne!(brass_new.maps.albedo, brass_worn.maps.albedo);
    assert_eq!(cache.generations(), 5);
}

/// `catalog_specular_aa_roughness` scales Toksvig variance by `normal_strength`,
/// preserves exact roughness on flat normals, and handles non-finite inputs safely.
#[test]
fn catalog_specular_aa_roughness_scales_by_normal_strength() {
    let flat = catalog_specular_aa_roughness(0.25, 1.0, 1.0, Vec3::ZERO, Vec3::ZERO);
    assert!((flat - 0.25).abs() <= 1e-9);

    // Zero normal strength disables Toksvig variance while keeping geometric derivatives.
    let no_tok = catalog_specular_aa_roughness(0.20, 0.0, 0.75, Vec3::ZERO, Vec3::ZERO);
    assert!((no_tok - 0.20).abs() <= 1e-9);
    let geo_only =
        catalog_specular_aa_roughness(0.20, 0.0, 0.75, Vec3::new(0.3, 0.0, 0.0), Vec3::ZERO);
    assert!(geo_only > 0.20);

    // Increasing normal strength monotonically widens roughness for shortened normals.
    let half = catalog_specular_aa_roughness(0.20, 0.5, 0.80, Vec3::ZERO, Vec3::ZERO);
    let full = catalog_specular_aa_roughness(0.20, 1.0, 0.80, Vec3::ZERO, Vec3::ZERO);
    assert!(no_tok < half && half < full && full <= 1.0);
    let direct = crate::brdf::specular_aa_roughness(0.20, 0.80, Vec3::ZERO, Vec3::ZERO);
    assert!((full - direct).abs() <= 1e-12);

    // Non-finite inputs fall back safely without NaN.
    let nan_strength = catalog_specular_aa_roughness(0.25, f64::NAN, 0.80, Vec3::ZERO, Vec3::ZERO);
    assert!((nan_strength - 0.25).abs() <= 1e-9);
    let nan_len = catalog_specular_aa_roughness(0.25, 1.0, f64::NAN, Vec3::ZERO, Vec3::ZERO);
    assert!((nan_len - 0.25).abs() <= 1e-9);
}
