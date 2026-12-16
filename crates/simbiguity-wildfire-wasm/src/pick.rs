//! 3D screen-ray to terrain heightfield intersection and deterministic state
//! fingerprinting for `simbiguity-wildfire-wasm`.

use simbiguity_core::Simulation;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::OrbitCamera;

use crate::geometry::{render_to_world_xz, sample_terrain_height, VERT_SCALE};
use crate::presets::{CELL_SIZE_M, GRID_H, GRID_W};
use crate::scenes::WildfireScene;

/// Casts a perspective ray from `(screen_x, screen_y)` on a `width × height`
/// viewport and intersects it against the 3D wildfire terrain heightfield.
///
/// Returns `Some((x_m, z_m))` in world metres when the ray hits within the
/// terrain bounds, or `None` if it misses the landscape.
pub fn pick_terrain(
    camera: &OrbitCamera,
    ws: &WildfireScene,
    screen_x: f64,
    screen_y: f64,
    width: f64,
    height: f64,
) -> Option<(f64, f64)> {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let aspect = width / height;
    let vp_inv = camera
        .view_projection(aspect)
        .inverse()
        .unwrap_or(Mat4::IDENTITY);

    let ndc_x = (screen_x / width) * 2.0 - 1.0;
    let ndc_y = 1.0 - (screen_y / height) * 2.0;

    let near = vp_inv.transform_point(Vec3::new(ndc_x, ndc_y, -1.0));
    let far = vp_inv.transform_point(Vec3::new(ndc_x, ndc_y, 1.0));
    let dir = (far - near).normalize()?;

    let max_x = GRID_W as f64 * CELL_SIZE_M;
    let max_z = GRID_H as f64 * CELL_SIZE_M;

    let eval_signed = |t: f64| -> (bool, f64, f64, f64) {
        let p = near + dir * t;
        let (wx, wz) = render_to_world_xz(p.x, p.z);
        let in_bounds = (0.0..=max_x).contains(&wx) && (0.0..=max_z).contains(&wz);
        let surf_y = sample_terrain_height(ws, wx, wz) * VERT_SCALE;
        (in_bounds, p.y - surf_y, wx, wz)
    };

    // Raymarch in small render-space steps until crossing from above to at/below terrain.
    let max_dist = (camera.distance * 4.0).max(80.0);
    let steps = 256usize;
    let dt = max_dist / steps as f64;
    let mut prev_t = 0.0;
    let (_, mut prev_diff, _, _) = eval_signed(0.0);

    for i in 1..=steps {
        let t = i as f64 * dt;
        let (in_bounds, diff, _, _) = eval_signed(t);
        if in_bounds && diff <= 0.0 && prev_diff >= 0.0 {
            // Refine crossing with 16 bisection steps for sub-centimetre accuracy.
            let mut lo = prev_t;
            let mut hi = t;
            for _ in 0..16 {
                let mid = 0.5 * (lo + hi);
                let (_, mid_diff, _, _) = eval_signed(mid);
                if mid_diff > 0.0 {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let (hit_in_bounds, _, wx, wz) = eval_signed(0.5 * (lo + hi));
            if hit_in_bounds {
                return Some((wx, wz));
            }
        }
        prev_t = t;
        prev_diff = diff;
    }

    None
}

/// Deterministic 64-bit FNV-1a fingerprint over wildfire elapsed time and burn states.
pub fn fingerprint_scene(ws: &WildfireScene) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |h: &mut u64, bits: u64| {
        *h ^= bits;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    mix(&mut hash, ws.fire.state().elapsed_s.to_bits());
    for &s in ws.fire.burn_states() {
        mix(&mut hash, s as u8 as u64);
    }
    hash
}
