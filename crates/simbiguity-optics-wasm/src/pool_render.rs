//! Software RGBA rendering for the interactive caustic pool's water surface
//! and caustic-lit tiled floor views.

use alloc::vec::Vec;
use simbiguity_math::{float, Vec3};
use simbiguity_optics::CausticMap;

/// Converts a normalized `[0, 1]` channel value into a clamped 8-bit sample.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn to_u8(v: f64) -> u8 {
    let clamped = float::clamp_f64(v * 255.0 + 0.5, 0.0, 255.0);
    clamped as u8
}

/// Renders the water surface heightfield into the first `nx * ny * 4` bytes of `out`.
#[inline(always)]
fn render_surface_frame(
    heights: &[f64],
    nx: usize,
    ny: usize,
    sun: Vec3,
    cell_size: f64,
    out: &mut [u8],
) {
    let inv_2cell = 0.5 / cell_size;
    // Oblique key light for surface relief shading so flat water stays rich
    // pool-blue even when the sun is directly overhead (90°).
    let relief_light = (sun * 0.5 + Vec3::new(0.55, 0.55, 0.62))
        .normalize()
        .unwrap_or(Vec3::Y);
    let view_dir = Vec3::new(-0.22, 0.94, 0.25).normalize().unwrap_or(Vec3::Y);
    let half_vec = (relief_light + view_dir).normalize().unwrap_or(Vec3::Y);

    for j in 0..ny {
        let jm = if j == 0 { 0 } else { j - 1 };
        let jp = if j + 1 == ny { ny - 1 } else { j + 1 };
        let row = j * nx;
        for i in 0..nx {
            let im = if i == 0 { 0 } else { i - 1 };
            let ip = if i + 1 == nx { nx - 1 } else { i + 1 };
            let idx = row + i;
            let h = heights[idx];
            let dh_dx = (heights[row + ip] - heights[row + im]) * inv_2cell;
            let dh_dz = (heights[jp * nx + i] - heights[jm * nx + i]) * inv_2cell;
            let n = Vec3::new(-dh_dx, 1.0, -dh_dz)
                .normalize()
                .unwrap_or(Vec3::Y);

            let ndotl = float::clamp_f64(n.dot(relief_light), 0.0, 1.0);
            let ndoth = float::clamp_f64(n.dot(half_vec), 0.0, 1.0);
            let s2 = ndoth * ndoth;
            let s4 = s2 * s2;
            let s8 = s4 * s4;
            let s32 = s8 * s8 * s8 * s8;
            let spec = s32 * 0.72;

            // Rich pool-blue surface with crisp 3D crest/trough relief
            let slope_cue = float::clamp_f64((dh_dx * 0.7 + dh_dz * 0.7) * 0.45, -0.22, 0.22);
            let crest = float::clamp_f64(h * 14.0, -0.18, 0.18);
            let base_r = 0.06 + 0.16 * ndotl + crest * 0.20 - slope_cue * 0.35 + spec;
            let base_g = 0.32 + 0.30 * ndotl + crest * 0.28 - slope_cue * 0.35 + spec;
            let base_b = 0.48 + 0.32 * ndotl + crest * 0.24 - slope_cue * 0.25 + spec;

            let p = idx * 4;
            out[p] = to_u8(base_r);
            out[p + 1] = to_u8(base_g);
            out[p + 2] = to_u8(base_b);
            out[p + 3] = 255;
        }
    }
}

/// Applies a gentle filmic curve preserving bright caustic highlights and maps to `u8`.
fn tone_map_u8(x: f64) -> u8 {
    let x = x.max(0.0);
    let mapped = x / (0.65 + 0.55 * x);
    to_u8(float::sqrt(float::clamp_f64(mapped, 0.0, 1.0)))
}

/// Renders the caustic-lit ceramic tile pool floor into `out` starting at `floor_offset`.
#[inline(always)]
fn render_floor_frame(map: &CausticMap, floor_offset: usize, out: &mut [u8]) {
    let nx = map.width;
    let ny = map.height;
    let flat = if map.flat_irradiance > 0.0 {
        map.flat_irradiance
    } else {
        1.0
    };
    let tile_step = (nx / 8).max(4);
    for j in 0..ny {
        let row = j * nx;
        let grout_z = j % tile_step == 0;
        for i in 0..nx {
            let idx = row + i;
            let ratio = map.irradiance[idx] / flat;
            let grout = grout_z || (i % tile_step == 0);
            let checker = ((i / tile_step) + (j / tile_step)) & 1 == 0;

            // Ceramic swimming-pool tile albedo (warm pale cyan-blue tiles + darker grout)
            let (alb_r, alb_g, alb_b) = if grout {
                (0.24, 0.44, 0.56)
            } else if checker {
                (0.32, 0.64, 0.78)
            } else {
                (0.28, 0.59, 0.74)
            };

            // Soft shoulder tone-map so 1.0 looks evenly sunlit while 2x–5x caustics glow brightly
            let direct = ratio * 0.82 + 0.12;
            let glow = (ratio - 1.05).max(0.0);
            let caustic_boost = glow / (1.0 + 0.38 * glow);

            let r = alb_r * direct + caustic_boost * 0.68;
            let g = alb_g * direct + caustic_boost * 0.76;
            let b = alb_b * direct + caustic_boost * 0.70;

            let p = floor_offset + idx * 4;
            out[p] = tone_map_u8(r);
            out[p + 1] = tone_map_u8(g);
            out[p + 2] = tone_map_u8(b);
            out[p + 3] = 255;
        }
    }
}

/// Renders both the water surface view and the caustic-lit pool floor into
/// `out` (`2 * width * height * 4` bytes).
pub(crate) fn render_pool_frames(
    heights: &[f64],
    map: &CausticMap,
    sun: Vec3,
    cell_size: f64,
    out: &mut Vec<u8>,
) {
    let cells = map.width * map.height;
    out.clear();
    out.resize(cells * 8, 255);
    render_surface_frame(heights, map.width, map.height, sun, cell_size, out);
    render_floor_frame(map, cells * 4, out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// `to_u8` clamps below-zero and above-one channels cleanly to `[0, 255]`
    /// and rounds mid-range values without wrapping.
    #[test]
    fn to_u8_clamps_and_rounds_normalized_channels() {
        assert_eq!(to_u8(-0.5), 0);
        assert_eq!(to_u8(0.0), 0);
        assert_eq!(to_u8(0.5), 128);
        assert_eq!(to_u8(1.0), 255);
        assert_eq!(to_u8(2.5), 255);
    }

    /// `render_pool_frames` writes opaque surface and floor RGBA images where
    /// bright caustic pixels render brighter than flat-lit tiles.
    #[test]
    fn render_pool_frames_writes_surface_and_caustic_floor_rgba() {
        let nx = 8;
        let ny = 8;
        let heights = vec![0.0; nx * ny];
        let mut irradiance = vec![1.0; nx * ny];
        irradiance[2 * nx + 2] = 4.0;
        let map = CausticMap {
            width: nx,
            height: ny,
            cell_size: 0.02,
            flat_irradiance: 1.0,
            irradiance,
            incident_power: 64.0,
            transmitted_power: 64.0,
        };
        let mut out = Vec::new();
        render_pool_frames(&heights, &map, Vec3::Y, 0.02, &mut out);

        let frame_bytes = nx * ny * 4;
        assert_eq!(out.len(), frame_bytes * 2);
        assert!(out.chunks_exact(4).all(|px| px[3] == 255));

        let floor = &out[frame_bytes..];
        let caustic_px = (2 * nx + 2) * 4;
        let flat_px = (2 * nx + 3) * 4;
        assert!(
            floor[caustic_px] > floor[flat_px],
            "caustic highlight should exceed flat tile brightness"
        );
    }
}
