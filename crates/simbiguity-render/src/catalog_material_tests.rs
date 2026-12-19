use super::*;
use crate::scene::{Material, Scene};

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

/// Acceptance value: default procedural catalog texture size is at least 1024×1024,
/// while progressive preview size stays lightweight at 64×64 for immediate first frames.
#[test]
fn catalog_default_texture_size() {
    let default_size = core::hint::black_box(DEFAULT_TEXTURE_SIZE);
    assert!(
        default_size >= 1024,
        "DEFAULT_TEXTURE_SIZE must be >= 1024, got {default_size}"
    );
    let default_cache = MaterialCache::default();
    assert!(
        default_cache.texture_size() >= 1024,
        "MaterialCache::default().texture_size() must be >= 1024, got {}",
        default_cache.texture_size()
    );
    assert_eq!(PREVIEW_TEXTURE_SIZE, 64);
}

/// `scanned_set_for` maps plaster, floorboards, fabric, brass and stone catalog
/// ids to their shipped CC0 sets with physical tile spans and anti-tiling modes,
/// while procedural-only woods and glass return `None`.
#[test]
fn scanned_set_for_resolves_flagship_materials_and_none_for_procedural() {
    let plaster = scanned_set_for("lime-plaster").expect("plaster scanned set");
    assert_eq!(plaster.id, "plaster");
    assert_eq!(plaster.stochastic, 1);
    assert!(plaster.detail_strength > 0.0 && plaster.macro_variation > 0.0);

    let floor = scanned_set_for("floorboards").expect("wood-floor scanned set");
    assert_eq!(floor.id, "wood-floor");
    assert_eq!(floor.stochastic, 2);

    let fabric = scanned_set_for("linen").expect("fabric scanned set");
    assert_eq!(fabric.id, "fabric");
    assert!((fabric.tile_metres - 0.25).abs() < 1e-9);

    let brass = scanned_set_for("brass").expect("brass scanned set");
    assert_eq!(brass.id, "brass");
    assert_eq!(brass.stochastic, 0);

    let stone = scanned_set_for("slate").expect("stone scanned set");
    assert_eq!(stone.id, "stone");
    assert_eq!(stone.stochastic, 1);

    assert!(scanned_set_for("oak").is_none());
    assert!(scanned_set_for("walnut").is_none());
    assert!(scanned_set_for("pine").is_none());
    assert!(scanned_set_for("glass").is_none());
}

/// `MaterialCache::progressive` bakes lightweight preview textures synchronously,
/// enables packed surface maps, records scanned and procedural `TextureBinding`s,
/// and serialises them into compact JSON via `format_texture_bindings_json`.
#[test]
fn progressive_cache_bakes_preview_and_serialises_texture_bindings() {
    // Round-trip every TextureRecipe code and key_name.
    for code in 0..=17u32 {
        let rec = TextureRecipe::from_code(code).expect("valid recipe code");
        assert_eq!(rec.code(), code);
        assert!(!rec.key_name().is_empty());
    }
    assert_eq!(TextureRecipe::from_code(999), None);

    let mut scene = Scene::new();
    let mut cache = MaterialCache::progressive().with_initial_size(16);
    assert_eq!(cache.texture_size(), DEFAULT_TEXTURE_SIZE);

    let plaster = cache
        .material_triplanar(&mut scene, "lime-plaster", Finish::Raw, 0.0, 1)
        .expect("progressive plaster");
    let oak = cache
        .material(&mut scene, "oak", Finish::Raw, 0.0, 2)
        .expect("progressive oak");
    let pine_floor = cache
        .pine_floorboards(&mut scene, Finish::Worn, 0.0, 3, true)
        .expect("progressive pine floorboards");

    assert!(plaster.maps.packed_surface);
    assert!(plaster.has_surface_detail());
    assert_eq!(plaster.maps.stochastic, 1);
    assert!(oak.maps.packed_surface);
    assert_eq!(oak.maps.stochastic, 0);
    assert_eq!(pine_floor.maps.stochastic, 2);

    // Every initial texture is baked at 16x16 preview size while targetSize stays 1024.
    assert_eq!(scene.texture_bindings.len(), 3);
    assert_eq!(scene.texture_bindings[0].initial_size, 16);
    assert_eq!(scene.texture_bindings[0].target_size, DEFAULT_TEXTURE_SIZE);
    assert_eq!(
        scene.texture_bindings[0].source,
        MaterialSource::Scanned("plaster")
    );
    assert_eq!(
        scene.texture_bindings[1].source,
        MaterialSource::Procedural(TextureRecipe::Oak)
    );
    assert_eq!(
        scene.texture_bindings[2].source,
        MaterialSource::Scanned("wood-floor")
    );

    let json = format_texture_bindings_json(&scene.texture_bindings);
    assert!(json.starts_with('[') && json.ends_with(']'));
    assert!(json.contains("\"scanned\":\"plaster\""));
    assert!(json.contains("\"scanned\":null"));
    assert!(json.contains("\"targetSize\":1024"));
    assert!(json.contains("\"tileMetres\":2.000"));

    // Builder flags disable scanned sets and packed surface cleanly when requested.
    let mut plain_scene = Scene::new();
    let mut plain_cache = MaterialCache::new(16)
        .with_prefer_scanned(false)
        .with_packed_surface(false);
    let plain = plain_cache
        .material(&mut plain_scene, "lime-plaster", Finish::Raw, 0.0, 1)
        .expect("plain plaster");
    assert!(!plain.maps.packed_surface);
    assert!(plain_scene.texture_bindings.is_empty());
}

/// `pack_material_maps` packs sRGB albedo + linear height into slot 0,
/// `(Nx, Ny, Roughness, AO)` into slot 1, and extracts a tile-wrapped high-pass
/// detail texture into slot 2.
#[test]
fn pack_material_maps_packs_height_surface_and_highpass_detail() {
    let maps = TextureRecipe::Plaster.bake(7, 16).expect("bake plaster");
    let (alb, surf, det) = pack_material_maps(&maps, 8);
    assert_eq!((alb.width, alb.height, alb.srgb), (16, 16, true));
    assert_eq!((surf.width, surf.height, surf.srgb), (16, 16, false));
    assert_eq!((det.width, det.height, det.srgb), (8, 8, false));

    // Verify exact channel mapping on pixel 0.
    assert_eq!(alb.pixels[0], maps.albedo.pixels[0]);
    assert_eq!(alb.pixels[3], maps.height.pixels[0]);
    assert_eq!(surf.pixels[0], maps.normal.pixels[0]);
    assert_eq!(surf.pixels[1], maps.normal.pixels[1]);
    assert_eq!(surf.pixels[2], maps.metal_rough.pixels[1]);
    assert_eq!(surf.pixels[3], maps.metal_rough.pixels[0]);
    // Detail AO stays within micro-cavity floor [180, 255].
    assert!(det.pixels.chunks_exact(4).all(|p| p[3] >= 180));
}

/// `Material::with_surface_detail`, `has_surface_detail`, and
/// `set_scene_surface_detail` clamp inputs and cleanly disable/restore per-node
/// detail, macro variation, and stochastic anti-tiling across a scene.
#[test]
fn material_surface_detail_and_scene_toggle_round_trip() {
    let mat =
        Material::pbr([0.5, 0.5, 0.5], 0.6, 0.0).with_surface_detail(true, 6.0, 0.55, 0.14, 2);
    assert!(mat.has_surface_detail());
    assert!(mat.maps.packed_surface);
    assert!((mat.maps.detail_scale - 6.0).abs() < 1e-6);
    assert!((mat.maps.detail_strength - 0.55).abs() < 1e-6);
    assert!((mat.maps.macro_variation - 0.14).abs() < 1e-6);
    assert_eq!(mat.maps.stochastic, 2);

    // Non-finite and out-of-range inputs clamp safely.
    let clamped =
        Material::pbr([0.5, 0.5, 0.5], 0.6, 0.0).with_surface_detail(false, f32::NAN, 5.0, 2.0, 9);
    assert_eq!(clamped.maps.detail_scale, 0.0);
    assert_eq!(clamped.maps.detail_strength, 1.0);
    assert_eq!(clamped.maps.macro_variation, 0.5);
    assert_eq!(clamped.maps.stochastic, 2);

    let mut scene = Scene::new();
    let mesh = scene.add_mesh(crate::Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    scene.add_node(mesh, simbiguity_math::Mat4::IDENTITY, mat);
    let mut saved = alloc::vec::Vec::new();

    // Disable zeroes detail/macro/stochastic and captures original values once.
    set_scene_surface_detail(&mut scene.nodes, &mut saved, false);
    assert_eq!(scene.nodes[0].material.maps.detail_strength, 0.0);
    assert_eq!(scene.nodes[0].material.maps.macro_variation, 0.0);
    assert_eq!(scene.nodes[0].material.maps.stochastic, 0);
    // Calling disable twice must not overwrite saved originals with zeroes.
    set_scene_surface_detail(&mut scene.nodes, &mut saved, false);
    set_scene_surface_detail(&mut scene.nodes, &mut saved, true);
    assert!((scene.nodes[0].material.maps.detail_strength - 0.55).abs() < 1e-6);
    assert!((scene.nodes[0].material.maps.macro_variation - 0.14).abs() < 1e-6);
    assert_eq!(scene.nodes[0].material.maps.stochastic, 2);
}
