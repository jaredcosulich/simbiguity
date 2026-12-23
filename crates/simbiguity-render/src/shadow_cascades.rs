//! View-fitted, texel-snapped directional shadow cascades (sun / moon).
//!
//! Packs up to [`CASCADE_COUNT`] orthographic cascades into the quadrants of
//! one square [`CASCADE_MAP_SIZE`] shadow atlas so a single shadow slot covers
//! both fine near-camera detail (millimetre texels in an interior room) and
//! distant outdoor terrain without edge crawling as the camera moves.

use simbiguity_math::{float, Mat4, Vec3};

use crate::camera::Camera;
use crate::pick::Aabb;
use crate::shadow::{orthographic, sun_extent, sun_view_projection, up_for, MAP_SIZE};
#[cfg(any(feature = "sun-cascades", feature = "outdoor"))]
use crate::shadow::{MapKind, ShadowMap};

/// Number of view-fitted cascades packed into one directional (sun/moon) map.
pub const CASCADE_COUNT: usize = 3;

/// Side length of the packed 2×2 cascade atlas for a directional light
/// (four [`MAP_SIZE`] × [`MAP_SIZE`] quadrants in one shadow slot).
pub const CASCADE_MAP_SIZE: u32 = MAP_SIZE * 2;

/// Practical-split blend factor (Zhang et al. 2006) between logarithmic (1)
/// and uniform (0) cascade splits.
pub const CASCADE_LAMBDA: f64 = 0.75;

/// Default maximum view depth covered by directional shadow cascades, metres.
pub const DEFAULT_SHADOW_DISTANCE: f64 = 40.0;

/// Camera pose and projection needed to fit directional shadow cascades to the
/// active view frustum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CascadeView {
    /// Camera eye position in the shadow pass's world coordinate frame.
    pub eye: Vec3,
    /// World → clip matrix for the active viewport aspect ratio.
    pub view_proj: Mat4,
}

impl CascadeView {
    /// Builds a [`CascadeView`] from any [`Camera`] at viewport `aspect` = width / height.
    pub fn from_camera(camera: &impl Camera, aspect: f64) -> CascadeView {
        CascadeView {
            eye: camera.eye(),
            view_proj: camera.view_projection(aspect),
        }
    }
}

/// One view-fitted, texel-snapped cascade of a directional (sun or moon)
/// shadow map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cascade {
    /// World → clip orthographic matrix for this cascade.
    pub view_proj: Mat4,
    /// Near view-space depth covered by this cascade, metres.
    pub split_near: f64,
    /// Far view-space depth covered by this cascade, metres.
    pub split_far: f64,
    /// World-space width of one shadow-map texel in this cascade, metres.
    pub texel: f64,
}

/// Cube root via Halley's method (exact to `f64` machine precision without
/// linking `exp`/`ln`/`powf` into every 3D WASM bridge).
#[inline(never)]
fn cbrt(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let mut y = float::sqrt(x);
    for _ in 0..16 {
        let y3 = y * y * y;
        let denom = 2.0 * y3 + x;
        if denom == 0.0 {
            break;
        }
        let next = y * (y3 + 2.0 * x) / denom;
        if float::abs(next - y) <= 1e-15 * y {
            return next;
        }
        y = next;
    }
    y
}

#[inline(never)]
fn xform(m: &Mat4, p: Vec3) -> Vec3 {
    m.transform_point(p)
}

#[inline(never)]
fn mul_mat(a: &Mat4, b: &Mat4) -> Mat4 {
    *a * *b
}

/// Practical-split cascade boundaries (Zhang et al. 2006) between `near` and
/// `far` for `count` cascades (`1..=CASCADE_COUNT`) with blend factor `lambda`
/// (`0` = uniform, `1` = logarithmic).
///
/// Split `i` (`1..count`) is
/// `lambda * near * (far / near)^(i / count) + (1 - lambda) * (near + (far - near) * i / count)`.
pub fn practical_splits(
    near: f64,
    far: f64,
    count: usize,
    lambda: f64,
) -> [f64; CASCADE_COUNT + 1] {
    let n = count.clamp(1, CASCADE_COUNT);
    let near = near.max(1e-4);
    let far = far.max(near + 1e-3);
    let lam = lambda.clamp(0.0, 1.0);
    let ratio = far / near;
    let step_root = match n {
        1 => ratio,
        2 => float::sqrt(ratio),
        _ => cbrt(ratio),
    };
    let mut splits = [far; CASCADE_COUNT + 1];
    splits[0] = near;
    let mut power = 1.0;
    for (i, slot) in splits.iter_mut().enumerate().take(n).skip(1) {
        power *= step_root;
        let frac = i as f64 / n as f64;
        let log_split = near * power;
        let uni_split = near + (far - near) * frac;
        *slot = lam * log_split + (1.0 - lam) * uni_split;
    }
    splits[n] = far;
    splits
}

/// Extracts `(forward, cam_near, cam_far, inv_vp)` from a [`CascadeView`],
/// returning `None` if `view_proj` is singular.
pub(crate) fn extract_view_frame(view: &CascadeView) -> Option<(Vec3, f64, f64, Mat4)> {
    let inv = view.view_proj.inverse()?;
    let near_c = xform(&inv, Vec3::new(0.0, 0.0, -1.0));
    let far_c = xform(&inv, Vec3::new(0.0, 0.0, 1.0));
    let forward = (far_c - near_c).normalize()?;
    let cam_near = (near_c - view.eye).dot(forward).max(1e-3);
    let cam_far = (far_c - view.eye).dot(forward).max(cam_near + 0.1);
    Some((forward, cam_near, cam_far, inv))
}

/// Computes [`CASCADE_COUNT`] view-fitted, texel-snapped sun/moon cascades
/// using the default 16:10 aspect ratio and [`MAP_SIZE`] per-cascade quadrant
/// resolution.
pub fn sun_cascades(
    toward: Vec3,
    camera: &impl Camera,
    casters: &Aabb,
    shadow_distance: f64,
) -> [Cascade; CASCADE_COUNT] {
    let view = CascadeView::from_camera(camera, 16.0 / 10.0);
    sun_cascades_sized(toward, &view, casters, shadow_distance, MAP_SIZE)
}

/// Computes [`CASCADE_COUNT`] view-fitted, texel-snapped directional cascades
/// for `view` and `casters` at explicit `quadrant_size` pixels per cascade.
///
/// Each cascade covers one practical-split slice of the camera frustum up to
/// `shadow_distance` (clipped to the caster sphere diameter when the eye sits
/// inside the casters, such as an interior room). The orthographic box centre
/// is snapped in light space to whole texels so shadow edges never crawl as
/// the camera moves, and the near plane extends toward the light to retain
/// off-frustum shadow casters.
#[inline(never)]
pub fn sun_cascades_sized(
    toward: Vec3,
    view: &CascadeView,
    casters: &Aabb,
    shadow_distance: f64,
    quadrant_size: u32,
) -> [Cascade; CASCADE_COUNT] {
    let toward = toward.normalize().unwrap_or(Vec3::Y);
    let q_f = f64::from(quadrant_size.max(16));
    let mut out = [Cascade {
        view_proj: Mat4::IDENTITY,
        split_near: 0.0,
        split_far: shadow_distance.max(0.1),
        texel: 0.0,
    }; CASCADE_COUNT];
    let Some((forward, cam_near, cam_far, inv_vp)) = (!casters.is_empty())
        .then(|| extract_view_frame(view))
        .flatten()
    else {
        let fallback_bounds = if casters.is_empty() {
            Aabb::point(Vec3::ZERO)
        } else {
            *casters
        };
        let c = Cascade {
            view_proj: sun_view_projection(toward, &fallback_bounds),
            split_near: 0.0,
            split_far: shadow_distance.max(0.1),
            texel: sun_extent(&fallback_bounds) / q_f,
        };
        return [c; CASCADE_COUNT];
    };

    let caster_centre = (casters.min + casters.max) * 0.5;
    let caster_r = ((casters.max - casters.min) * 0.5).length().max(0.01);
    let mut far_dist = shadow_distance.min(cam_far);
    if (view.eye - caster_centre).length() <= caster_r {
        far_dist = far_dist.min(2.0 * caster_r);
    }
    far_dist = far_dist.max(cam_near + 0.1);

    let splits = practical_splits(cam_near, far_dist, CASCADE_COUNT, CASCADE_LAMBDA);
    let light_rot = Mat4::look_at(Vec3::ZERO, -toward, up_for(toward));

    let mut caster_z_min = f64::INFINITY;
    let mut caster_z_max = f64::NEG_INFINITY;
    for i in 0..8 {
        let c = Vec3::new(
            if i & 1 == 0 {
                casters.min.x
            } else {
                casters.max.x
            },
            if i & 2 == 0 {
                casters.min.y
            } else {
                casters.max.y
            },
            if i & 4 == 0 {
                casters.min.z
            } else {
                casters.max.z
            },
        );
        let qz = xform(&light_rot, c).z;
        caster_z_min = caster_z_min.min(qz);
        caster_z_max = caster_z_max.max(qz);
    }

    let mut near_corners = [Vec3::ZERO; 4];
    let mut far_corners = [Vec3::ZERO; 4];
    for i in 0..4 {
        let sx = if i & 1 == 0 { -1.0 } else { 1.0 };
        let sy = if i & 2 == 0 { -1.0 } else { 1.0 };
        near_corners[i] = xform(&inv_vp, Vec3::new(sx, sy, -1.0));
        far_corners[i] = xform(&inv_vp, Vec3::new(sx, sy, 1.0));
    }
    let inv_depth = 1.0 / (cam_far - cam_near).max(1e-6);

    for (k, slot) in out.iter_mut().enumerate() {
        let z0 = splits[k];
        let z1 = splits[k + 1];
        let t0 = (z0 - cam_near) * inv_depth;
        let t1 = (z1 - cam_near) * inv_depth;
        let c0_axis = view.eye + forward * z0;
        let c1_axis = view.eye + forward * z1;
        let mut r0 = 0.0f64;
        let mut r1 = 0.0f64;
        let mut slice_z_min = caster_z_min;
        let mut slice_z_max = caster_z_max;
        for i in 0..4 {
            let delta = far_corners[i] - near_corners[i];
            let p0 = near_corners[i] + delta * t0;
            let p1 = near_corners[i] + delta * t1;
            r0 = r0.max((p0 - c0_axis).length());
            r1 = r1.max((p1 - c1_axis).length());
            let q0z = xform(&light_rot, p0).z;
            let q1z = xform(&light_rot, p1).z;
            slice_z_min = slice_z_min.min(q0z).min(q1z);
            slice_z_max = slice_z_max.max(q0z).max(q1z);
        }

        let z_len = (z1 - z0).max(1e-6);
        let z_c = simbiguity_math::clamp_f64(
            (z0 + z1) * 0.5 + (r1 * r1 - r0 * r0) / (2.0 * z_len),
            z0,
            z1,
        );
        let slice_centre = view.eye + forward * z_c;
        let dz0 = z_c - z0;
        let dz1 = z1 - z_c;
        let r_slice = float::sqrt(dz0 * dz0 + r0 * r0)
            .max(float::sqrt(dz1 * dz1 + r1 * r1))
            .max(0.01);

        let (centre, radius) = if r_slice >= caster_r {
            (caster_centre, caster_r)
        } else {
            (slice_centre, r_slice)
        };

        let padded_r = radius * (1.0 + 2.0 / q_f);
        let texel = (2.0 * padded_r) / q_f;
        let lc = xform(&light_rot, centre);
        let cx = float::floor(lc.x / texel + 0.5) * texel;
        let cy = float::floor(lc.y / texel + 0.5) * texel;

        let proj = orthographic(
            cx - padded_r,
            cx + padded_r,
            cy - padded_r,
            cy + padded_r,
            -(slice_z_max + 1.0),
            -(slice_z_min - 1.0),
        );
        *slot = Cascade {
            view_proj: mul_mat(&proj, &light_rot),
            split_near: z0,
            split_far: z1,
            texel,
        };
    }

    out
}

/// Populates a cascaded directional [`ShadowMap`] for sun direction `d`,
/// angular radius `size`, caster `bounds`, atlas side `res`, and `view`.
#[cfg(any(feature = "sun-cascades", feature = "outdoor"))]
pub(crate) fn populate_cascaded_sun_map(
    map: &mut ShadowMap,
    d: Vec3,
    size: f64,
    bounds: &Aabb,
    res: u32,
    view: &CascadeView,
) {
    let atlas_res = res.max(32);
    let q_res = (atlas_res / 2).max(16);
    let cascades = sun_cascades_sized(d, view, bounds, DEFAULT_SHADOW_DISTANCE, q_res);
    map.size = atlas_res;
    for (i, c) in cascades.iter().enumerate() {
        map.view_proj[i] = c.view_proj;
        map.cascade_splits[i] = c.split_far as f32;
        map.cascade_texels[i] = c.texel as f32;
    }
    let (cam_fwd, cam_near) = extract_view_frame(view)
        .map_or(([0.0, 0.0, -1.0], 0.1), |(f, n, _, _)| {
            ([f.x as f32, f.y as f32, f.z as f32], n as f32)
        });
    map.cascade_count = CASCADE_COUNT as u8;
    map.camera_forward = cam_fwd;
    map.camera_near = cam_near;
    map.params = [
        cascades[0].texel,
        float::tan(size),
        MapKind::Sun as u32 as f64,
        f64::from(atlas_res),
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{FirstPersonCamera, OrbitCamera};

    fn outdoor_casters() -> Aabb {
        Aabb {
            min: Vec3::new(-60.0, -2.0, -60.0),
            max: Vec3::new(60.0, 20.0, 60.0),
        }
    }

    fn flagship_room_casters() -> Aabb {
        // Period room interior ~6 m × 3.2 m × 5 m.
        Aabb {
            min: Vec3::new(-3.0, 0.0, -2.5),
            max: Vec3::new(3.0, 3.2, 2.5),
        }
    }

    /// Practical split with near 0.1 m, far 40 m, 3 cascades, λ = 0.75:
    /// first split = 0.75 * 0.1 * 400^(1/3) + 0.25 * (0.1 + 39.9 / 3) ≈ 3.9025 m
    /// (within ±1% of 3.90 m).
    #[test]
    fn practical_split_first_cascade() {
        let splits = practical_splits(0.1, 40.0, 3, 0.75);
        assert!((splits[0] - 0.1).abs() < 1e-12);
        assert!((splits[3] - 40.0).abs() < 1e-12);
        assert!(
            (splits[1] - 3.90).abs() <= 0.039,
            "first split was {:.4} m, expected 3.90 m ±1%",
            splits[1]
        );
        assert!(splits[1] < splits[2] && splits[2] < splits[3]);
    }

    /// Practical splits reduce cleanly to uniform (λ=0), logarithmic (λ=1),
    /// and 1- or 2-cascade counts.
    #[test]
    fn practical_splits_cover_uniform_log_and_edge_counts() {
        let uni = practical_splits(1.0, 10.0, 3, 0.0);
        assert!((uni[1] - 4.0).abs() < 1e-12);
        assert!((uni[2] - 7.0).abs() < 1e-12);

        let log = practical_splits(1.0, 8.0, 3, 1.0);
        assert!((log[1] - 2.0).abs() < 1e-12);
        assert!((log[2] - 4.0).abs() < 1e-12);

        let two = practical_splits(1.0, 9.0, 2, 1.0);
        assert!((two[1] - 3.0).abs() < 1e-12);
        assert!((two[2] - 9.0).abs() < 1e-12);

        let one = practical_splits(0.5, 20.0, 1, 0.75);
        assert!((one[0] - 0.5).abs() < 1e-12);
        assert!((one[1] - 20.0).abs() < 1e-12);
    }

    /// Every point inside the camera frustum up to `shadow_distance` lands
    /// inside at least one cascade's orthographic clip cube `[-1, 1]³`.
    #[test]
    fn cascades_cover_the_view_frustum() {
        let cam = FirstPersonCamera {
            position: Vec3::new(0.0, 1.65, 5.0),
            yaw: 0.25,
            pitch: -0.15,
            near: 0.1,
            far: 100.0,
            ..FirstPersonCamera::default()
        };
        let aspect = 16.0 / 10.0;
        let view = CascadeView::from_camera(&cam, aspect);
        let casters = outdoor_casters();
        let toward = Vec3::new(0.6, 0.7, 0.35);
        let shadow_distance = 40.0;
        let cascades = sun_cascades_sized(toward, &view, &casters, shadow_distance, MAP_SIZE);

        let (_, cam_near, cam_far, inv_vp) = extract_view_frame(&view).unwrap();
        let mut outside = 0usize;
        let ndc_steps = [-0.99, -0.5, 0.0, 0.5, 0.99];
        for &sx in &ndc_steps {
            for &sy in &ndc_steps {
                let p_near = inv_vp.transform_point(Vec3::new(sx, sy, -1.0));
                let p_far = inv_vp.transform_point(Vec3::new(sx, sy, 1.0));
                for k in 0..=20 {
                    let z = cam_near + (shadow_distance - cam_near) * (k as f64 / 20.0);
                    let t = (z - cam_near) / (cam_far - cam_near);
                    let p = p_near + (p_far - p_near) * t;
                    let covered = cascades.iter().any(|c| {
                        let q = c.view_proj.transform_point(p);
                        q.x.abs() <= 1.0 && q.y.abs() <= 1.0 && q.z.abs() <= 1.0
                    });
                    if !covered {
                        outside += 1;
                    }
                }
            }
        }
        assert_eq!(
            outside, 0,
            "{outside} frustum points fell outside all cascades"
        );
    }

    /// Translating the camera by sub-texel increments must keep every cascade's
    /// world-to-texel grid phase invariant (delta ≤ 1e-9), so shadow edges
    /// never shimmer or crawl as the camera moves.
    #[test]
    fn cascade_snapping_is_stable_under_camera_motion() {
        let toward = Vec3::new(0.55, 0.72, 0.42).normalize().unwrap();
        let casters = outdoor_casters();
        let cam0 = FirstPersonCamera {
            position: Vec3::new(0.0, 1.6, 0.0),
            yaw: 0.3,
            pitch: -0.1,
            near: 0.1,
            far: 100.0,
            ..FirstPersonCamera::default()
        };
        let c0 = sun_cascades(toward, &cam0, &casters, DEFAULT_SHADOW_DISTANCE);

        // A fixed world anchor's coordinates in cascade texel space must shift
        // by an exact integer number of texels when the camera translates.
        let anchor = Vec3::new(1.25, 0.5, -2.75);
        let phase_of = |c: &Cascade| {
            let ndc = c.view_proj.transform_point(anchor);
            let tx = (ndc.x * 0.5 + 0.5) * f64::from(MAP_SIZE);
            let ty = (ndc.y * 0.5 + 0.5) * f64::from(MAP_SIZE);
            (tx - tx.floor(), ty - ty.floor())
        };

        for step in 1..=8 {
            let delta = Vec3::new(
                0.0013 * f64::from(step),
                0.0007 * f64::from(step),
                -0.0019 * f64::from(step),
            );
            let cam1 = FirstPersonCamera {
                position: cam0.position + delta,
                ..cam0
            };
            let c1 = sun_cascades(toward, &cam1, &casters, DEFAULT_SHADOW_DISTANCE);
            for k in 0..CASCADE_COUNT {
                // Radii are determined solely by frustum geometry, so texel size
                // stays identical under pure camera translation.
                assert!(
                    (c0[k].texel - c1[k].texel).abs() < 1e-12,
                    "cascade {k} texel changed: {} vs {}",
                    c0[k].texel,
                    c1[k].texel
                );
                let (px0, py0) = phase_of(&c0[k]);
                let (px1, py1) = phase_of(&c1[k]);
                let wrap_diff = |a: f64, b: f64| {
                    let d = (a - b).abs();
                    d.min(1.0 - d)
                };
                assert!(
                    wrap_diff(px0, px1) <= 1e-9 && wrap_diff(py0, py1) <= 1e-9,
                    "cascade {k} texel phase drifted at step {step}: ({px0}, {py0}) vs ({px1}, {py1})"
                );
            }
        }
    }

    /// In an interior room the size of the flagship period room, the first
    /// cascade achieves millimetre-scale texels (≤ 5 mm), eliminating coarse
    /// stair-steps on window-frame shadows.
    #[test]
    fn flagship_near_cascade_texel() {
        let cam = FirstPersonCamera {
            position: Vec3::new(0.0, 1.55, 1.8),
            yaw: 0.15,
            pitch: -0.2,
            near: 0.05,
            far: 60.0,
            ..FirstPersonCamera::default()
        };
        let casters = flagship_room_casters();
        let toward = Vec3::new(0.7, 0.55, -0.45);
        let cascades = sun_cascades(toward, &cam, &casters, DEFAULT_SHADOW_DISTANCE);
        let near_texel_mm = cascades[0].texel * 1000.0;
        assert!(
            near_texel_mm <= 5.0,
            "flagship near cascade texel was {near_texel_mm:.4} mm, target <= 5 mm"
        );
        assert!(cascades[0].texel < cascades[1].texel);
        assert!(cascades[1].texel <= cascades[2].texel);
    }

    /// Empty caster bounds and singular views fall back safely without panicking
    /// or producing NaN matrices.
    #[test]
    fn empty_casters_and_singular_view_fall_back_safely() {
        let cam = OrbitCamera::default();
        let empty = sun_cascades(Vec3::Y, &cam, &Aabb::EMPTY, 40.0);
        for c in empty {
            assert!(c.texel.is_finite() && c.texel > 0.0);
        }
        let singular = CascadeView {
            eye: Vec3::ZERO,
            view_proj: Mat4 { m: [0.0; 16] },
        };
        let cs = sun_cascades_sized(Vec3::Y, &singular, &flagship_room_casters(), 40.0, 512);
        for c in cs {
            assert!(c.texel.is_finite() && c.texel > 0.0);
        }
    }
}
