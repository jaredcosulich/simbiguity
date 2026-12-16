//! 3D ray-picking against the alpine terrain heightfield for click-to-trigger
//! slab fracture and click-to-place V-shaped deflection berms.

use simbiguity_avalanche::AvalancheField;
use simbiguity_math::Vec3;
use simbiguity_render::OrbitCamera;

use crate::presets::{render_xz_to_world, world_to_render, WORLD_SPAN_M};

/// Intersects a viewport ray at pixel `(px, py)` (in `width × height` pixels)
/// with the alpine terrain surface and returns world `(x_m, z_m)` in metres.
pub(crate) fn pick_terrain(
    camera: &OrbitCamera,
    field: &AvalancheField,
    px: f64,
    py: f64,
    width: f64,
    height: f64,
) -> Option<(f64, f64)> {
    if !(width > 0.0 && height > 0.0 && px.is_finite() && py.is_finite()) {
        return None;
    }
    let ray = camera.ray(px, py, width, height);
    let max_t = 60.0;
    let steps = 140;
    let dt = max_t / (steps as f64);

    let mut prev_t = 0.0;
    let mut prev_diff = f64::INFINITY;

    for s in 1..=steps {
        let t = (s as f64) * dt;
        let p = ray.origin + ray.dir * t;
        let (wx, wz) = render_xz_to_world(p.x, p.z);
        if !(0.0..=WORLD_SPAN_M).contains(&wx) || !(0.0..=WORLD_SPAN_M).contains(&wz) {
            prev_t = t;
            prev_diff = f64::INFINITY;
            continue;
        }
        let sample = field.sample_at(wx, wz);
        let surf_y = world_to_render(Vec3::new(wx, sample.bed_m + sample.snowpack_m, wz)).y;
        let diff = p.y - surf_y;
        if diff <= 0.0 {
            // Binary-refine hit point between `prev_t` and `t`.
            let mut lo = if prev_diff.is_finite() { prev_t } else { t };
            let mut hi = t;
            for _ in 0..8 {
                let mid = 0.5 * (lo + hi);
                let mp = ray.origin + ray.dir * mid;
                let (mx, mz) = render_xz_to_world(mp.x, mp.z);
                let ms = field.sample_at(mx, mz);
                let my = world_to_render(Vec3::new(mx, ms.bed_m + ms.snowpack_m, mz)).y;
                if mp.y > my {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let hit = ray.origin + ray.dir * (0.5 * (lo + hi));
            let (hx, hz) = render_xz_to_world(hit.x, hit.z);
            return Some((
                hx.clamp(16.0, WORLD_SPAN_M - 16.0),
                hz.clamp(16.0, WORLD_SPAN_M - 16.0),
            ));
        }
        prev_t = t;
        prev_diff = diff;
    }

    None
}
