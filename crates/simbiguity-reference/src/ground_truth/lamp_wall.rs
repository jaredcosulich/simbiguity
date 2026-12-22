//! Lamp-next-to-wall physical validation benchmark comparing the CPU live
//! shader ([`render_live_linear`]) and the path tracer
//! ([`render_reference_with_seed`]) on the derived house linen drum luminaire.
//!
//! Places [`Luminaire::house_linen_drum`] (`r = 0.21 m`, `h = 0.22 m`, 800 lm
//! 2700 K incandescent bulb, `θ_c = 62.35°`, `L = 122.1 cd/m²`) 0.40 m in
//! front of a matte white wall and 1.20 m above a matte floor, then measures:
//!
//! 1. mean relative luminance error on the lit wall between live shading and
//!    the path-traced reference (`≤ 3%`);
//! 2. height of the direct-light cutoff edge on the wall below the bulb in
//!    both renderers (`0.40 / tan(62.35°) = 0.210 ± 0.02 m`);
//! 3. shade pixel luminance in `render_live_linear` against
//!    [`Luminaire::shade_luminance_cd_m2`] (`122.1 cd/m²`).

use alloc::vec::Vec;

use simbiguity_colour::cie::encode_srgb;
use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::brdf::exposure;
use simbiguity_render::tonemap::tonemap;
use simbiguity_render::{LightSource, Luminaire, Material, Mesh, OrbitCamera, Scene};

use crate::render::{render_live_linear, render_reference_with_seed};

/// Distance from the bulb centre to the matte white wall, metres.
pub const LAMP_WALL_DISTANCE_M: f64 = 0.40;
/// Height of the bulb centre above the matte floor, metres.
pub const LAMP_WALL_BULB_HEIGHT_M: f64 = 1.20;
/// Expected cutoff drop below the bulb on the wall: `0.40 / tan(62.354°) = 0.210 m`.
pub const LAMP_WALL_EXPECTED_CUTOFF_DROP_M: f64 = 0.210;

/// Summary report produced by [`evaluate_lamp_wall`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LampWallReport {
    /// Mean relative luminance error on the lit matte white wall between
    /// [`render_live_linear`] and [`render_reference_with_seed`].
    pub wall_mean_rel_err: f64,
    /// Measured cutoff-edge drop below the bulb on the wall in
    /// [`render_live_linear`], metres.
    pub live_cutoff_drop_m: f64,
    /// Measured cutoff-edge drop below the bulb on the wall in
    /// [`render_reference_with_seed`], metres.
    pub reference_cutoff_drop_m: f64,
    /// Mean physical luminance (cd/m²) of the drum shade pixels in
    /// [`render_live_linear`].
    pub shade_mean_luminance_cd_m2: f64,
    /// Analytical shade luminance from [`Luminaire::shade_luminance_cd_m2`], cd/m².
    pub expected_shade_luminance_cd_m2: f64,
}

/// Builds the deterministic lamp-next-to-wall [`Scene`] using
/// [`Luminaire::house_linen_drum`] 0.40 m in front of a matte white wall and
/// 1.20 m above a matte floor.
pub fn build_lamp_wall_scene() -> (Scene, Luminaire) {
    let mut scene = Scene::new();
    let ev100 = 3.0;
    scene.ev100 = ev100;
    scene.ambient_lux = 0.0;
    scene.clear = [0.0, 0.0, 0.0, 1.0];

    let lum = Luminaire::house_linen_drum();
    let ies_id = scene.add_ies_profile(lum.profile());
    let bulb_pos = Vec3::new(0.0, LAMP_WALL_BULB_HEIGHT_M, 0.0);

    // Matte white wall at z = -0.40 m facing +Z.
    let wall_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(4.0, 2.8, 0.04)));
    scene.add_node(
        wall_mesh,
        Mat4::translation(Vec3::new(0.0, 1.4, -LAMP_WALL_DISTANCE_M - 0.02)),
        Material::pbr([0.80, 0.80, 0.80], 1.0, 0.0),
    );

    // Matte floor at y = 0.0 m facing +Y (dark matte finish so multi-bounce
    // floor reflection stays a small perturbation on the wall benchmark).
    let floor_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(4.0, 0.04, 3.0)));
    scene.add_node(
        floor_mesh,
        Mat4::translation(Vec3::new(0.0, -0.02, 0.8)),
        Material::pbr([0.08, 0.08, 0.08], 1.0, 0.0),
    );

    // Real-luminance glowing drum shade matching Luminaire::house_linen_drum().
    let shade_mesh = scene.add_mesh(Mesh::drum_shade(0.21, 0.22, 24));
    let (shade_tint, shade_em) = lum.shade_emissive_pair(ev100);
    let shade_mat = Material::unlit([
        shade_tint[0] * shade_em,
        shade_tint[1] * shade_em,
        shade_tint[2] * shade_em,
    ])
    .with_emissive(1.0);
    scene.add_node(shade_mesh, Mat4::translation(bulb_pos), shade_mat);

    scene.lights.push(
        LightSource::sphere(bulb_pos, 0.05, lum.output_lumens(), 8.0, [1.0; 3])
            .with_ies(ies_id, -Vec3::Y),
    );
    scene.set_light_spectrum(0, &lum.light_spectrum());

    (scene, lum)
}

/// Deterministic front-facing camera showing both the glowing drum shade and
/// the lit matte white wall (including the cutoff edge 0.210 m below the bulb).
pub fn lamp_wall_camera() -> OrbitCamera {
    OrbitCamera {
        target: Vec3::new(0.0, 1.00, -LAMP_WALL_DISTANCE_M),
        distance: 2.30,
        yaw: 0.0,
        pitch: 0.0,
        fov_y: 45.0_f64.to_radians(),
        ..OrbitCamera::default()
    }
}

fn srgb_luma(rgb: [f64; 3]) -> f64 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

fn tone_encode_pixel(rad: [f64; 3], exp: f64) -> [f64; 3] {
    let mapped = tonemap([
        (rad[0] * exp).max(0.0),
        (rad[1] * exp).max(0.0),
        (rad[2] * exp).max(0.0),
    ]);
    [
        encode_srgb(mapped[0]),
        encode_srgb(mapped[1]),
        encode_srgb(mapped[2]),
    ]
}

/// Locates the steepest brightness drop (`-dL/dy`) along `(y_wall, luma)` rows
/// sorted by ascending `y_wall` (using parabolic refinement around the peak)
/// and returns the cutoff drop `LAMP_WALL_BULB_HEIGHT_M - y_edge` in metres.
fn measure_cutoff_drop(rows: &[(f64, f64)]) -> f64 {
    if rows.len() < 3 {
        return 0.0;
    }
    let mut grads: Vec<(f64, f64)> = Vec::with_capacity(rows.len() - 1);
    for i in 0..(rows.len() - 1) {
        let (y0, l0) = rows[i];
        let (y1, l1) = rows[i + 1];
        let dy = y1 - y0;
        if dy > 1e-6 {
            grads.push((0.5 * (y0 + y1), (l0 - l1) / dy));
        }
    }
    let mut best_i = 0usize;
    let mut best_g = f64::NEG_INFINITY;
    for (i, &(_, g)) in grads.iter().enumerate() {
        if g > best_g {
            best_g = g;
            best_i = i;
        }
    }
    let y_edge = if best_i > 0 && best_i + 1 < grads.len() {
        let g_prev = grads[best_i - 1].1;
        let g_curr = grads[best_i].1;
        let g_next = grads[best_i + 1].1;
        let denom = g_prev - 2.0 * g_curr + g_next;
        let step = grads[best_i + 1].0 - grads[best_i].0;
        let shift = if float::abs(denom) > 1e-12 {
            (0.5 * (g_prev - g_next) / denom).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        grads[best_i].0 + shift * step
    } else {
        grads[best_i].0
    };
    LAMP_WALL_BULB_HEIGHT_M - y_edge
}

/// Renders the lamp-next-to-wall scene with both [`render_live_linear`] and
/// [`render_reference_with_seed`] and returns wall agreement, cutoff-edge
/// heights, and measured shade luminance.
pub fn evaluate_lamp_wall(width: u32, height: u32, samples: u32, seed: u64) -> LampWallReport {
    let w = width.max(32);
    let h = height.max(32);
    let (scene, lum) = build_lamp_wall_scene();
    let cam = lamp_wall_camera();
    let exp = exposure(scene.ev100);

    let live_lin = render_live_linear(&scene, &cam, w, h);
    let ref_img = render_reference_with_seed(&scene, &cam, w, h, samples.max(1), seed);

    let wf = f64::from(w);
    let hf = f64::from(h);
    let mut wall_rel_sum = 0.0;
    let mut wall_count = 0usize;
    let mut shade_lum_sum = 0.0;
    let mut shade_count = 0usize;

    let mut live_profile: Vec<(f64, f64)> = Vec::new();
    let mut ref_profile: Vec<(f64, f64)> = Vec::new();

    for py in 0..h {
        let mut row_live_sum = 0.0;
        let mut row_ref_sum = 0.0;
        let mut row_y_sum = 0.0;
        let mut row_n = 0usize;

        for px in 0..w {
            let ray = cam.ray(f64::from(px) + 0.5, f64::from(py) + 0.5, wf, hf);
            let idx = (py as usize) * (w as usize) + (px as usize);

            // Check intersection with the shade cylinder region at z ≈ +0.21 m.
            if ray.dir.z < -1e-6 {
                let t_front = (0.21 - ray.origin.z) / ray.dir.z;
                if t_front > 0.0 {
                    let p_front = ray.at(t_front);
                    if float::abs(p_front.x) <= 0.14
                        && float::abs(p_front.y - LAMP_WALL_BULB_HEIGHT_M) <= 0.07
                    {
                        shade_lum_sum += srgb_luma(live_lin[idx]);
                        shade_count += 1;
                    }
                }

                // Intersection with the matte white wall plane z = -0.40 m.
                let t_wall = (-LAMP_WALL_DISTANCE_M - ray.origin.z) / ray.dir.z;
                if t_wall > 0.0 {
                    let p_wall = ray.at(t_wall);
                    // Unobstructed lit wall below the shade bottom rim.
                    if float::abs(p_wall.x) <= 0.55 && p_wall.y >= 0.35 && p_wall.y <= 1.07 {
                        let live_srgb = tone_encode_pixel(live_lin[idx], exp);
                        let ref_srgb = ref_img.pixels[idx];
                        let l_live = srgb_luma(live_srgb);
                        let l_ref = srgb_luma(ref_srgb);
                        if l_ref > 0.05 {
                            wall_rel_sum += float::abs(l_live - l_ref) / l_ref;
                            wall_count += 1;
                        }
                    }
                    // Central vertical strip for sharp cutoff-edge height measurement.
                    if float::abs(p_wall.x) <= 0.06 && p_wall.y >= 0.78 && p_wall.y <= 1.07 {
                        row_live_sum += srgb_luma(live_lin[idx]);
                        row_ref_sum += srgb_luma(ref_img.pixels[idx]);
                        row_y_sum += p_wall.y;
                        row_n += 1;
                    }
                }
            }
        }

        if row_n > 0 {
            let inv = 1.0 / row_n as f64;
            let y_wall = row_y_sum * inv;
            live_profile.push((y_wall, row_live_sum * inv));
            ref_profile.push((y_wall, row_ref_sum * inv));
        }
    }

    live_profile.sort_by(|a, b| a.0.total_cmp(&b.0));
    ref_profile.sort_by(|a, b| a.0.total_cmp(&b.0));

    LampWallReport {
        wall_mean_rel_err: if wall_count > 0 {
            wall_rel_sum / wall_count as f64
        } else {
            1.0
        },
        live_cutoff_drop_m: measure_cutoff_drop(&live_profile),
        reference_cutoff_drop_m: measure_cutoff_drop(&ref_profile),
        shade_mean_luminance_cd_m2: if shade_count > 0 {
            shade_lum_sum / shade_count as f64
        } else {
            0.0
        },
        expected_shade_luminance_cd_m2: lum.shade_luminance_cd_m2(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAMP_WALL_MANIFEST: &str =
        include_str!("../../validation/lamp_wall_live_matches_reference.toml");

    fn parse_pinned_measured(toml: &str) -> f64 {
        toml.lines()
            .find_map(|line| {
                let (k, v) = line.split_once('=')?;
                (k.trim() == "measured")
                    .then(|| v.trim().parse::<f64>().expect("valid measured f64"))
            })
            .expect("lamp-wall.toml must define `measured`")
    }

    /// Verifies `build_lamp_wall_scene` and `lamp_wall_camera` wire the house
    /// linen drum luminaire, matte white wall, IES profile, and front camera.
    #[test]
    fn lamp_wall_scene_and_camera_setup() {
        let (scene, lum) = build_lamp_wall_scene();
        assert_eq!(scene.lights.len(), 1);
        assert_eq!(scene.ies_profiles.len(), 1);
        assert_eq!(scene.spectral.lights.len(), 1);
        assert!((lum.shade_luminance_cd_m2() - 122.1).abs() <= 2.0);
        let cam = lamp_wall_camera();
        assert!((cam.target.z + LAMP_WALL_DISTANCE_M).abs() < 1e-9);
        assert!(cam.distance > 1.0);
    }

    /// Acceptance test (`target`, ≤ 3%): CPU live shading (`render_live_linear`)
    /// agrees with the path tracer (`render_reference_with_seed`) on the lit
    /// matte white wall beside the derived house linen drum luminaire, and the
    /// glowing shade pixels match `shade_luminance_cd_m2`.
    #[test]
    fn lamp_wall_live_matches_reference() {
        let report = evaluate_lamp_wall(96, 96, 16, 42);
        assert!(
            (report.wall_mean_rel_err - 0.0).abs() <= 0.03,
            "lamp-wall live vs reference wall mean rel err {:.4} exceeds 0.03",
            report.wall_mean_rel_err
        );
        let pinned = parse_pinned_measured(LAMP_WALL_MANIFEST);
        assert!(
            (report.wall_mean_rel_err - pinned).abs() <= 1e-6,
            "stale measured pin in validation/lamp-wall.toml: computed={:.9}, pinned={:.9}",
            report.wall_mean_rel_err,
            pinned
        );
        assert!(
            (report.shade_mean_luminance_cd_m2 - report.expected_shade_luminance_cd_m2).abs()
                <= 2.0,
            "shade luminance {:.2} cd/m² disagrees with expected {:.2} cd/m²",
            report.shade_mean_luminance_cd_m2,
            report.expected_shade_luminance_cd_m2
        );
    }

    /// Acceptance test (`target`, 0.210 ± 0.02 m): the drum shade's direct
    /// cutoff edge on the matte white wall 0.40 m away lands at
    /// `0.40 / tan(62.35°) = 0.210 m` below the bulb in both the live shader
    /// and the path-traced reference.
    #[test]
    fn lamp_wall_cutoff_edge_height() {
        let report = evaluate_lamp_wall(128, 128, 16, 42);
        assert_eq!(LAMP_WALL_EXPECTED_CUTOFF_DROP_M, 0.210);
        assert!(
            (report.live_cutoff_drop_m - 0.210).abs() <= 0.02,
            "live cutoff drop {:.4} m outside 0.210 ± 0.02 m",
            report.live_cutoff_drop_m
        );
        assert!(
            (report.reference_cutoff_drop_m - 0.210).abs() <= 0.02,
            "reference cutoff drop {:.4} m outside 0.210 ± 0.02 m",
            report.reference_cutoff_drop_m
        );
    }
}
