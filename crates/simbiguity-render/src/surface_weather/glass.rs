//! Rain droplets, cleared vertical streaks, and micro-condensation beads on
//! transparent glass panes, mirroring `site/js/shaders/transmission.frag` and
//! `site/js/shaders/wgsl/transmission.wgsl`.

use simbiguity_math::float::{clamp_f64, floor, sin_cos, sqrt};
use simbiguity_math::Vec3;

use super::puddle::{fract, hash12, smoothstep};

/// Evaluates rain droplets and sliding vertical trails on a glass pane at
/// plane coordinates `glass_xy_m` (metres: `x` across, `y` upward) and clock
/// `time_s`, mirroring `site/js/shaders/transmission.frag`.
///
/// Returns `(tangent_normal, drop_mask, trail_mask)`:
/// - `tangent_normal`: unit perturbed glass normal in `(right, up, out)` space;
/// - `drop_mask` (`0..=1`): spherical-cap drop dome coverage;
/// - `trail_mask` (`0..=1`): wiped-clear water streak coverage behind sliding drops.
pub fn glass_rain_normal(
    glass_xy_m: [f64; 2],
    time_s: f64,
    intensity: f64,
    wind_slant: f64,
) -> (Vec3, f64, f64) {
    let inten = clamp_f64(intensity, 0.0, 1.0);
    if inten <= 0.0 {
        return (Vec3::Z, 0.0, 0.0);
    }
    let slant = clamp_f64(wind_slant, -0.65, 0.65);
    let sx = glass_xy_m[0] + slant * glass_xy_m[1];
    let sy = glass_xy_m[1];

    let mut nx = 0.0;
    let mut ny = 0.0;
    let mut drop_mask = 0.0_f64;
    let mut trail_mask = 0.0_f64;

    // Two sliding-streak layers at distinct spatial scales.
    for layer in 0..2 {
        let (cols, rows, speed, amp) = if layer == 0 {
            (7.5, 2.2, 0.42, 1.0)
        } else {
            (13.0, 3.6, 0.28, 0.72)
        };
        let gx = sx * cols;
        let gy = sy * rows;
        let col = floor(gx);
        let h_col = hash12(col + f64::from(layer) * 31.7, 3.1 + f64::from(layer) * 11.3);
        let t_shift = time_s * speed * (0.75 + 0.6 * h_col) + h_col * 17.0;
        let gy_t = gy + t_shift;
        let row = floor(gy_t);
        let h_cell = hash12(col + 17.3, row + 5.9 + f64::from(layer) * 23.0);
        if h_cell > inten {
            continue;
        }
        let fx = fract(gx) - 0.5;
        let fy = fract(gy_t) - 0.5;
        let (wiggle_s, _) = sin_cos(gy * core::f64::consts::TAU + h_col * 19.0);
        let drop_x = (h_cell - 0.5) * 0.45 + 0.14 * wiggle_s;
        let drop_y = -0.28 + 0.48 * fract(h_cell * 7.31);
        let dx = fx - drop_x;
        let dy = (fy - drop_y) * (rows / cols) * 1.45;
        let d_head = sqrt(dx * dx + dy * dy);
        let head_r = 0.20 * amp;
        if d_head < head_r {
            let m = smoothstep(head_r, head_r * 0.18, d_head);
            nx += (dx / head_r) * 0.42 * m;
            ny += (dy / head_r) * 0.42 * m;
            drop_mask = drop_mask.max(m);
        }
        // Cleared wet trail extending above the falling head (fy > drop_y).
        if fy > drop_y {
            let trail_fade = smoothstep(0.50, drop_y, fy);
            let trail_w = 0.068 * amp * (0.40 + 0.60 * trail_fade);
            let adx = if dx < 0.0 { -dx } else { dx };
            let tm = smoothstep(trail_w, trail_w * 0.25, adx) * trail_fade;
            trail_mask = trail_mask.max(tm);
            if tm > 0.0 {
                nx += (dx / trail_w.max(1e-4)) * 0.09 * tm;
            }
        }
    }

    // Fine beaded static condensation micro-droplets outside wiped trails.
    let bx = sx * 32.0;
    let by = sy * 32.0;
    let bix = floor(bx);
    let biy = floor(by);
    let bh = hash12(bix + 71.1, biy + 19.3);
    if bh < inten * 0.88 {
        let bfx = fract(bx) - (0.25 + 0.5 * hash12(bix + 3.7, biy + 9.1));
        let bfy = fract(by) - (0.25 + 0.5 * hash12(bix + 11.9, biy + 2.3));
        let bd = sqrt(bfx * bfx + bfy * bfy);
        let br = 0.15 + 0.13 * bh;
        let bm = smoothstep(br, br * 0.20, bd) * (1.0 - 0.85 * trail_mask);
        if bm > 0.0 {
            nx += (bfx / br) * 0.28 * bm;
            ny += (bfy / br) * 0.28 * bm;
            drop_mask = drop_mask.max(bm * 0.78);
        }
    }

    let n = Vec3::new(nx, ny, 1.0).normalize().unwrap_or(Vec3::Z);
    (
        n,
        clamp_f64(drop_mask, 0.0, 1.0),
        clamp_f64(trail_mask, 0.0, 1.0),
    )
}
