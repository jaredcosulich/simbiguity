//! Optical transmission scenes for the materials demo: glass of water on a
//! striped tablecloth, thick hollow green bottle, frosted vs clear window
//! panes, dispersing crystal prism, and looking up from underwater (total
//! internal reflection).

use std::vec::Vec;

use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::{
    catalog_material, Finish, LightSource, Look, Material, Mesh, MeshId, Scene,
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
fn add_striped_tablecloth(s: &mut Scene, slab: MeshId, back_z: f64, accent: [f32; 3]) {
    let place = |p: Vec3, size: Vec3| Mat4::translation(p) * Mat4::scale(size);
    let stripe_w = 0.12;
    let count = 29i32;
    let half = count / 2;
    for i in -half..=half {
        let x = f64::from(i) * stripe_w;
        let col = if i.rem_euclid(2) == 0 {
            STRIPE_CREAM
        } else {
            accent
        };
        let mat = catalog_material("linen", Finish::Raw, 0.0, 0)
            .with_tint(col)
            .with_roughness(0.85);
        // Table top strip.
        s.add_node(
            slab,
            place(Vec3::new(x, -0.01, 0.25), Vec3::new(stripe_w, 0.02, 2.6)),
            mat,
        );
        // Striped back backdrop behind the glass so vertical stripes bend visibly.
        s.add_node(
            slab,
            place(Vec3::new(x, 0.70, back_z), Vec3::new(stripe_w, 1.50, 0.03)),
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
pub fn glass_of_water_scene(ior: f64, roughness: f64, tint: f64) -> Scene {
    let mut s = Scene::new();
    s.ev100 = 5.2;
    s.ambient_lux = 45.0;
    s.clear = [0.05, 0.055, 0.07, 1.0];
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let glass = s.add_mesh(Mesh::cylinder(0.21, 0.44, 48));
    let bulb = s.add_mesh(Mesh::sphere(0.11, 12, 16));

    add_striped_tablecloth(&mut s, slab, -0.58, STRIPE_RED);

    let atten = tint_attenuation_color(tint);
    let mat = catalog_material("water", Finish::Raw, 0.0, 0)
        .with_roughness(roughness.clamp(0.0, 1.0) as f32)
        .with_transmission(1.0)
        .with_ior(ior.clamp(1.0, 3.0) as f32)
        .with_attenuation(atten, 0.15);
    s.add_node(glass, Mat4::translation(Vec3::new(0.0, 0.22, 0.0)), mat);

    let spot_pos = Vec3::new(0.38, 0.92, 0.22);
    let spot_dir = (Vec3::new(-0.08, 0.14, 0.0) - spot_pos)
        .normalize()
        .unwrap_or(-Vec3::Y);
    s.lights.push(LightSource::Spot {
        position: spot_pos,
        direction: spot_dir,
        lumens: 1500.0,
        inner: 22f64.to_radians(),
        outer: 36f64.to_radians(),
        range: f64::INFINITY,
        color: WARM_SPOT,
    });
    s.add_node(
        bulb,
        Mat4::translation(spot_pos),
        Material::unlit(WARM_SPOT).with_emissive(1.0),
    );
    Look::realistic().apply_to_scene(&mut s);
    s
}

/// Builds a closed, thick-walled hollow glass bottle by revolving an outer and
/// inner profile around +Y. Rays through the hollow middle cross thin walls;
/// rays through the thick base and grazing edges travel through 5–10× more
/// glass so Beer–Lambert absorption deepens into rich emerald green.
pub fn hollow_bottle_mesh(segments: u32) -> Mesh {
    // Closed (r, y) loop ordered so counter-clockwise winding faces outward
    // from the glass wall (outer profile bottom->top, lip, inner cavity top->bottom).
    const PROFILE: &[(f64, f64)] = &[
        (0.0001, 0.00), // outer base center
        (0.165, 0.00),  // outer base rim
        (0.175, 0.03),  // lower heel
        (0.175, 0.33),  // cylinder body
        (0.155, 0.40),  // lower shoulder
        (0.085, 0.48),  // upper shoulder
        (0.062, 0.54),  // neck
        (0.062, 0.62),  // lip outer
        (0.044, 0.62),  // lip inner
        (0.044, 0.53),  // inner neck
        (0.140, 0.38),  // inner shoulder
        (0.156, 0.32),  // inner cylinder wall (1.9 cm thin wall vs 15+ cm grazing rim)
        (0.156, 0.085), // thick solid punt/base (8.5 cm thick!)
        (0.0001, 0.085),
    ];
    let segs = segments.max(12) as usize;
    let rings = PROFILE.len();
    let mut vertices = Vec::with_capacity((segs + 1) * rings * 6);
    let mut indices = Vec::with_capacity(segs * (rings - 1) * 6);

    // Compute smooth profile normals in the (r, y) plane.
    let mut prof_n = Vec::with_capacity(rings);
    for j in 0..rings {
        let prev = PROFILE[j.saturating_sub(1)];
        let next = PROFILE[(j + 1).min(rings - 1)];
        let dr = next.0 - prev.0;
        let dy = next.1 - prev.1;
        // Outward normal for bottom->top outer wall (dr=0, dy>0) is (+1, 0).
        let (nr, ny) = (dy, -dr);
        let len = float::sqrt(nr * nr + ny * ny).max(1e-9);
        prof_n.push((nr / len, ny / len));
    }

    for j in 0..rings {
        let (r, y) = PROFILE[j];
        let (nr, ny) = prof_n[j];
        for i in 0..=segs {
            let theta = (i as f64) / (segs as f64) * core::f64::consts::TAU;
            let (s, c) = float::sin_cos(theta);
            let px = r * c;
            let pz = -r * s;
            let nx = nr * c;
            let nz = -nr * s;
            vertices.extend_from_slice(&[
                px as f32, y as f32, pz as f32, nx as f32, ny as f32, nz as f32,
            ]);
        }
    }

    let stride = (segs + 1) as u32;
    for j in 0..(rings - 1) as u32 {
        for i in 0..segs as u32 {
            let a = j * stride + i;
            let b = a + 1;
            let c = (j + 1) * stride + i;
            let d = c + 1;
            indices.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }

    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Thick green glass bottle on a striped tablecloth, showing Beer–Lambert
/// absorption darkening the thick edges and solid glass base.
pub fn bottle_scene() -> Scene {
    let mut s = Scene::new();
    s.ev100 = 5.0;
    s.ambient_lux = 50.0;
    s.clear = [0.05, 0.055, 0.07, 1.0];
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let bottle = s.add_mesh(hollow_bottle_mesh(40));
    let bulb = s.add_mesh(Mesh::sphere(0.045, 12, 16));

    add_striped_tablecloth(&mut s, slab, -0.58, STRIPE_NAVY);

    let mat = catalog_material("bottle-glass", Finish::Raw, 0.0, 0)
        .with_roughness(0.02)
        .with_transmission(1.0)
        .with_ior(1.52)
        .with_attenuation([0.16, 0.72, 0.16], 0.04);
    s.add_node(bottle, Mat4::IDENTITY, mat);

    let lamp = Vec3::new(0.5, 1.25, 0.45);
    s.lights.push(LightSource::Point {
        position: lamp,
        lumens: 1400.0,
        range: f64::INFINITY,
        color: WARM_SPOT,
    });
    s.add_node(
        bulb,
        Mat4::translation(lamp),
        Material::unlit(WARM_SPOT).with_emissive(1.0),
    );
    Look::realistic().apply_to_scene(&mut s);
    s
}

/// Side-by-side clear window glass (`roughness = 0.02`) and frosted etched
/// glass (`roughness = 0.45`) panes standing in front of bold stripes.
pub fn frosted_window_scene() -> Scene {
    let mut s = Scene::new();
    s.ev100 = 5.0;
    s.ambient_lux = 50.0;
    s.clear = [0.05, 0.055, 0.07, 1.0];
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let bulb = s.add_mesh(Mesh::sphere(0.04, 12, 16));
    let place = |p: Vec3, size: Vec3| Mat4::translation(p) * Mat4::scale(size);

    add_striped_tablecloth(&mut s, slab, -0.52, STRIPE_RED);

    // Thin dark-wood mullion frames around both panes.
    let frame_mat = catalog_material("walnut", Finish::Raw, 0.0, 0).with_roughness(0.65);
    for &cx in &[-0.31, 0.31] {
        // Bottom & top rails
        s.add_node(
            slab,
            place(Vec3::new(cx, 0.03, 0.0), Vec3::new(0.56, 0.04, 0.05)),
            frame_mat,
        );
        s.add_node(
            slab,
            place(Vec3::new(cx, 0.61, 0.0), Vec3::new(0.56, 0.04, 0.05)),
            frame_mat,
        );
        // Left & right stiles
        s.add_node(
            slab,
            place(Vec3::new(cx - 0.26, 0.32, 0.0), Vec3::new(0.04, 0.62, 0.05)),
            frame_mat,
        );
        s.add_node(
            slab,
            place(Vec3::new(cx + 0.26, 0.32, 0.0), Vec3::new(0.04, 0.62, 0.05)),
            frame_mat,
        );
    }

    let clear_glass = catalog_material("glass", Finish::Raw, 0.0, 0)
        .with_roughness(0.02)
        .with_transmission(1.0)
        .with_ior(1.52)
        .with_attenuation([0.92, 0.98, 0.94], 0.05);
    let frosted_glass = catalog_material("frosted-glass", Finish::Raw, 0.0, 0)
        .with_roughness(0.45)
        .with_transmission(1.0)
        .with_ior(1.52)
        .with_attenuation([0.92, 0.98, 0.94], 0.05);

    // Left: clear window pane; Right: frosted glass pane.
    s.add_node(
        slab,
        place(Vec3::new(-0.31, 0.32, 0.0), Vec3::new(0.48, 0.54, 0.024)),
        clear_glass,
    );
    s.add_node(
        slab,
        place(Vec3::new(0.31, 0.32, 0.0), Vec3::new(0.48, 0.54, 0.024)),
        frosted_glass,
    );

    let lamp = Vec3::new(0.0, 1.35, 0.75);
    s.lights.push(LightSource::Point {
        position: lamp,
        lumens: 1500.0,
        range: f64::INFINITY,
        color: WARM_SPOT,
    });
    s.add_node(
        bulb,
        Mat4::translation(lamp),
        Material::unlit(WARM_SPOT).with_emissive(1.0),
    );
    Look::realistic().apply_to_scene(&mut s);
    s
}

/// Builds a closed, flat-shaded equilateral triangular prism resting on `y = 0`
/// with triangle cross-section in XY and length `depth` along Z.
pub fn triangular_prism_mesh(side: f64, depth: f64) -> Mesh {
    let half_s = side * 0.5;
    let h = side * 0.866_025_403_784_438_6;
    let half_d = depth * 0.5;

    // Cross-section vertices in XY (CCW when seen from +Z).
    let a = Vec3::new(-half_s, 0.0, 0.0);
    let b = Vec3::new(half_s, 0.0, 0.0);
    let c = Vec3::new(0.0, h, 0.0);

    let zf = Vec3::new(0.0, 0.0, half_d);
    let zb = Vec3::new(0.0, 0.0, -half_d);
    let (af, bf, cf) = (a + zf, b + zf, c + zf);
    let (ab, bb, cb) = (a + zb, b + zb, c + zb);

    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut push_tri = |p0: Vec3, p1: Vec3, p2: Vec3| {
        let n = (p1 - p0).cross(p2 - p0).normalize().unwrap_or(Vec3::Y);
        let base = (vertices.len() / 6) as u32;
        for p in [p0, p1, p2] {
            vertices.extend_from_slice(&[
                p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    };
    // Front (+Z) and back (-Z) triangular caps.
    push_tri(af, bf, cf);
    push_tri(bb, ab, cb);
    let mut push_quad = |p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3| {
        push_tri(p0, p1, p2);
        push_tri(p0, p2, p3);
    };
    // Bottom face (y = 0, outward normal -Y).
    push_quad(ab, bb, bf, af);
    // Right slanted face (b->c, outward normal +X/+Y).
    push_quad(bf, bb, cb, cf);
    // Left slanted face (c->a, outward normal -X/+Y).
    push_quad(cf, cb, ab, af);

    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Lead-crystal triangular prism on a pale matte table under a collimated white
/// beam: photo mode splits white light via Cauchy dispersion into a rainbow
/// spectrum through the crystal and a dispersed caustic on the table.
pub fn prism_scene() -> Scene {
    let mut s = Scene::new();
    s.ev100 = 5.4;
    s.ambient_lux = 22.0;
    s.clear = [0.025, 0.028, 0.036, 1.0];
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let prism = s.add_mesh(triangular_prism_mesh(0.38, 0.48));
    let bulb = s.add_mesh(Mesh::sphere(0.18, 12, 16));
    let place = |p: Vec3, size: Vec3| Mat4::translation(p) * Mat4::scale(size);

    // Pale matte table & dark matte backdrop so the dispersed spectrum stands out.
    let table_mat = catalog_material("porcelain", Finish::Raw, 0.0, 0).with_roughness(0.92);
    s.add_node(
        slab,
        place(Vec3::new(0.0, -0.01, 0.1), Vec3::new(4.0, 0.02, 3.0)),
        table_mat,
    );
    let wall_mat = catalog_material("slate", Finish::Raw, 0.0, 0)
        .with_tint([0.65, 0.68, 0.78])
        .with_roughness(0.9);
    s.add_node(
        slab,
        place(Vec3::new(0.0, 1.0, -0.9), Vec3::new(4.0, 2.2, 0.04)),
        wall_mat,
    );
    // Bright white vertical slit bar on the backdrop behind the prism so
    // looking through the dispersing crystal splits white into a crisp rainbow
    // in both live WebGL2 and photo mode.
    let slit_mat = Material::unlit([1.0, 1.0, 1.0]);
    s.add_node(
        slab,
        place(Vec3::new(-0.08, 0.34, -0.84), Vec3::new(0.09, 0.68, 0.02)),
        slit_mat,
    );

    // Lead crystal prism with strong Cauchy dispersion (B = 0.065 um^2) so
    // photo mode separates red, yellow, green, cyan, blue and violet clearly.
    let crystal = catalog_material("crystal", Finish::Raw, 0.0, 0)
        .with_roughness(0.01)
        .with_transmission(1.0)
        .with_ior(1.65)
        .with_attenuation([0.99, 0.99, 0.99], 0.25)
        .with_dispersion(0.065);
    s.add_node(
        prism,
        Mat4::translation(Vec3::new(-0.04, 0.0, 0.0)),
        crystal,
    );

    // Large, bright omnidirectional white sphere light positioned close to the
    // upper-left face of the prism (just outside the camera frame) so refracted
    // rays from the table subtend a large solid angle and converge smoothly into
    // a visible rainbow caustic on the right side of the table.
    let lamp_pos = Vec3::new(-0.78, 0.56, 0.0);
    s.lights.push(LightSource::Point {
        position: lamp_pos,
        lumens: 4200.0,
        range: f64::INFINITY,
        color: [1.0, 1.0, 1.0],
    });
    s.add_node(
        bulb,
        Mat4::translation(lamp_pos),
        Material::unlit([1.0; 3]).with_emissive(1.0),
    );
    Look::realistic().apply_to_scene(&mut s);
    s
}

/// Looking up from under the water surface: inside the 48.6° critical angle
/// (Snell's window) the bright sky and overhead stripes are visible; outside
/// it total internal reflection mirrors the sunlit underwater pool floor.
pub fn underwater_scene() -> Scene {
    let mut s = Scene::new();
    s.ev100 = 5.0;
    s.ambient_lux = 65.0;
    s.clear = [0.42, 0.72, 0.96, 1.0];
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let bulb = s.add_mesh(Mesh::sphere(0.18, 12, 16));
    let place = |p: Vec3, size: Vec3| Mat4::translation(p) * Mat4::scale(size);

    // Sunlit tiled pool floor below the camera (y = -1.45), visible in TIR.
    let tile_a = catalog_material("porcelain", Finish::Raw, 0.0, 0)
        .with_tint([0.15, 0.62, 0.76])
        .with_roughness(0.55);
    let tile_b = catalog_material("porcelain", Finish::Raw, 0.0, 0)
        .with_tint([0.96, 1.0, 1.0])
        .with_roughness(0.55);
    for ix in -4i32..=4 {
        for iz in -4i32..=4 {
            let m = if (ix + iz).rem_euclid(2) == 0 {
                tile_a
            } else {
                tile_b
            };
            s.add_node(
                slab,
                place(
                    Vec3::new(f64::from(ix) * 0.55, -1.45, f64::from(iz) * 0.55),
                    Vec3::new(0.53, 0.04, 0.53),
                ),
                m,
            );
        }
    }

    // Overhead pergola beams in the air above the water (visible inside Snell's window).
    let beam_mat = catalog_material("oak", Finish::Raw, 0.0, 0)
        .with_tint([1.2, 0.95, 0.75])
        .with_roughness(0.75);
    for ix in -3..=3 {
        s.add_node(
            slab,
            place(
                Vec3::new(f64::from(ix) * 0.42, 0.95, -0.3),
                Vec3::new(0.12, 0.08, 3.2),
            ),
            beam_mat,
        );
    }

    // Bright overhead sky dome panel above the beams so Snell's window glows bright blue.
    let sky_panel = Material::unlit([0.55, 0.82, 1.0]);
    s.add_node(
        slab,
        place(Vec3::new(0.0, 2.2, -0.3), Vec3::new(10.0, 0.05, 10.0)),
        sky_panel,
    );

    // Closed water volume enclosing the camera (`y in [-1.42, 0.0]`). Because the
    // camera sits inside its AABB, the renderer culls front faces so the top
    // water surface renders from underneath with exact TIR beyond 48.61°.
    let water = catalog_material("water", Finish::Raw, 0.0, 0)
        .with_roughness(0.02)
        .with_transmission(1.0)
        .with_ior(1.333)
        .with_attenuation([0.65, 0.93, 0.96], 1.0);
    s.add_node(
        slab,
        place(Vec3::new(0.0, -0.71, 0.0), Vec3::new(5.2, 1.42, 5.2)),
        water,
    );

    let sun_pos = Vec3::new(0.35, 1.85, -0.45);
    s.lights.push(LightSource::Point {
        position: sun_pos,
        lumens: 9000.0,
        range: f64::INFINITY,
        color: [1.0, 0.98, 0.92],
    });
    s.add_node(
        bulb,
        Mat4::translation(sun_pos),
        Material::unlit([1.0, 0.98, 0.92]).with_emissive(1.0),
    );
    Look::realistic().apply_to_scene(&mut s);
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
}
