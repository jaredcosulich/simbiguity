//! Post-trace linear coplanar denoising and seam gutter dilation for baked
//! diffuse lightmap layers.

use super::lightmap::TexelSurface;

/// Geometry-only (strictly linear in radiance) 3×3 coplanar filter.
pub(super) fn coplanar_denoise_lightmap_layer(
    pixels: &mut [[f32; 3]],
    surfaces: &[Option<TexelSurface>],
    width: usize,
    height: usize,
) {
    let src = pixels.to_vec();
    for y in 0..height {
        for x in 0..width {
            let idx = y * width + x;
            let Some(center) = surfaces[idx] else {
                continue;
            };
            if center.priority < 2 {
                continue;
            }
            let mut sum = [0.0f64; 3];
            let mut w_sum = 0.0f64;
            let y0 = y.saturating_sub(1);
            let y1 = (y + 1).min(height - 1);
            let x0 = x.saturating_sub(1);
            let x1 = (x + 1).min(width - 1);
            for ny in y0..=y1 {
                for nx in x0..=x1 {
                    let nidx = ny * width + nx;
                    let Some(nb) = surfaces[nidx] else {
                        continue;
                    };
                    if nb.priority < 2 {
                        continue;
                    }
                    let spatial = match (
                        (nx as isize - x as isize).abs(),
                        (ny as isize - y as isize).abs(),
                    ) {
                        (0, 0) => 0.50,
                        (1, 0) | (0, 1) => 0.10,
                        _ => 0.025,
                    };
                    if nidx != idx {
                        if center.normal.dot(nb.normal) < 0.94 {
                            continue;
                        }
                        let delta = nb.point - center.point;
                        if delta.dot(center.geo_normal).abs() > 0.03 {
                            continue;
                        }
                        if delta.length_squared() > 0.35 * 0.35 {
                            continue;
                        }
                    }
                    sum[0] += f64::from(src[nidx][0]) * spatial;
                    sum[1] += f64::from(src[nidx][1]) * spatial;
                    sum[2] += f64::from(src[nidx][2]) * spatial;
                    w_sum += spatial;
                }
            }
            if w_sum > 1e-12 {
                let inv = 1.0 / w_sum;
                pixels[idx] = [
                    (sum[0] * inv) as f32,
                    (sum[1] * inv) as f32,
                    (sum[2] * inv) as f32,
                ];
            }
        }
    }
}

/// Fills unoccupied gutter texels by averaging their 8-connected occupied neighbours.
pub(super) fn dilate_lightmap_layer(
    pixels: &mut [[f32; 3]],
    occupied: &[bool],
    width: usize,
    height: usize,
    passes: usize,
) {
    let mut occ = occupied.to_vec();
    let mut next_occ = occ.clone();
    let mut next_px = pixels.to_vec();

    for _ in 0..passes {
        let mut changed = false;
        for y in 0..height {
            for x in 0..width {
                let idx = y * width + x;
                if occ[idx] {
                    continue;
                }
                let mut sum = [0.0f32; 3];
                let mut count = 0u32;
                let y0 = y.saturating_sub(1);
                let y1 = (y + 1).min(height - 1);
                let x0 = x.saturating_sub(1);
                let x1 = (x + 1).min(width - 1);
                for ny in y0..=y1 {
                    for nx in x0..=x1 {
                        let nidx = ny * width + nx;
                        if occ[nidx] {
                            sum[0] += pixels[nidx][0];
                            sum[1] += pixels[nidx][1];
                            sum[2] += pixels[nidx][2];
                            count += 1;
                        }
                    }
                }
                if count > 0 {
                    let inv = 1.0 / (count as f32);
                    next_px[idx] = [sum[0] * inv, sum[1] * inv, sum[2] * inv];
                    next_occ[idx] = true;
                    changed = true;
                }
            }
        }
        pixels.copy_from_slice(&next_px);
        occ.copy_from_slice(&next_occ);
        if !changed {
            break;
        }
    }
}
