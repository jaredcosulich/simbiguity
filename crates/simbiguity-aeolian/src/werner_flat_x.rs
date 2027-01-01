//! Fast-path Werner slab transport for flat bedrock, zero obstacles, uniform
//! `u*`, and cardinal X-aligned wind (`wz == 0`).

use simbiguity_core::Rng;
use simbiguity_math::float::sqrt;

use crate::transport::{threshold_friction_velocity, GrainMaterial, BAGNOLD_REFERENCE_DIAMETER_M};
use crate::werner::{BoundaryMode, FastStepRng};
use crate::werner_flat_x_splash::{
    apply_flat_x_splash_closed, apply_flat_x_splash_periodic, apply_flat_x_splash_periodic_fast,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::werner_flat_x_stream::step_flat_x_streaming_periodic;

pub(crate) const MAX_BOUNCES: usize = 8;

/// Outcome of [`step_slab_transport_flat_x_uniform`], carrying fused shadow and
/// slope metrics when the L1-streaming periodic fast path executes.
pub(crate) struct FlatXStepResult {
    pub(crate) mean_flux: f64,
    pub(crate) moved: bool,
    pub(crate) max_abs_delta: f64,
    pub(crate) vol_sum: f64,
    pub(crate) max_h: f64,
    pub(crate) shadowed_count: Option<usize>,
    pub(crate) max_slope_deg: Option<f64>,
}

impl FlatXStepResult {
    const fn idle(mean_flux: f64) -> Self {
        Self {
            mean_flux,
            moved: false,
            max_abs_delta: 0.0,
            vol_sum: 0.0,
            max_h: 0.0,
            shadowed_count: None,
            max_slope_deg: None,
        }
    }
}

#[inline]
pub(crate) fn build_geometric_cdf(p_bed: f64) -> [u32; 7] {
    let q = (1.0 - p_bed.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    let mut cdf = [0u32; 7];
    let mut surv = 1.0_f64;
    for slot in &mut cdf {
        surv *= q;
        *slot = ((1.0 - surv) * (u32::MAX as f64)) as u32;
    }
    cdf
}

#[allow(clippy::too_many_arguments)]
fn compute_flat_x_hops_cdf_row(
    nx: usize,
    inv_cell: f64,
    hop_cells: usize,
    base_slab: f64,
    cdf_bed: &[u32; 7],
    sand_row: &[f64],
    rem_row: &mut [f64],
    land_row: &mut [f64],
    fast_rng: &mut FastStepRng,
) -> bool {
    let mut moved = false;
    let mut prev_h = sand_row[nx - 1];
    let [c0, c1, c2, c3, c4, c5, c6] = *cdf_bed;
    for ix in 0..nx {
        let h_loose = sand_row[ix];
        let hu = prev_h;
        prev_h = h_loose;
        let slope = ((h_loose - hu) * inv_cell).clamp(-0.25, 0.25);
        let slab = (base_slab * (1.0 + 0.6 * slope)).min(h_loose);
        if slab <= 1e-15 {
            continue;
        }
        let u = fast_rng.next_u32();
        let bounces = 1usize
            + usize::from(u > c0)
            + usize::from(u > c1)
            + usize::from(u > c2)
            + usize::from(u > c3)
            + usize::from(u > c4)
            + usize::from(u > c5)
            + usize::from(u > c6);
        let mut lx = ix + bounces * hop_cells;
        if lx >= nx {
            lx -= nx;
        }
        rem_row[ix] = slab;
        land_row[lx] += slab;
        moved = true;
    }
    moved
}

#[allow(clippy::too_many_arguments)]
fn compute_flat_x_hops_general_row(
    nx: usize,
    inv_cell: f64,
    hop_cells: usize,
    base_slab: f64,
    p_bed_u32: u32,
    p_bare_u32: u32,
    pos_x: bool,
    periodic: bool,
    sand_row: &[f64],
    shadow_row: &[u8],
    rem_row: &mut [f64],
    land_row: &mut [f64],
    fast_rng: &mut FastStepRng,
) -> (usize, bool) {
    let mut active = 0usize;
    let mut moved = false;
    for ix in 0..nx {
        if shadow_row[ix] != 0 {
            continue;
        }
        let h_loose = sand_row[ix];
        if h_loose <= 1e-12 {
            continue;
        }
        active += 1;
        let up_h = if pos_x {
            if ix > 0 {
                Some(sand_row[ix - 1])
            } else if periodic {
                Some(sand_row[nx - 1])
            } else {
                None
            }
        } else if ix + 1 < nx {
            Some(sand_row[ix + 1])
        } else if periodic {
            Some(sand_row[0])
        } else {
            None
        };
        let slope_boost = match up_h {
            Some(hu) => 1.0 + 0.6 * ((h_loose - hu) * inv_cell).clamp(-0.25, 0.25),
            None => 1.0,
        };
        let slab = (base_slab * slope_boost).min(h_loose);
        if slab <= 1e-15 {
            continue;
        }

        let mut lx = ix;
        for bounce in 0..MAX_BOUNCES {
            let hit_wall = if pos_x {
                let next = lx + hop_cells;
                if next < nx {
                    lx = next;
                    false
                } else if periodic {
                    lx = next - nx;
                    false
                } else {
                    lx = nx - 1;
                    true
                }
            } else if lx >= hop_cells {
                lx -= hop_cells;
                false
            } else if periodic {
                lx = lx + nx - hop_cells;
                false
            } else {
                lx = 0;
                true
            };
            if hit_wall || shadow_row[lx] != 0 || bounce + 1 == MAX_BOUNCES {
                break;
            }
            let thresh = if sand_row[lx] > 1e-9 {
                p_bed_u32
            } else {
                p_bare_u32
            };
            if fast_rng.next_u32() <= thresh {
                break;
            }
        }
        if lx != ix {
            rem_row[ix] = slab;
            land_row[lx] += slab;
            moved = true;
        }
    }
    (active, moved)
}

#[allow(clippy::too_many_arguments)]
fn compute_flat_x_hops_grid(
    nx: usize,
    nz: usize,
    wx: f64,
    inv_cell: f64,
    hop_cells: usize,
    base_slab: f64,
    p_bed: f64,
    p_bed_u32: u32,
    p_bare_u32: u32,
    pos_x: bool,
    periodic: bool,
    sand: &[f64],
    in_shadow: &[u8],
    removed_buf: &mut [f64],
    landed_buf: &mut [f64],
    fast_rng: &mut FastStepRng,
) -> (usize, bool) {
    landed_buf.fill(0.0);
    removed_buf.fill(0.0);
    let use_periodic_pos_x_cdf =
        pos_x && periodic && nx >= 2 && nz >= 5 && nx > MAX_BOUNCES * hop_cells && wx.abs() > 1e-12;
    let cdf_bed = if use_periodic_pos_x_cdf {
        build_geometric_cdf(p_bed)
    } else {
        [0u32; 7]
    };

    let mut active_count = 0usize;
    let mut any_moved = false;

    for iz in 0..nz {
        let row = iz * nx;
        let sand_row = &sand[row..(row + nx)];
        let shadow_row = &in_shadow[row..(row + nx)];
        let rem_row = &mut removed_buf[row..(row + nx)];
        let land_row = &mut landed_buf[row..(row + nx)];

        if use_periodic_pos_x_cdf
            && !shadow_row.iter().any(|&s| s != 0)
            && !sand_row.iter().any(|&h| h <= 1e-9)
        {
            any_moved |= compute_flat_x_hops_cdf_row(
                nx, inv_cell, hop_cells, base_slab, &cdf_bed, sand_row, rem_row, land_row, fast_rng,
            );
            active_count += nx;
        } else {
            let (a, m) = compute_flat_x_hops_general_row(
                nx, inv_cell, hop_cells, base_slab, p_bed_u32, p_bare_u32, pos_x, periodic,
                sand_row, shadow_row, rem_row, land_row, fast_rng,
            );
            active_count += a;
            any_moved |= m;
        }
    }
    (active_count, any_moved)
}

#[allow(clippy::too_many_arguments)]
fn step_flat_x_impl<const USE_SIMD: bool>(
    nx: usize,
    nz: usize,
    cell_size: f64,
    wx: f64,
    dt: f64,
    us: f64,
    material: &GrainMaterial,
    boundary: BoundaryMode,
    compute_shadow_and_slope: bool,
    in_shadow: &mut [u8],
    sand: &mut [f64],
    removed_buf: &mut [f64],
    landed_buf: &mut [f64],
    rng: &mut Rng,
) -> FlatXStepResult {
    let n = nx * nz;
    let u_t = threshold_friction_velocity(material);
    if dt <= 0.0 || u_t <= 0.0 || us < u_t || material.bulk_density_kg_m3 <= 0.0 {
        return FlatXStepResult::idle(0.0);
    }

    let p_bed = material.p_deposit_bed;
    let p_bed_u32 = (p_bed.clamp(0.0, 1.0) * (u32::MAX as f64)) as u32;
    let p_bare_u32 = (material.p_deposit_bare.clamp(0.0, 1.0) * (u32::MAX as f64)) as u32;
    let mut fast_rng = FastStepRng::from_rng(rng);

    let inv_cell = 1.0 / cell_size;
    let mass_flux = material.bagnold_c
        * sqrt(material.grain_diameter_m / BAGNOLD_REFERENCE_DIAMETER_M)
        * (material.air_density_kg_m3 / material.gravity_m_s2)
        * (us * us * us);
    let q_v = mass_flux / material.bulk_density_kg_m3;
    let hop_cells = ((1.25 * us / u_t + 0.5) as usize).clamp(1, 4);
    let base_slab = (q_v * dt * p_bed) / ((hop_cells as f64) * cell_size);
    let pos_x = wx >= 0.0;
    let periodic = boundary == BoundaryMode::Periodic;

    #[cfg(not(target_arch = "wasm32"))]
    if USE_SIMD && pos_x && periodic && nx >= 2 && nz >= 5 && nx > hop_cells && wx.abs() > 1e-12 {
        return step_flat_x_streaming_periodic(
            nx,
            nz,
            cell_size,
            wx,
            mass_flux,
            inv_cell,
            hop_cells,
            base_slab,
            p_bed,
            p_bed_u32,
            p_bare_u32,
            compute_shadow_and_slope,
            in_shadow,
            sand,
            removed_buf,
            landed_buf,
            &mut fast_rng,
        );
    }

    let (active_count, any_moved) = compute_flat_x_hops_grid(
        nx,
        nz,
        wx,
        inv_cell,
        hop_cells,
        base_slab,
        p_bed,
        p_bed_u32,
        p_bare_u32,
        pos_x,
        periodic,
        sand,
        in_shadow,
        removed_buf,
        landed_buf,
        &mut fast_rng,
    );
    let mean_flux = (active_count as f64 * mass_flux) / (n as f64);
    if !any_moved {
        return FlatXStepResult::idle(mean_flux);
    }

    if periodic && !compute_shadow_and_slope {
        apply_flat_x_splash_periodic_fast(nx, nz, landed_buf, removed_buf, sand);
        return FlatXStepResult {
            mean_flux,
            moved: true,
            max_abs_delta: 0.0,
            vol_sum: 0.0,
            max_h: 0.0,
            shadowed_count: None,
            max_slope_deg: None,
        };
    }

    let (max_abs_delta, vol_sum, max_h) = if periodic {
        apply_flat_x_splash_periodic::<USE_SIMD>(nx, nz, landed_buf, removed_buf, sand)
    } else {
        apply_flat_x_splash_closed(nx, nz, landed_buf, removed_buf, sand)
    };

    FlatXStepResult {
        mean_flux,
        moved: true,
        max_abs_delta,
        vol_sum,
        max_h,
        shadowed_count: None,
        max_slope_deg: None,
    }
}

/// Fast-path Werner slab transport for flat bedrock, zero obstacles, uniform
/// `u*`, and cardinal X-aligned wind (`wz == 0`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_slab_transport_flat_x_uniform(
    nx: usize,
    nz: usize,
    cell_size: f64,
    wx: f64,
    dt: f64,
    us: f64,
    material: &GrainMaterial,
    boundary: BoundaryMode,
    compute_shadow_and_slope: bool,
    in_shadow: &mut [u8],
    sand: &mut [f64],
    removed_buf: &mut [f64],
    landed_buf: &mut [f64],
    rng: &mut Rng,
) -> FlatXStepResult {
    step_flat_x_impl::<true>(
        nx,
        nz,
        cell_size,
        wx,
        dt,
        us,
        material,
        boundary,
        compute_shadow_and_slope,
        in_shadow,
        sand,
        removed_buf,
        landed_buf,
        rng,
    )
}

/// Scalar reference twin of [`step_slab_transport_flat_x_uniform`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_slab_transport_flat_x_uniform_scalar(
    nx: usize,
    nz: usize,
    cell_size: f64,
    wx: f64,
    dt: f64,
    us: f64,
    material: &GrainMaterial,
    boundary: BoundaryMode,
    compute_shadow_and_slope: bool,
    in_shadow: &mut [u8],
    sand: &mut [f64],
    removed_buf: &mut [f64],
    landed_buf: &mut [f64],
    rng: &mut Rng,
) -> FlatXStepResult {
    step_flat_x_impl::<false>(
        nx,
        nz,
        cell_size,
        wx,
        dt,
        us,
        material,
        boundary,
        compute_shadow_and_slope,
        in_shadow,
        sand,
        removed_buf,
        landed_buf,
        rng,
    )
}
