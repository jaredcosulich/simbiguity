//! "Looks-like-CG" plausibility checks: detects unlit non-emissive surfaces,
//! flat constant-ambient shading fallbacks, and obvious texture repetition.

use simbiguity_reference::{texture_repetition_score, GBuffer, RgbImage};
use simbiguity_render::scene::{Scene, Shading};

/// Threshold above which non-emissive unlit surface coverage flags a scene.
pub const UNLIT_FLAG_THRESHOLD: f64 = 0.05;
/// Threshold above which unmodulated constant-ambient coverage flags a scene.
pub const CONSTANT_AMBIENT_FLAG_THRESHOLD: f64 = 0.25;
/// Threshold above which spatial autocorrelation flags visible texture tiling.
pub const TEXTURE_REPETITION_FLAG_THRESHOLD: f64 = 0.65;

/// Aggregated "looks-like-CG" plausibility findings for one rendered frame.
#[derive(Debug, Clone, PartialEq)]
pub struct CgPlausibility {
    /// Share of covered pixels hitting non-emissive `Shading::Unlit` surfaces.
    pub unlit_fraction: f64,
    /// Share of covered lit pixels shaded by unmodulated constant ambient only.
    pub constant_ambient_fraction: f64,
    /// Peak off-origin spatial autocorrelation (`[0, 1]`) indicating tiling.
    pub texture_repetition: f64,
    /// Human-readable CG artifact flags triggered above threshold.
    pub flags: Vec<String>,
}

/// Share of covered (non-sky) pixels hitting a non-emissive `Shading::Unlit`
/// surface (excluding intentional emissive bulbs/flames with `emissive > 0`).
pub fn unlit_surface_fraction(scene: &Scene, gbuffer: &GBuffer) -> f64 {
    let mut covered = 0usize;
    let mut unlit = 0usize;
    for px in &gbuffer.pixels {
        let Some(node_idx) = px.node else {
            continue;
        };
        let Some(node) = scene.nodes.get(node_idx) else {
            continue;
        };
        if node.material.shading == Shading::Glow {
            continue;
        }
        covered += 1;
        if node.material.shading == Shading::Unlit && node.material.emissive <= 0.0 {
            unlit += 1;
        }
    }
    if covered == 0 {
        0.0
    } else {
        unlit as f64 / covered as f64
    }
}

/// Share of covered lit pixels that rely on a flat constant-ambient term with
/// no spatial GI modulation (no baked lightmap, no GI probes, no sky IBL, and
/// no screen-space AO) while `scene.ambient_lux > 0`.
pub fn constant_ambient_fraction(scene: &Scene, gbuffer: &GBuffer) -> f64 {
    if scene.ambient_lux <= 0.0 {
        return 0.0;
    }
    let has_scene_gi = scene.probes.is_some() || scene.sky_ibl.is_some() || scene.screen_gi.ao;
    let mut lit_covered = 0usize;
    let mut flat_ambient = 0usize;
    for px in &gbuffer.pixels {
        let Some(node_idx) = px.node else {
            continue;
        };
        let Some(node) = scene.nodes.get(node_idx) else {
            continue;
        };
        if node.material.shading == Shading::Unlit || node.material.shading == Shading::Glow {
            continue;
        }
        lit_covered += 1;
        let has_baked = node.baked_lightmap && scene.baked_light.is_some();
        let has_lights = !scene.lights.is_empty();
        if !has_baked && (!has_scene_gi || !has_lights) {
            flat_ambient += 1;
        }
    }
    if lit_covered == 0 {
        0.0
    } else {
        flat_ambient as f64 / lit_covered as f64
    }
}

/// Runs all "looks-like-CG" plausibility checks on `(scene, gbuffer, image)`.
pub fn evaluate_cg_plausibility(
    scene: &Scene,
    gbuffer: &GBuffer,
    image: &RgbImage,
) -> CgPlausibility {
    let unlit_fraction = unlit_surface_fraction(scene, gbuffer);
    let constant_ambient_fraction = constant_ambient_fraction(scene, gbuffer);
    let texture_repetition = texture_repetition_score(image);

    let mut flags = Vec::new();
    if unlit_fraction > UNLIT_FLAG_THRESHOLD {
        flags.push(format!("unlit({:.0}%)", unlit_fraction * 100.0));
    }
    if constant_ambient_fraction > CONSTANT_AMBIENT_FLAG_THRESHOLD {
        flags.push(format!(
            "constant-ambient({:.0}%)",
            constant_ambient_fraction * 100.0
        ));
    }
    if texture_repetition > TEXTURE_REPETITION_FLAG_THRESHOLD {
        flags.push(format!("tiling({:.2})", texture_repetition));
    }

    CgPlausibility {
        unlit_fraction,
        constant_ambient_fraction,
        texture_repetition,
        flags,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::{Mat4, Vec3};
    use simbiguity_reference::GBufferPixel;
    use simbiguity_render::scene::{LightSource, Material};
    use simbiguity_render::{Look, Mesh};

    /// `unlit_surface_fraction` counts non-emissive unlit pixels while ignoring
    /// emissive light bulbs, lit PBR nodes, and sky pixels.
    #[test]
    fn unlit_surface_fraction_ignores_emissives_and_flags_flat_unlit() {
        let mut scene = Scene::new();
        let cube = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        scene.add_node(cube, Mat4::IDENTITY, Material::pbr([0.5; 3], 0.5, 0.0));
        scene.add_node(cube, Mat4::IDENTITY, Material::unlit([0.8; 3]));
        let mut bulb = Material::unlit([1.0; 3]);
        bulb.emissive = 12.0;
        scene.add_node(cube, Mat4::IDENTITY, bulb);

        let px = |node: Option<usize>| GBufferPixel {
            depth: if node.is_some() { 1.0 } else { f64::INFINITY },
            normal: Vec3::Y,
            node,
        };
        let gbuf = GBuffer {
            width: 4,
            height: 1,
            pixels: vec![px(Some(0)), px(Some(1)), px(Some(2)), px(None)],
        };
        assert!((unlit_surface_fraction(&scene, &gbuf) - (1.0 / 3.0)).abs() < 1e-12);
    }

    /// `constant_ambient_fraction` and `evaluate_cg_plausibility` distinguish a
    /// realistic lit scene from an unmodulated constant-ambient tiling frame.
    #[test]
    fn constant_ambient_and_evaluate_cg_plausibility_flag_cg_artifacts() {
        let mut flat_scene = Scene::new();
        let cube = flat_scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        flat_scene.add_node(cube, Mat4::IDENTITY, Material::pbr([0.5; 3], 0.5, 0.0));
        flat_scene.add_node(cube, Mat4::IDENTITY, Material::unlit([0.5; 3]));
        flat_scene.ambient_lux = 500.0;
        flat_scene.screen_gi.ao = false;

        let px = |node: usize| GBufferPixel {
            depth: 1.0,
            normal: Vec3::Y,
            node: Some(node),
        };
        let gbuf = GBuffer {
            width: 2,
            height: 1,
            pixels: vec![px(0), px(1)],
        };
        assert!((constant_ambient_fraction(&flat_scene, &gbuf) - 1.0).abs() < 1e-12);

        // Periodic tiled stripe image triggers texture-repetition flag too.
        let mut tiled = RgbImage::solid(64, 64, [0.2; 3]);
        for y in 0..64usize {
            for x in 0..64usize {
                let v = if ((x % 16) < 8) ^ ((y % 16) < 8) {
                    0.85
                } else {
                    0.15
                };
                tiled.pixels[y * 64 + x] = [v, v, v];
            }
        }
        let cg = evaluate_cg_plausibility(&flat_scene, &gbuf, &tiled);
        assert!(cg.unlit_fraction > 0.4);
        assert!(cg.constant_ambient_fraction > 0.9);
        assert!(cg.texture_repetition > 0.65);
        assert_eq!(cg.flags.len(), 3);

        // Realistic lit scene with Look::realistic() and smooth non-repeating image has zero flags.
        let mut good_scene = Scene::new();
        let m = good_scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        good_scene.add_node(m, Mat4::IDENTITY, Material::pbr([0.5; 3], 0.5, 0.0));
        good_scene.lights.push(LightSource::Sun {
            direction: Vec3::Y,
            lux: 10_000.0,
            color: [1.0; 3],
        });
        Look::realistic().apply_to_scene(&mut good_scene);
        let good_gbuf = GBuffer {
            width: 1,
            height: 1,
            pixels: vec![px(0)],
        };
        assert_eq!(constant_ambient_fraction(&good_scene, &good_gbuf), 0.0);
        let good_cg =
            evaluate_cg_plausibility(&good_scene, &good_gbuf, &RgbImage::solid(32, 32, [0.4; 3]));
        assert!(good_cg.flags.is_empty());
    }
}
