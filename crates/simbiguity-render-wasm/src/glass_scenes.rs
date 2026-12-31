//! Optical transmission scenes for the materials demo: glass of water on a
//! striped tablecloth, thick hollow green bottle, frosted vs clear window
//! panes, dispersing crystal prism, and looking up from underwater (total
//! internal reflection).

use std::vec::Vec;

use simbiguity_geometry::TriMesh;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{Material, Mesh, MeshId, Scene};

use crate::metal_scenes::add_point_lamps;
pub(crate) use crate::spectroscope::{
    deviation_deg_from_sampler, measured_deviation_deg_from_rgb_inv_vp,
};
pub use crate::spectroscope::{
    glass_min_deviation_deg, measured_deviation_deg_from_rgb, spectroscope_camera,
    spectroscope_scene, BK7_CAUCHY_B, BK7_IOR_D, PRESET_SPECTROSCOPE, SF11_CAUCHY_B, SF11_IOR_D,
};
use crate::surface_weather_scenes::{
    add_at, add_block, add_boxes, add_cyl, add_placed, add_sphere, add_spot_light, add_unit_cube,
    cat_glass, cat_raw, cat_raw_tinted,
};

/// Preset `3`: glass of water on a striped tablecloth under a spotlight
/// (live sliders control IOR, roughness and tint; photo mode shows the caustic).
pub const PRESET_GLASS: u32 = 3;
/// Preset `4`: thick hollow green bottle, darker and greener at edges and base.
pub const PRESET_BOTTLE: u32 = 4;
/// Preset `5`: frosted vs clear window panes standing in front of bold stripes.
pub const PRESET_FROSTED: u32 = 5;
/// Preset `6`: lead-crystal triangular prism splitting white light into a
/// rainbow caustic on a pale table in photo mode.
pub const PRESET_PRISM: u32 = 6;
/// Preset `7`: camera submerged underwater looking up at Snell's window and
/// total internal reflection.
pub const PRESET_UNDERWATER: u32 = 7;

/// Default glass-of-water IOR (pure water at 589 nm).
pub const DEFAULT_GLASS_IOR: f64 = 1.333;
/// Default glass-of-water roughness (smooth water / clear glass).
pub const DEFAULT_GLASS_ROUGHNESS: f64 = 0.02;
/// Default glass-of-water absorption tint (`0` = pure clear, `1` = deep green).
pub const DEFAULT_GLASS_TINT: f64 = 0.15;

const STRIPE_CREAM: [f32; 3] = [0.88, 0.85, 0.78];
const STRIPE_RED: [f32; 3] = [0.68, 0.11, 0.11];
const STRIPE_NAVY: [f32; 3] = [0.10, 0.19, 0.42];
const WARM_SPOT: [f32; 3] = [1.0, 0.96, 0.88];

/// Adds alternating striped tablecloth planks on the table (`y = 0`) and on a
/// rising backdrop (`z = back_z`) so refraction bends high-contrast stripes in
/// both live WebGL2 and the reference path tracer.
#[inline(never)]
fn add_striped_tablecloth(s: &mut Scene, slab: MeshId, back_z: f64, accent: [f32; 3]) {
    let stripe_w = 0.12;
    let count = 29i32;
    let half = count / 2;
    let mats = [
        cat_raw_tinted("linen", 0.85, STRIPE_CREAM),
        cat_raw_tinted("linen", 0.85, accent),
    ];
    for i in -half..=half {
        let x = f64::from(i) * stripe_w;
        let mat = mats[i.rem_euclid(2) as usize];
        add_block(
            s,
            slab,
            Vec3::new(x, -0.01, 0.25),
            Vec3::new(stripe_w, 0.02, 2.6),
            mat,
        );
        add_block(
            s,
            slab,
            Vec3::new(x, 0.70, back_z),
            Vec3::new(stripe_w, 1.50, 0.03),
            mat,
        );
    }
}

/// Converts the UI tint slider (`0..=1`) into glTF `KHR_materials_volume`
/// attenuation colour at 0.15 m: `0` is pure clear water, `1` is deep green tea/bottle.
pub fn tint_attenuation_color(tint: f64) -> [f32; 3] {
    let t = tint.clamp(0.0, 1.0) as f32;
    [
        0.97 * (1.0 - t) + 0.12 * t,
        0.99 * (1.0 - t) + 0.62 * t,
        0.99 * (1.0 - t) + 0.16 * t,
    ]
}

/// Glass of water on a red-and-cream striped tablecloth under a bright
/// overhead spotlight. Interactive sliders vary `ior`, `roughness`, and `tint`.
#[inline(never)]
pub fn glass_of_water_scene(ior: f64, roughness: f64, tint: f64) -> Scene {
    let mut s = crate::surface_weather_scenes::scene_with(5.2, 45.0, [0.05, 0.055, 0.07, 1.0]);
    let slab = add_unit_cube(&mut s);
    let glass = add_cyl(&mut s, 0.21, 0.44, 48);
    let bulb = add_sphere(&mut s, 0.11, 12, 16);

    add_striped_tablecloth(&mut s, slab, -0.58, STRIPE_RED);

    let atten = tint_attenuation_color(tint);
    let mat = cat_glass(
        "water",
        roughness.clamp(0.0, 1.0) as f32,
        ior.clamp(1.0, 3.0) as f32,
        atten,
        0.15,
    );
    // Lift the cylinder 0.5 mm clear of the tabletop (`y = 0`) so rays exiting
    // the bottom cap in the path tracer hit the lit tablecloth instead of
    // stepping into the dark interior of the coplanar table slab.
    add_at(&mut s, glass, Vec3::new(0.0, 0.2205, 0.0), mat);

    let spot_pos = Vec3::new(0.38, 0.92, 0.22);
    let spot_dir = (Vec3::new(-0.08, 0.14, 0.0) - spot_pos)
        .normalize()
        .unwrap_or(-Vec3::Y);
    add_spot_light(&mut s, spot_pos, spot_dir, 1500.0, 22.0, 36.0, WARM_SPOT);
    add_at(
        &mut s,
        bulb,
        spot_pos,
        crate::surface_weather_scenes::unlit_glow(WARM_SPOT),
    );
    crate::surface_weather_scenes::apply_look(&mut s, 0.0);
    s
}

/// Builds a closed, thick-walled hollow glass bottle by revolving an outer and
/// inner profile around +Y. Rays through the hollow middle cross thin walls;
/// rays through the thick base and grazing edges travel through 5–10× more
/// glass so Beer–Lambert absorption deepens into rich emerald green.
pub fn hollow_bottle_mesh(segments: u32) -> Mesh {
    const PROFILE: &[[f32; 2]] = &[
        [0.0, 0.00],
        [0.165, 0.00],
        [0.175, 0.03],
        [0.175, 0.33],
        [0.155, 0.40],
        [0.085, 0.48],
        [0.062, 0.54],
        [0.062, 0.62],
        [0.044, 0.62],
        [0.044, 0.53],
        [0.140, 0.38],
        [0.156, 0.32],
        [0.156, 0.085],
        [0.0, 0.085],
    ];
    let mut pts = [[0.0; 2]; 14];
    for i in 0..14 {
        pts[i] = [f64::from(PROFILE[i][0]), f64::from(PROFILE[i][1])];
    }
    Mesh::from_trimesh(&TriMesh::lathe(&pts, segments.max(12)))
}

/// Thick green glass bottle on a striped tablecloth, showing Beer–Lambert
/// absorption darkening the thick edges and solid glass base.
#[inline(never)]
pub fn bottle_scene() -> Scene {
    let mut s = crate::surface_weather_scenes::scene_with(5.0, 50.0, [0.05, 0.055, 0.07, 1.0]);
    let slab = add_unit_cube(&mut s);
    let bottle = s.add_mesh(hollow_bottle_mesh(40));
    let bulb = add_sphere(&mut s, 0.045, 12, 16);

    add_striped_tablecloth(&mut s, slab, -0.58, STRIPE_NAVY);

    let mat = cat_glass("bottle-glass", 0.02, 1.52, [0.16, 0.72, 0.16], 0.04);
    s.add_node(bottle, Mat4::IDENTITY, mat);

    add_point_lamps(&mut s, bulb, &[([0.5, 1.25, 0.45], 1400.0, WARM_SPOT)]);
    s
}

/// Side-by-side clear window glass (`roughness = 0.02`) and frosted etched
/// glass (`roughness = 0.45`) panes standing in front of bold stripes.
#[inline(never)]
pub fn frosted_window_scene() -> Scene {
    let mut s = crate::surface_weather_scenes::scene_with(5.0, 50.0, [0.05, 0.055, 0.07, 1.0]);
    let slab = add_unit_cube(&mut s);
    let bulb = add_sphere(&mut s, 0.04, 12, 16);

    add_striped_tablecloth(&mut s, slab, -0.52, STRIPE_RED);

    // Thin dark-wood mullion frames around both panes.
    let frame_mat = cat_raw("walnut", 0.65);
    let clear_glass = cat_glass("glass", 0.02, 1.52, [0.92, 0.98, 0.94], 0.05);
    let frosted_glass = cat_glass("frosted-glass", 0.45, 1.52, [0.92, 0.98, 0.94], 0.05);
    const PANES: &[([f32; 3], [f32; 3], u8, u8)] = &[
        ([-0.31, 0.03, 0.0], [0.56, 0.04, 0.05], 0, 0),
        ([-0.31, 0.61, 0.0], [0.56, 0.04, 0.05], 0, 0),
        ([-0.57, 0.32, 0.0], [0.04, 0.62, 0.05], 0, 0),
        ([-0.05, 0.32, 0.0], [0.04, 0.62, 0.05], 0, 0),
        ([0.31, 0.03, 0.0], [0.56, 0.04, 0.05], 0, 0),
        ([0.31, 0.61, 0.0], [0.56, 0.04, 0.05], 0, 0),
        ([0.05, 0.32, 0.0], [0.04, 0.62, 0.05], 0, 0),
        ([0.57, 0.32, 0.0], [0.04, 0.62, 0.05], 0, 0),
        ([-0.31, 0.32, 0.0], [0.48, 0.54, 0.024], 0, 1),
        ([0.31, 0.32, 0.0], [0.48, 0.54, 0.024], 0, 2),
    ];
    add_placed(
        &mut s,
        &[slab],
        &[frame_mat, clear_glass, frosted_glass],
        Vec3::ZERO,
        PANES,
    );

    add_point_lamps(&mut s, bulb, &[([0.0, 1.35, 0.75], 1500.0, WARM_SPOT)]);
    s
}

/// Builds a closed, flat-shaded equilateral triangular prism resting on `y = 0`
/// with triangle cross-section in XY and length `depth` along Z.
pub fn triangular_prism_mesh(side: f64, depth: f64) -> Mesh {
    let half_s = side * 0.5;
    let h = side * 0.866_025_403_784_438_6;
    let half_d = depth * 0.5;

    // Cross-section vertices in XY (CCW when seen from +Z): front (+Z) then back (-Z).
    let pts = [
        Vec3::new(-half_s, 0.0, half_d),
        Vec3::new(half_s, 0.0, half_d),
        Vec3::new(0.0, h, half_d),
        Vec3::new(-half_s, 0.0, -half_d),
        Vec3::new(half_s, 0.0, -half_d),
        Vec3::new(0.0, h, -half_d),
    ];
    // 2 triangular caps + 3 quads (6 tris): front, back, bottom, right, left.
    const TRIS: &[[u8; 3]] = &[
        [0, 1, 2],
        [4, 3, 5],
        [3, 4, 1],
        [3, 1, 0],
        [1, 4, 5],
        [1, 5, 2],
        [2, 5, 3],
        [2, 3, 0],
    ];
    let mut vertices = Vec::with_capacity(TRIS.len() * 18);
    let mut indices = Vec::with_capacity(TRIS.len() * 3);
    for &[i0, i1, i2] in TRIS {
        let (p0, p1, p2) = (pts[i0 as usize], pts[i1 as usize], pts[i2 as usize]);
        let n = (p1 - p0).cross(p2 - p0).normalize().unwrap_or(Vec3::Y);
        let base = (vertices.len() / 6) as u32;
        for p in [p0, p1, p2] {
            vertices.extend_from_slice(&[
                p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Lead-crystal triangular prism on a pale matte table under a collimated white
/// beam: photo mode splits white light via Cauchy dispersion into a rainbow
/// spectrum through the crystal and a dispersed caustic on the table.
#[inline(never)]
pub fn prism_scene() -> Scene {
    let mut s = crate::surface_weather_scenes::scene_with(5.4, 22.0, [0.025, 0.028, 0.036, 1.0]);
    let slab = add_unit_cube(&mut s);
    let prism = s.add_mesh(triangular_prism_mesh(0.38, 0.48));
    let bulb = add_sphere(&mut s, 0.18, 12, 16);

    // Pale matte table, dark matte backdrop, white slit bar, and crystal prism.
    let table_mat = cat_raw("lime-plaster", 0.92);
    let wall_mat = cat_raw_tinted("slate", 0.9, [0.65, 0.68, 0.78]);
    let slit_mat = Material::unlit([1.0, 1.0, 1.0]);
    let mut crystal = cat_raw("sf11", 0.01);
    crystal.transmission = 1.0;
    const PRISM_NODES: &[([f32; 3], [f32; 3], u8, u8)] = &[
        ([0.0, -0.01, 0.1], [4.0, 0.02, 3.0], 0, 0),
        ([0.0, 1.0, -0.9], [4.0, 2.2, 0.04], 0, 1),
        ([-0.08, 0.34, -0.84], [0.09, 0.68, 0.02], 0, 2),
        ([-0.04, 0.0005, 0.0], [1.0, 1.0, 1.0], 1, 3),
    ];
    add_placed(
        &mut s,
        &[slab, prism],
        &[table_mat, wall_mat, slit_mat, crystal],
        Vec3::ZERO,
        PRISM_NODES,
    );

    // Large, bright omnidirectional white sphere light positioned close to the
    // upper-left face of the prism (just outside the camera frame) so refracted
    // rays from the table subtend a large solid angle and converge smoothly into
    // a visible rainbow caustic on the right side of the table.
    add_point_lamps(&mut s, bulb, &[([-0.78, 0.56, 0.0], 4200.0, [1.0; 3])]);
    s
}

/// Looking up from under the water surface: inside the 48.6° critical angle
/// (Snell's window) the bright sky and overhead stripes are visible; outside
/// it total internal reflection mirrors the sunlit underwater pool floor.
#[inline(never)]
pub fn underwater_scene() -> Scene {
    let mut s = crate::surface_weather_scenes::scene_with(5.0, 65.0, [0.42, 0.72, 0.96, 1.0]);
    let slab = add_unit_cube(&mut s);
    let bulb = add_sphere(&mut s, 0.18, 12, 16);

    // Sunlit tiled pool floor below the camera (y = -1.45), visible in TIR.
    let tile_a = cat_raw_tinted("porcelain", 0.55, [0.15, 0.62, 0.76]);
    let tile_b = cat_raw_tinted("porcelain", 0.55, [0.96, 1.0, 1.0]);
    for ix in -4i32..=4 {
        for iz in -4i32..=4 {
            let m = if (ix + iz).rem_euclid(2) == 0 {
                tile_a
            } else {
                tile_b
            };
            add_block(
                &mut s,
                slab,
                Vec3::new(f64::from(ix) * 0.55, -1.45, f64::from(iz) * 0.55),
                Vec3::new(0.53, 0.04, 0.53),
                m,
            );
        }
    }

    // Overhead pergola beams in the air above the water (visible inside Snell's window).
    let beam_mat = cat_raw_tinted("oak", 0.75, [1.2, 0.95, 0.75]);
    for ix in -3..=3 {
        add_block(
            &mut s,
            slab,
            Vec3::new(f64::from(ix) * 0.42, 0.95, -0.3),
            Vec3::new(0.12, 0.08, 3.2),
            beam_mat,
        );
    }

    // Bright overhead sky dome panel above the beams + closed water volume
    // enclosing the camera (`y in [-1.42, 0.0]`) for exact TIR beyond 48.61°.
    let sky_panel = Material::unlit([0.55, 0.82, 1.0]);
    let water = cat_glass("water", 0.02, 1.333, [0.65, 0.93, 0.96], 1.0);
    const ENV: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.0, 2.2, -0.3], [10.0, 0.05, 10.0], 0),
        ([0.0, -0.71, 0.0], [5.2, 1.42, 5.2], 1),
    ];
    add_boxes(&mut s, slab, &[sky_panel, water], ENV);

    add_point_lamps(
        &mut s,
        bulb,
        &[([0.35, 1.85, -0.45], 9000.0, [1.0, 0.98, 0.92])],
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tint slider maps 0 to near-clear water and 1 to saturated green, clamping out-of-range inputs.
    #[test]
    fn tint_attenuation_color_clamps_and_interpolates() {
        let clear = tint_attenuation_color(0.0);
        let deep = tint_attenuation_color(1.0);
        assert!(clear[0] > 0.95 && clear[1] > 0.95 && clear[2] > 0.95);
        assert!(deep[1] > deep[0] * 3.0 && deep[1] > deep[2] * 3.0);
        assert_eq!(tint_attenuation_color(-1.0), clear);
        assert_eq!(tint_attenuation_color(2.0), deep);
    }

    /// Procedural bottle and triangular prism meshes have valid triangle indices
    /// and non-empty vertex buffers.
    #[test]
    fn procedural_glass_meshes_are_well_formed() {
        let bottle = hollow_bottle_mesh(24);
        assert!(bottle.vertex_count() > 100);
        assert_eq!(bottle.indices.len() % 3, 0);
        assert!(bottle
            .indices
            .iter()
            .all(|&i| (i as usize) < bottle.vertex_count()));

        let prism = triangular_prism_mesh(0.4, 0.5);
        assert_eq!(prism.indices.len(), 8 * 3); // 2 caps + 3 quads (6 tris)
        assert!(prism
            .indices
            .iter()
            .all(|&i| (i as usize) < prism.vertex_count()));
    }

    /// All five optical transmission scenes include at least one transmissive
    /// node with physical IOR and lighting configured.
    #[test]
    fn all_five_glass_scenes_contain_transmissive_materials() {
        let scenes = [
            glass_of_water_scene(
                DEFAULT_GLASS_IOR,
                DEFAULT_GLASS_ROUGHNESS,
                DEFAULT_GLASS_TINT,
            ),
            bottle_scene(),
            frosted_window_scene(),
            prism_scene(),
            underwater_scene(),
        ];
        for (idx, s) in scenes.iter().enumerate() {
            assert!(!s.lights.is_empty(), "scene {idx} missing lights");
            assert!(
                s.nodes.iter().any(|n| n.material.is_transmissive()),
                "scene {idx} missing transmissive node"
            );
        }
        // Prism carries positive dispersion; frosted scene has both clear and frosted panes.
        let prism = prism_scene();
        assert!(prism.nodes.iter().any(|n| n.material.dispersion > 0.0));
        let frosted = frosted_window_scene();
        let trans: Vec<f32> = frosted
            .nodes
            .iter()
            .filter(|n| n.material.is_transmissive())
            .map(|n| n.material.roughness)
            .collect();
        assert_eq!(trans.len(), 2);
        assert!(trans[0] < 0.05 && trans[1] >= 0.4);
    }

    /// Transmissive water materials use unit base colour `[1, 1, 1]` (never the
    /// dark opaque catalog `"water"` diffuse albedo) and the glass-of-water
    /// cylinder sits 0.5 mm clear above the `y = 0` tabletop.
    #[test]
    fn glass_of_water_uses_unit_transmissive_color_and_tabletop_clearance() {
        let scene = glass_of_water_scene(
            DEFAULT_GLASS_IOR,
            DEFAULT_GLASS_ROUGHNESS,
            DEFAULT_GLASS_TINT,
        );
        let glass_node = scene
            .nodes
            .iter()
            .find(|n| n.material.is_transmissive())
            .expect("glass_of_water_scene must have a transmissive water cylinder");
        assert_eq!(glass_node.material.color, [1.0, 1.0, 1.0]);
        assert_eq!(glass_node.material.transmission, 1.0);
        assert!((glass_node.material.ior - DEFAULT_GLASS_IOR as f32).abs() < 1e-6);

        // Node translation y = 0.2205 with cylinder height 0.44 leaves 0.5 mm clearance above y = 0.
        let center_y = glass_node.transform.m[13];
        assert!(
            (center_y - 0.2205).abs() < 1e-9,
            "expected cylinder centre y = 0.2205, got {center_y}"
        );
        assert!(center_y - 0.22 > 0.0);

        // Underwater water volume must also use unit base colour.
        let under = underwater_scene();
        let water_node = under
            .nodes
            .iter()
            .find(|n| n.material.is_transmissive())
            .expect("underwater_scene must have a transmissive water volume");
        assert_eq!(water_node.material.color, [1.0, 1.0, 1.0]);

        // Out-of-range slider values clamp cleanly.
        let clamped = glass_of_water_scene(9.0, -0.5, 2.0);
        let clamped_node = clamped
            .nodes
            .iter()
            .find(|n| n.material.is_transmissive())
            .expect("clamped scene transmissive node");
        assert_eq!(clamped_node.material.ior, 3.0);
        assert_eq!(clamped_node.material.roughness, 0.0);
        assert_eq!(
            clamped_node.material.attenuation_color,
            tint_attenuation_color(1.0)
        );
    }
}
