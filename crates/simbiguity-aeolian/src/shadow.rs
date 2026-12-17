//! O(N) upwind-swept 15° leeward shadow-zone computation for aeolian heightfields.

use crate::transport::TAN_SHADOW_ANGLE;
use crate::werner::{wrap_axis, BoundaryMode};

/// Fast 1D row scanline shadow sweep for cardinal X-aligned wind (`wz == 0`).
#[allow(clippy::too_many_arguments)]
fn compute_shadow_zone_cardinal_x(
    nx: usize,
    nz: usize,
    drop: f64,
    pos_x: bool,
    boundary: BoundaryMode,
    bedrock: &[f64],
    sand: &[f64],
    obstacles: &[f64],
    shadow_buf: &mut [f64],
    in_shadow: &mut [u8],
) -> usize {
    let mut shadowed_count = 0usize;
    let periodic = boundary == BoundaryMode::Periodic;

    for iz in 0..nz {
        let row = iz * nx;
        let mut ray_h = f64::NEG_INFINITY;
        for step in 0..nx {
            let ix = if pos_x { step } else { nx - 1 - step };
            let idx = row + ix;
            let surf_h = bedrock[idx] + sand[idx] + obstacles[idx];
            let next_ray = ray_h - drop;
            if next_ray > surf_h + 1e-9 {
                shadow_buf[idx] = next_ray;
                in_shadow[idx] = 1;
                ray_h = next_ray;
                shadowed_count += 1;
            } else {
                shadow_buf[idx] = surf_h;
                in_shadow[idx] = 0;
                ray_h = surf_h;
            }
        }
        if periodic {
            // Propagate wrapped shadow ray from the downwind edge until it drops
            // below the existing surface/ray elevation.
            for step in 0..nx {
                let ix = if pos_x { step } else { nx - 1 - step };
                let idx = row + ix;
                let next_ray = ray_h - drop;
                if next_ray <= shadow_buf[idx] + 1e-9 {
                    break;
                }
                shadow_buf[idx] = next_ray;
                if in_shadow[idx] == 0 {
                    in_shadow[idx] = 1;
                    shadowed_count += 1;
                }
                ray_h = next_ray;
            }
        }
    }
    shadowed_count
}

/// Computes the 15° leeward shadow zone (`in_shadow[i] = 1` when cell `i` sits
/// below a 15° line descending downwind from an upwind crest or obstacle) in
/// strictly `O(nx * nz)` time via an upwind-to-downwind scanline sweep.
///
/// Uses `shadow_buf` (length `nx * nz`) as scratch elevation storage and fills
/// `in_shadow` (length `nx * nz`). Returns the count of shadowed cells.
#[allow(clippy::too_many_arguments)]
pub fn compute_shadow_zone(
    nx: usize,
    nz: usize,
    cell_size: f64,
    wx: f64,
    wz: f64,
    boundary: BoundaryMode,
    bedrock: &[f64],
    sand: &[f64],
    obstacles: &[f64],
    shadow_buf: &mut [f64],
    in_shadow: &mut [u8],
) -> usize {
    let ax = wx.abs();
    let az = wz.abs();
    if ax <= 1e-12 && az <= 1e-12 {
        let n = nx * nz;
        for i in 0..n {
            shadow_buf[i] = bedrock[i] + sand[i] + obstacles[i];
            in_shadow[i] = 0;
        }
        return 0;
    }

    if az <= 1e-12 {
        let drop = (cell_size / ax) * TAN_SHADOW_ANGLE;
        return compute_shadow_zone_cardinal_x(
            nx,
            nz,
            drop,
            wx >= 0.0,
            boundary,
            bedrock,
            sand,
            obstacles,
            shadow_buf,
            in_shadow,
        );
    }

    let n = nx * nz;
    for i in 0..n {
        shadow_buf[i] = bedrock[i] + sand[i] + obstacles[i];
        in_shadow[i] = 0;
    }

    let sx: isize = if wx >= 0.0 { 1 } else { -1 };
    let sz: isize = if wz >= 0.0 { 1 } else { -1 };
    let x_major = ax >= az;
    let (frac, drop) = if x_major {
        let f = az / ax;
        (f, (cell_size / ax) * TAN_SHADOW_ANGLE)
    } else {
        let f = ax / az;
        (f, (cell_size / az) * TAN_SHADOW_ANGLE)
    };
    let one_minus_f = 1.0 - frac;

    let passes = match boundary {
        BoundaryMode::Periodic => 2,
        BoundaryMode::Closed => 1,
    };

    let mut shadowed_count = 0usize;
    for pass in 0..passes {
        shadowed_count = 0;
        let is_last = pass + 1 == passes;
        for iz_step in 0..nz {
            let iz = if sz > 0 { iz_step } else { nz - 1 - iz_step };
            let iz_i = iz as isize;
            let row = iz * nx;
            let up_z_opt = match boundary {
                BoundaryMode::Periodic => Some(wrap_axis(iz_i - sz, nz) * nx),
                BoundaryMode::Closed => {
                    let uz = iz_i - sz;
                    if uz >= 0 && (uz as usize) < nz {
                        Some((uz as usize) * nx)
                    } else {
                        None
                    }
                }
            };

            for ix_step in 0..nx {
                let ix = if sx > 0 { ix_step } else { nx - 1 - ix_step };
                let ix_i = ix as isize;
                let idx = row + ix;

                let up_x_opt = match boundary {
                    BoundaryMode::Periodic => Some(wrap_axis(ix_i - sx, nx)),
                    BoundaryMode::Closed => {
                        let ux = ix_i - sx;
                        if ux >= 0 && (ux as usize) < nx {
                            Some(ux as usize)
                        } else {
                            None
                        }
                    }
                };

                let (u1, u2) = if x_major {
                    (
                        up_x_opt.map(|ux| row + ux),
                        up_x_opt.and_then(|ux| up_z_opt.map(|uz_row| uz_row + ux)),
                    )
                } else {
                    (
                        up_z_opt.map(|uz_row| uz_row + ix),
                        up_x_opt.and_then(|ux| up_z_opt.map(|uz_row| uz_row + ux)),
                    )
                };

                let upwind_h = match (u1, u2) {
                    (Some(a), Some(b)) => one_minus_f * shadow_buf[a] + frac * shadow_buf[b],
                    (Some(a), None) => shadow_buf[a],
                    (None, Some(b)) => shadow_buf[b],
                    (None, None) => f64::NEG_INFINITY,
                };
                let ray_h = upwind_h - drop;
                let surf_h = bedrock[idx] + sand[idx] + obstacles[idx];

                if ray_h > surf_h + 1e-9 {
                    shadow_buf[idx] = ray_h;
                    in_shadow[idx] = 1;
                    if is_last {
                        shadowed_count += 1;
                    }
                } else {
                    shadow_buf[idx] = surf_h;
                    in_shadow[idx] = 0;
                }
            }
        }
    }

    shadowed_count
}

/// Fast 1D shadow-zone sweep for flat bedrock, no obstacles, and cardinal X wind:
/// reads only `sand` and writes `in_shadow`.
pub(crate) fn compute_shadow_zone_flat_x(
    nx: usize,
    nz: usize,
    cell_size: f64,
    wx: f64,
    boundary: BoundaryMode,
    sand: &[f64],
    in_shadow: &mut [u8],
) -> usize {
    let drop = (cell_size / wx.abs()) * TAN_SHADOW_ANGLE;
    let pos_x = wx >= 0.0;
    let periodic = boundary == BoundaryMode::Periodic;
    let mut shadowed_count = 0usize;

    for iz in 0..nz {
        let row = iz * nx;
        let s_row = &sand[row..(row + nx)];
        let sh_row = &mut in_shadow[row..(row + nx)];
        let mut ray_h = f64::NEG_INFINITY;
        if pos_x {
            for ix in 0..nx {
                let surf_h = s_row[ix];
                let next_ray = ray_h - drop;
                if next_ray > surf_h + 1e-9 {
                    sh_row[ix] = 1;
                    ray_h = next_ray;
                    shadowed_count += 1;
                } else {
                    sh_row[ix] = 0;
                    ray_h = surf_h;
                }
            }
            if periodic {
                for ix in 0..nx {
                    let next_ray = ray_h - drop;
                    if next_ray <= s_row[ix] + 1e-9 {
                        break;
                    }
                    if sh_row[ix] == 0 {
                        sh_row[ix] = 1;
                        shadowed_count += 1;
                    }
                    ray_h = next_ray;
                }
            }
        } else {
            for ix in (0..nx).rev() {
                let surf_h = s_row[ix];
                let next_ray = ray_h - drop;
                if next_ray > surf_h + 1e-9 {
                    sh_row[ix] = 1;
                    ray_h = next_ray;
                    shadowed_count += 1;
                } else {
                    sh_row[ix] = 0;
                    ray_h = surf_h;
                }
            }
            if periodic {
                for ix in (0..nx).rev() {
                    let next_ray = ray_h - drop;
                    if next_ray <= s_row[ix] + 1e-9 {
                        break;
                    }
                    if sh_row[ix] == 0 {
                        sh_row[ix] = 1;
                        shadowed_count += 1;
                    }
                    ray_h = next_ray;
                }
            }
        }
    }
    shadowed_count
}
