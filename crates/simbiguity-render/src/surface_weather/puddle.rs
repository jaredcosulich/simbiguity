//! Deterministic hollow heightfield, standing-water puddle coverage, and
//! concentric raindrop ripple normals mirroring `pbr.frag` and `pbr.wgsl`.

use simbiguity_math::float::{exp, floor, sin_cos, sqrt};
use simbiguity_math::Vec3;

use super::{SurfaceWeather, PUDDLE_FULL_UP, PUDDLE_MIN_UP};

/// Smooth Hermite interpolation matching GLSL/WGSL `smoothstep(edge0, edge1, x)`.
#[inline(never)]
pub fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let span = edge1 - edge0;
    if span <= 0.0 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = super::SurfaceWeather::clamp_unit((x - edge0) / span);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub(super) fn fract(x: f64) -> f64 {
    x - floor(x)
}

pub(super) fn hash12(px: f64, py: f64) -> f64 {
    let mut x = fract(px * 0.1031);
    let mut y = fract(py * 0.1031);
    let mut z = fract(px * 0.1031);
    let d = x * (y + 33.33) + y * (z + 33.33) + z * (x + 33.33);
    x += d;
    y += d;
    z += d;
    fract((x + y) * z)
}

fn value_noise2(px: f64, py: f64) -> f64 {
    let ix = floor(px);
    let iy = floor(py);
    let fx = px - ix;
    let fy = py - iy;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash12(ix, iy);
    let b = hash12(ix + 1.0, iy);
    let c = hash12(ix, iy + 1.0);
    let d = hash12(ix + 1.0, iy + 1.0);
    let lo = a + (b - a) * ux;
    let hi = c + (d - c) * ux;
    lo + (hi - lo) * uy
}

/// Deterministic low-frequency world-space hollow heightfield (`0..=1`) used
/// when pooling standing puddles across roads, sidewalks and terrain.
pub fn puddle_hollow_height(world_xz: [f64; 2]) -> f64 {
    let n1 = value_noise2(world_xz[0] * 0.55 + 3.1, world_xz[1] * 0.55 + 1.7);
    let n2 = value_noise2(world_xz[0] * 1.45 + 9.4, world_xz[1] * 1.45 + 5.2);
    SurfaceWeather::clamp_unit(n1 * 0.68 + n2 * 0.32)
}

/// Standing water puddle coverage (`0..=1`) for a surface with geometric
/// `normal`, `puddle_level` (`0..=1`), local surface `height` (`0..=1`), and
/// `full_sheet` override. Strictly `0.0` on walls and slopes below
/// [`PUDDLE_MIN_UP`].
pub fn puddle_coverage(normal: Vec3, puddle_level: f64, height: f64, full_sheet: bool) -> f64 {
    let level = SurfaceWeather::clamp_unit(puddle_level);
    if level <= 0.0 {
        return 0.0;
    }
    let len_sq = normal.x * normal.x + normal.y * normal.y + normal.z * normal.z;
    if len_sq <= 0.0 || !len_sq.is_finite() {
        return 0.0;
    }
    let ny = normal.y / sqrt(len_sq);
    let up_mask = smoothstep(PUDDLE_MIN_UP, PUDDLE_FULL_UP, ny);
    if up_mask <= 0.0 {
        return 0.0;
    }
    if full_sheet || level >= 0.999 {
        return up_mask * level;
    }
    let depth = level - SurfaceWeather::clamp_unit(height);
    up_mask * smoothstep(-0.04, 0.08, depth)
}

/// World-space surface normal of a horizontal puddle perturbed by expanding
/// concentric raindrop ripples at `world_xz` (metres) and `time_s` (seconds).
///
/// Returns exact world up `Vec3::Y` when `rain_strength <= 0.0` (mirror-still
/// standing water after rain has ended).
#[inline(never)]
pub fn puddle_ripple_normal(world_xz: [f64; 2], time_s: f64, rain_strength: f64) -> Vec3 {
    let rain = SurfaceWeather::clamp_unit(rain_strength);
    if rain <= 0.0 {
        return Vec3::Y;
    }
    let scale = 2.4;
    let gx = world_xz[0] * scale;
    let gz = world_xz[1] * scale;
    let ix = floor(gx);
    let iz = floor(gz);
    let mut dhdx = 0.0;
    let mut dhdz = 0.0;
    for dz in -1..=1 {
        for dx in -1..=1 {
            let cx = ix + f64::from(dx);
            let cz = iz + f64::from(dz);
            let h1 = hash12(cx + 13.7, cz + 7.3);
            let h2 = hash12(cx + 29.1, cz + 41.9);
            let h3 = hash12(cx + 53.3, cz + 19.7);
            let center_x = cx + 0.2 + 0.6 * h1;
            let center_z = cz + 0.2 + 0.6 * h2;
            let ox = gx - center_x;
            let oz = gz - center_z;
            let dist = sqrt(ox * ox + oz * oz);
            let age = fract(time_s * (0.75 + 0.55 * h3) + h3);
            let radius = age * 0.55;
            let delta = dist - radius;
            let env = exp(-delta * delta * 95.0) * (1.0 - age) * (1.0 - age);
            let (s, c) = sin_cos(delta * 42.0);
            let wave_grad = (42.0 * c - 190.0 * delta * s) * env * 0.0045 * rain;
            if dist > 1e-4 {
                dhdx += wave_grad * (ox / dist);
                dhdz += wave_grad * (oz / dist);
            }
        }
    }
    Vec3::new(-dhdx, 1.0, -dhdz).normalize().unwrap_or(Vec3::Y)
}
