//! Werner (1995) cellular aeolian dune transport: general 2D stochastic slab
//! hopping and boundary/index primitives.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::sqrt;

use crate::transport::{threshold_friction_velocity, GrainMaterial, BAGNOLD_REFERENCE_DIAMETER_M};

pub use crate::avalanche::{max_slope_deg, relax_repose};
pub use crate::shadow::compute_shadow_zone;
pub(crate) use crate::shadow::compute_shadow_zone_flat_x;
pub(crate) use crate::werner_flat_x::{
    step_slab_transport_flat_x_uniform, step_slab_transport_flat_x_uniform_scalar,
};

/// Horizontal boundary condition for slab hopping, shadow sweeps, and avalanching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryMode {
    /// Periodic wrap-around on both X and Z axes (ideal for open sand seas and
    /// continuously migrating dune fields; strictly conserves mass).
    Periodic,
    /// Zero-flux closed domain walls (slabs stop at perimeter cells and
    /// avalanches stay inside the domain; strictly conserves mass).
    Closed,
}

/// Fast deterministic local PRNG seeded from [`simbiguity_core::Rng`] once per
/// substep so inner cell loops stay inlined even when `simbiguity-core` is built
/// at `opt-level = 0` in dev/test profiles.
#[derive(Clone, Copy)]
pub(crate) struct FastStepRng(u64);

impl FastStepRng {
    #[inline]
    pub(crate) fn from_rng(rng: &mut Rng) -> Self {
        Self(rng.next_u64() | 1)
    }

    #[inline(always)]
    pub(crate) fn next_u32(&mut self) -> u32 {
        let old = self.0;
        self.0 = old
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }
}

/// Fast periodic single-wrap helper avoiding integer division in the common case.
#[inline]
pub(crate) fn wrap_axis(v: isize, len: usize) -> usize {
    let n = len as isize;
    if v >= 0 && v < n {
        v as usize
    } else if v < 0 && v + n >= 0 {
        (v + n) as usize
    } else if v >= n && v - n < n {
        (v - n) as usize
    } else {
        v.rem_euclid(n) as usize
    }
}

/// Fast floor-to-isize avoiding a software libm call in the inner hop loop.
#[inline]
fn floor_isize(v: f64) -> isize {
    let i = v as isize;
    if (i as f64) > v {
        i - 1
    } else {
        i
    }
}

/// Maps `(x, z)` into a valid cell index according to `boundary`, returning
/// `None` if out of bounds in [`BoundaryMode::Closed`].
#[inline]
pub(crate) fn map_coord(
    x: isize,
    z: isize,
    nx: usize,
    nz: usize,
    boundary: BoundaryMode,
) -> Option<usize> {
    match boundary {
        BoundaryMode::Periodic => {
            let wx = wrap_axis(x, nx);
            let wz = wrap_axis(z, nz);
            Some(wz * nx + wx)
        }
        BoundaryMode::Closed => {
            if x >= 0 && z >= 0 && (x as usize) < nx && (z as usize) < nz {
                Some((z as usize) * nx + (x as usize))
            } else {
                None
            }
        }
    }
}

/// Traces Werner (1995) stochastic downwind hops from `(ix, iz)` until landing
/// in a 15° lee shadow trap, hitting a closed boundary, or depositing.
/// Returns `(dest_index, dest_x, dest_z)` so splash avoids division/modulo.
#[allow(clippy::too_many_arguments)]
#[inline]
fn trace_slab_landing(
    ix: usize,
    iz: usize,
    idx: usize,
    nx: usize,
    nz: usize,
    step_x: f64,
    step_z: f64,
    p_bed_u32: u32,
    p_bare_u32: u32,
    has_obstacles: bool,
    boundary: BoundaryMode,
    sand: &[f64],
    obstacles: &[f64],
    in_shadow: &[u8],
    rng: &mut FastStepRng,
) -> (usize, usize, usize) {
    let mut cx = ix as f64 + 0.5;
    let mut cz = iz as f64 + 0.5;
    let mut dest = idx;
    let mut dest_x = ix;
    let mut dest_z = iz;
    let max_x = (nx - 1) as isize;
    let max_z = (nz - 1) as isize;

    const MAX_BOUNCES: usize = 8;
    for bounce in 0..MAX_BOUNCES {
        cx += step_x;
        cz += step_z;
        let gx = floor_isize(cx);
        let gz = floor_isize(cz);

        let (lx, lz, hit_wall) = match boundary {
            BoundaryMode::Periodic => (wrap_axis(gx, nx), wrap_axis(gz, nz), false),
            BoundaryMode::Closed => {
                let clamped_x = gx.clamp(0, max_x) as usize;
                let clamped_z = gz.clamp(0, max_z) as usize;
                let walled = gx < 0 || gz < 0 || gx > max_x || gz > max_z;
                (clamped_x, clamped_z, walled)
            }
        };
        let landing = lz * nx + lx;

        if has_obstacles && obstacles[landing] > 0.0 && bounce + 1 < MAX_BOUNCES && !hit_wall {
            continue;
        }

        dest = landing;
        dest_x = lx;
        dest_z = lz;

        if hit_wall || in_shadow[landing] != 0 || bounce + 1 == MAX_BOUNCES {
            break;
        }

        let thresh = if sand[landing] > 1e-9 {
            p_bed_u32
        } else {
            p_bare_u32
        };
        if rng.next_u32() <= thresh {
            break;
        }
    }

    (dest, dest_x, dest_z)
}

/// Applies exact mass-conserving impact splash (reptation): 68% settles at
/// `dest` and 8% splashes to each accessible non-obstacle cardinal neighbour.
#[allow(clippy::too_many_arguments)]
#[inline]
fn deposit_with_splash(
    src: usize,
    dest: usize,
    dx: usize,
    dz: usize,
    slab: f64,
    nx: usize,
    nz: usize,
    has_obstacles: bool,
    boundary: BoundaryMode,
    obstacles: &[f64],
    delta: &mut [f64],
) {
    delta[src] -= slab;
    let splash = 0.08 * slab;

    if !has_obstacles && dx > 0 && dx + 1 < nx && dz > 0 && dz + 1 < nz {
        delta[dest - 1] += splash;
        delta[dest + 1] += splash;
        delta[dest - nx] += splash;
        delta[dest + nx] += splash;
        delta[dest] += slab - 4.0 * splash;
        return;
    }

    let dx_i = dx as isize;
    let dz_i = dz as isize;
    let mut splashed = 0.0;
    for &(ox, oz) in &[(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
        if let Some(ni) = map_coord(dx_i + ox, dz_i + oz, nx, nz, boundary) {
            if !has_obstacles || obstacles[ni] <= 0.0 {
                delta[ni] += splash;
                splashed += splash;
            }
        }
    }
    delta[dest] += slab - splashed;
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn upwind_slope_boost(
    idx: usize,
    row: usize,
    ix: usize,
    nx: usize,
    sx: isize,
    x_major: bool,
    up_z_row: Option<usize>,
    boundary: BoundaryMode,
    h_loose: f64,
    inv_cell: f64,
    bedrock: &[f64],
    sand: &[f64],
) -> f64 {
    let upwind_idx = if x_major {
        match boundary {
            BoundaryMode::Periodic => Some(row + wrap_axis(ix as isize - sx, nx)),
            BoundaryMode::Closed => {
                let ux = ix as isize - sx;
                if ux >= 0 && (ux as usize) < nx {
                    Some(row + ux as usize)
                } else {
                    None
                }
            }
        }
    } else {
        up_z_row.map(|r| r + ix)
    };
    match upwind_idx {
        Some(u_idx) => {
            let h_here = bedrock[idx] + h_loose;
            let h_up = bedrock[u_idx] + sand[u_idx];
            let s = ((h_here - h_up) * inv_cell).clamp(-0.25, 0.25);
            1.0 + 0.6 * s
        }
        None => 1.0,
    }
}

#[inline]
fn apply_transport_deltas(
    n: usize,
    delta: &[f64],
    sand: &mut [f64],
    active_cells: &mut Vec<usize>,
    in_active: &mut [u8],
) {
    for i in 0..n {
        let d = delta[i];
        if d != 0.0 {
            let next = sand[i] + d;
            sand[i] = if next < 0.0 { 0.0 } else { next };
            if in_active[i] == 0 {
                in_active[i] = 1;
                active_cells.push(i);
            }
        }
    }
}

/// Runs one mass-conserving Werner (1995) stochastic slab-hopping substep.
///
/// Every exposed loose cell (`!in_shadow && obstacle <= 0 && sand > 0 && u* >= u*t`)
/// lifts a slab proportional to the local Bagnold volumetric flux divided by
/// the mean saltation travel distance `hop_cells * cell_size / p_deposit_bed`,
/// then hops downwind until landing in a shadow zone (100% trapped) or
/// depositing with probability `p_deposit_bed` (on sand/snow) or
/// `p_deposit_bare` (on bare bedrock).
///
/// Returns `(mean_flux_kg_m_s, any_moved)` and populates `active_cells` /
/// `in_active` with every cell whose height changed so avalanching only visits
/// modified regions.
#[allow(clippy::too_many_arguments)]
pub fn step_slab_transport(
    nx: usize,
    nz: usize,
    cell_size: f64,
    wx: f64,
    wz: f64,
    dt: f64,
    material: &GrainMaterial,
    boundary: BoundaryMode,
    u_star: &[f64],
    bedrock: &[f64],
    obstacles: &[f64],
    in_shadow: &[u8],
    sand: &mut [f64],
    delta: &mut [f64],
    active_cells: &mut Vec<usize>,
    in_active: &mut [u8],
    rng: &mut Rng,
) -> (f64, bool) {
    let n = nx * nz;
    delta.fill(0.0);
    active_cells.clear();
    in_active.fill(0);

    let u_t = threshold_friction_velocity(material);
    if dt <= 0.0 || u_t <= 0.0 || material.bulk_density_kg_m3 <= 0.0 {
        return (0.0, false);
    }

    let p_bed = material.p_deposit_bed;
    let p_bed_u32 = (p_bed.clamp(0.0, 1.0) * (u32::MAX as f64)) as u32;
    let p_bare_u32 = (material.p_deposit_bare.clamp(0.0, 1.0) * (u32::MAX as f64)) as u32;
    let mut fast_rng = FastStepRng::from_rng(rng);

    let inv_cell = 1.0 / cell_size;
    let inv_u_t = 1.0 / u_t;
    let mass_flux_coeff = material.bagnold_c
        * sqrt(material.grain_diameter_m / BAGNOLD_REFERENCE_DIAMETER_M)
        * (material.air_density_kg_m3 / material.gravity_m_s2);
    let vol_flux_coeff = mass_flux_coeff / material.bulk_density_kg_m3;
    let sx: isize = if wx >= 0.0 { 1 } else { -1 };
    let sz: isize = if wz >= 0.0 { 1 } else { -1 };
    let x_major = wx.abs() >= wz.abs();
    let has_obstacles = obstacles.iter().any(|&o| o > 0.0);

    let mut flux_sum = 0.0;
    let mut any_moved = false;

    for iz in 0..nz {
        let row = iz * nx;
        let up_z_row = if !x_major {
            match boundary {
                BoundaryMode::Periodic => Some(wrap_axis(iz as isize - sz, nz) * nx),
                BoundaryMode::Closed => {
                    let uz = iz as isize - sz;
                    if uz >= 0 && (uz as usize) < nz {
                        Some((uz as usize) * nx)
                    } else {
                        None
                    }
                }
            }
        } else {
            None
        };

        for ix in 0..nx {
            let idx = row + ix;
            if in_shadow[idx] != 0 || (has_obstacles && obstacles[idx] > 0.0) {
                continue;
            }
            let h_loose = sand[idx];
            if h_loose <= 1e-12 {
                continue;
            }
            let us = u_star[idx];
            if us < u_t {
                continue;
            }

            let u3 = us * us * us;
            let q_v = vol_flux_coeff * u3;
            if q_v <= 0.0 {
                continue;
            }
            flux_sum += mass_flux_coeff * u3;

            let hop_cells = ((1.25 * us * inv_u_t + 0.5) as usize).clamp(1, 4);
            let hop_f = hop_cells as f64;

            let slope_boost = upwind_slope_boost(
                idx, row, ix, nx, sx, x_major, up_z_row, boundary, h_loose, inv_cell, bedrock, sand,
            );

            let target_slab = (q_v * dt * p_bed * slope_boost) / (hop_f * cell_size);
            let slab = target_slab.min(h_loose);
            if slab <= 1e-15 {
                continue;
            }

            let (dest, dx, dz) = trace_slab_landing(
                ix,
                iz,
                idx,
                nx,
                nz,
                wx * hop_f,
                wz * hop_f,
                p_bed_u32,
                p_bare_u32,
                has_obstacles,
                boundary,
                sand,
                obstacles,
                in_shadow,
                &mut fast_rng,
            );
            if dest != idx {
                deposit_with_splash(
                    idx,
                    dest,
                    dx,
                    dz,
                    slab,
                    nx,
                    nz,
                    has_obstacles,
                    boundary,
                    obstacles,
                    delta,
                );
                any_moved = true;
            }
        }
    }

    if any_moved {
        apply_transport_deltas(n, delta, sand, active_cells, in_active);
    }

    (flux_sum / (n as f64), any_moved)
}
