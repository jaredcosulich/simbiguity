//! Werner (1995) cellular aeolian dune transport: O(N) upwind-swept 15° lee
//! shadow zones, exact mass-conserving stochastic slab hopping, and active-queue
//! D8 angle-of-repose avalanching.

use alloc::vec::Vec;

use simbiguity_core::Rng;
#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::float::atan;
use simbiguity_math::float::sqrt;

use crate::transport::{
    threshold_friction_velocity, GrainMaterial, BAGNOLD_REFERENCE_DIAMETER_M, TAN_SHADOW_ANGLE,
};

pub use crate::avalanche::{max_slope_deg, relax_repose};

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
struct FastStepRng(u64);

impl FastStepRng {
    #[inline]
    fn from_rng(rng: &mut Rng) -> Self {
        Self(rng.next_u64() | 1)
    }

    #[inline]
    fn next_u32(&mut self) -> u32 {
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
fn wrap_axis(v: isize, len: usize) -> usize {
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
            let slope_boost = match upwind_idx {
                Some(u_idx) => {
                    let h_here = bedrock[idx] + h_loose;
                    let h_up = bedrock[u_idx] + sand[u_idx];
                    let s = ((h_here - h_up) * inv_cell).clamp(-0.25, 0.25);
                    1.0 + 0.6 * s
                }
                None => 1.0,
            };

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

    (flux_sum / (n as f64), any_moved)
}

/// Fast 1D shadow-zone sweep for flat bedrock, no obstacles, and cardinal X wind:
/// reads only `sand`, writes `in_shadow` (and uses `shadow_buf` only for periodic wrap).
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

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
#[inline]
fn compute_row_hops_pos_x_periodic(
    nx: usize,
    hop_cells: usize,
    inv_cell: f64,
    base_slab: f64,
    p_bed_u32: u32,
    p_bare_u32: u32,
    cdf_bed: &[u32; 7],
    sand_row: &[f64],
    shadow_row: &[u8],
    rem_row: &mut [f64],
    land_row: &mut [f64],
    fast_rng: &mut FastStepRng,
) -> (usize, bool) {
    land_row.fill(0.0);
    const MAX_BOUNCES: usize = 8;

    // Fast branchless geometric-CDF path when the row has no shadowed cells and
    // uniform sand cover (> 1e-9 everywhere): exact truncated Geometric(p_bed)
    // bounce distribution in one PRNG draw and zero branch mispredictions.
    let no_shadow = !shadow_row.iter().any(|&s| s != 0);
    if no_shadow && nx > MAX_BOUNCES * hop_cells && !sand_row.iter().any(|&h| h <= 1e-9) {
        let mut prev_h = sand_row[nx - 1];
        let mut moved = false;
        let [c0, c1, c2, c3, c4, c5, c6] = *cdf_bed;
        for ix in 0..nx {
            let h_loose = sand_row[ix];
            let hu = prev_h;
            prev_h = h_loose;
            let slope = ((h_loose - hu) * inv_cell).clamp(-0.25, 0.25);
            let slab = (base_slab * (1.0 + 0.6 * slope)).min(h_loose);
            if slab <= 1e-15 {
                rem_row[ix] = 0.0;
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
        return (nx, moved);
    }

    let mut active = 0usize;
    let mut moved = false;
    let mut prev_h = sand_row[nx - 1];

    for ix in 0..nx {
        let h_loose = sand_row[ix];
        let hu = prev_h;
        prev_h = h_loose;
        if shadow_row[ix] != 0 || h_loose <= 1e-12 {
            rem_row[ix] = 0.0;
            continue;
        }
        active += 1;

        let slope_boost = 1.0 + 0.6 * ((h_loose - hu) * inv_cell).clamp(-0.25, 0.25);
        let slab = (base_slab * slope_boost).min(h_loose);
        if slab <= 1e-15 {
            rem_row[ix] = 0.0;
            continue;
        }

        let mut lx = ix;
        for bounce in 0..MAX_BOUNCES {
            lx += hop_cells;
            if lx >= nx {
                lx -= nx;
            }
            if shadow_row[lx] != 0 || bounce + 1 == MAX_BOUNCES {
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
        } else {
            rem_row[ix] = 0.0;
        }
    }
    (active, moved)
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
#[inline]
fn apply_row_splash_and_shadow_pos_x_periodic(
    nx: usize,
    drop: f64,
    l_prev: &[f64],
    l_curr: &[f64],
    l_next: &[f64],
    r_curr: &[f64],
    s_curr: &mut [f64],
    sh_curr: &mut [u8],
    max_abs_delta: &mut f64,
    vol_sum: &mut f64,
    max_h: &mut f64,
) -> usize {
    // 5-point splash + sand update (peeled boundaries so 1..(nx-1) auto-vectorizes).
    {
        let gain = 0.68 * l_curr[0] + 0.08 * (l_curr[nx - 1] + l_curr[1] + l_prev[0] + l_next[0]);
        let d = gain - r_curr[0];
        let abs_d = d.abs();
        if abs_d > *max_abs_delta {
            *max_abs_delta = abs_d;
        }
        let next = (s_curr[0] + d).max(0.0);
        s_curr[0] = next;
        *vol_sum += next;
        if next > *max_h {
            *max_h = next;
        }
    }
    for ix in 1..(nx - 1) {
        let gain =
            0.68 * l_curr[ix] + 0.08 * (l_curr[ix - 1] + l_curr[ix + 1] + l_prev[ix] + l_next[ix]);
        let d = gain - r_curr[ix];
        let abs_d = d.abs();
        if abs_d > *max_abs_delta {
            *max_abs_delta = abs_d;
        }
        let next = (s_curr[ix] + d).max(0.0);
        s_curr[ix] = next;
        *vol_sum += next;
        if next > *max_h {
            *max_h = next;
        }
    }
    {
        let last = nx - 1;
        let gain = 0.68 * l_curr[last]
            + 0.08 * (l_curr[last - 1] + l_curr[0] + l_prev[last] + l_next[last]);
        let d = gain - r_curr[last];
        let abs_d = d.abs();
        if abs_d > *max_abs_delta {
            *max_abs_delta = abs_d;
        }
        let next = (s_curr[last] + d).max(0.0);
        s_curr[last] = next;
        *vol_sum += next;
        if next > *max_h {
            *max_h = next;
        }
    }

    // Immediate 1D shadow scan while `s_curr` is hot in L1 cache.
    let mut shadowed = 0usize;
    let mut ray_h = f64::NEG_INFINITY;
    for ix in 0..nx {
        let surf_h = s_curr[ix];
        let next_ray = ray_h - drop;
        if next_ray > surf_h + 1e-9 {
            sh_curr[ix] = 1;
            ray_h = next_ray;
            shadowed += 1;
        } else {
            sh_curr[ix] = 0;
            ray_h = surf_h;
        }
    }
    for ix in 0..nx {
        let next_ray = ray_h - drop;
        if next_ray <= s_curr[ix] + 1e-9 {
            break;
        }
        if sh_curr[ix] == 0 {
            sh_curr[ix] = 1;
            shadowed += 1;
        }
        ray_h = next_ray;
    }
    shadowed
}

#[cfg(not(target_arch = "wasm32"))]
#[inline]
fn accumulate_row_pair_slope_periodic(
    nx: usize,
    s_top: &[f64],
    s_bot: &[f64],
    max_card_diff: &mut f64,
    max_diag_diff: &mut f64,
) {
    let mut mc = *max_card_diff;
    let mut md = *max_diag_diff;

    for ix in 1..(nx - 1) {
        let hi = s_top[ix];
        let d_e = (hi - s_top[ix + 1]).abs();
        let d_s = (hi - s_bot[ix]).abs();
        let d_se = (hi - s_bot[ix + 1]).abs();
        let d_sw = (hi - s_bot[ix - 1]).abs();
        mc = mc.max(d_e.max(d_s));
        md = md.max(d_se.max(d_sw));
    }
    // Periodic wrap columns 0 and nx - 1.
    let h0 = s_top[0];
    mc = mc.max((h0 - s_top[1]).abs().max((h0 - s_bot[0]).abs()));
    md = md.max((h0 - s_bot[1]).abs().max((h0 - s_bot[nx - 1]).abs()));

    let hl = s_top[nx - 1];
    mc = mc.max((hl - s_top[0]).abs().max((hl - s_bot[nx - 1]).abs()));
    md = md.max((hl - s_bot[0]).abs().max((hl - s_bot[nx - 2]).abs()));

    *max_card_diff = mc;
    *max_diag_diff = md;
}

/// Fast-path Werner slab transport for flat bedrock, zero obstacles, uniform
/// `u*`, and cardinal X-aligned wind (`wz == 0`).
///
/// Streams row-local landing/removal buffers inside L1 cache when periodic `+X`
/// wind applies, fusing splash, sand update, shadow scan, and max-slope
/// measurement into a single pass over `sand`.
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
    in_shadow: &mut [u8],
    sand: &mut [f64],
    removed_buf: &mut [f64],
    landed_buf: &mut [f64],
    rng: &mut Rng,
) -> FlatXStepResult {
    let n = nx * nz;
    let u_t = threshold_friction_velocity(material);
    if dt <= 0.0 || u_t <= 0.0 || us < u_t || material.bulk_density_kg_m3 <= 0.0 {
        return FlatXStepResult {
            mean_flux: 0.0,
            moved: false,
            max_abs_delta: 0.0,
            vol_sum: 0.0,
            max_h: 0.0,
            shadowed_count: None,
            max_slope_deg: None,
        };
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
    let mut active_count = 0usize;
    let mut any_moved = false;
    const MAX_BOUNCES: usize = 8;

    // L1-streaming fused path for periodic +X wind (common 256x256 benchmark path):
    // keeps landing/removal row slices in ~14 KB L1 cache and fuses splash, shadow
    // scan, and D8 slope measurement into a single sweep over `sand`.
    #[cfg(not(target_arch = "wasm32"))]
    if pos_x && periodic && nx >= 2 && nz >= 5 && nx > hop_cells && wx.abs() > 1e-12 {
        let drop = (cell_size / wx.abs()) * TAN_SHADOW_ANGLE;
        let q = (1.0 - p_bed.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        let mut cdf_bed = [0u32; 7];
        let mut surv = 1.0_f64;
        for slot in &mut cdf_bed {
            surv *= q;
            *slot = ((1.0 - surv) * (u32::MAX as f64)) as u32;
        }
        let (land_0, rest_l) = landed_buf.split_at_mut(nx);
        let (land_1, rest_l) = rest_l.split_at_mut(nx);
        let (slot_a, rest_l) = rest_l.split_at_mut(nx);
        let (slot_b, rest_l) = rest_l.split_at_mut(nx);
        let slot_c = &mut rest_l[..nx];

        let (rem_0, rest_r) = removed_buf.split_at_mut(nx);
        let (mut r_curr, rest_r) = rest_r.split_at_mut(nx);
        let mut r_next = &mut rest_r[..nx];

        let (a0, m0) = compute_row_hops_pos_x_periodic(
            nx,
            hop_cells,
            inv_cell,
            base_slab,
            p_bed_u32,
            p_bare_u32,
            &cdf_bed,
            &sand[..nx],
            &in_shadow[..nx],
            rem_0,
            land_0,
            &mut fast_rng,
        );
        active_count += a0;
        any_moved |= m0;

        let (a1, m1) = compute_row_hops_pos_x_periodic(
            nx,
            hop_cells,
            inv_cell,
            base_slab,
            p_bed_u32,
            p_bare_u32,
            &cdf_bed,
            &sand[nx..(2 * nx)],
            &in_shadow[nx..(2 * nx)],
            r_curr,
            land_1,
            &mut fast_rng,
        );
        active_count += a1;
        any_moved |= m1;

        slot_a.copy_from_slice(land_0);
        slot_b.copy_from_slice(land_1);
        let mut l_prev: &mut [f64] = slot_a;
        let mut l_curr: &mut [f64] = slot_b;
        let mut l_next: &mut [f64] = slot_c;

        let mut max_abs_delta = 0.0f64;
        let mut vol_sum = 0.0f64;
        let mut max_h = 0.0f64;
        let mut shadowed_total = 0usize;
        let mut max_card_diff = 0.0f64;
        let mut max_diag_diff = 0.0f64;

        for iz in 1..(nz - 1) {
            let next_row = (iz + 1) * nx;
            let (ai, mi) = compute_row_hops_pos_x_periodic(
                nx,
                hop_cells,
                inv_cell,
                base_slab,
                p_bed_u32,
                p_bare_u32,
                &cdf_bed,
                &sand[next_row..(next_row + nx)],
                &in_shadow[next_row..(next_row + nx)],
                r_next,
                l_next,
                &mut fast_rng,
            );
            active_count += ai;
            any_moved |= mi;

            let row = iz * nx;
            shadowed_total += apply_row_splash_and_shadow_pos_x_periodic(
                nx,
                drop,
                l_prev,
                l_curr,
                l_next,
                r_curr,
                &mut sand[row..(row + nx)],
                &mut in_shadow[row..(row + nx)],
                &mut max_abs_delta,
                &mut vol_sum,
                &mut max_h,
            );
            if iz >= 2 {
                accumulate_row_pair_slope_periodic(
                    nx,
                    &sand[(row - nx)..row],
                    &sand[row..(row + nx)],
                    &mut max_card_diff,
                    &mut max_diag_diff,
                );
            }

            core::mem::swap(&mut l_prev, &mut l_curr);
            core::mem::swap(&mut l_curr, &mut l_next);
            core::mem::swap(&mut r_curr, &mut r_next);
        }

        // Update final row nz - 1 using (land_{nz-2}, land_{nz-1}, land_0).
        let last_row = (nz - 1) * nx;
        shadowed_total += apply_row_splash_and_shadow_pos_x_periodic(
            nx,
            drop,
            l_prev,
            l_curr,
            land_0,
            r_curr,
            &mut sand[last_row..(last_row + nx)],
            &mut in_shadow[last_row..(last_row + nx)],
            &mut max_abs_delta,
            &mut vol_sum,
            &mut max_h,
        );
        accumulate_row_pair_slope_periodic(
            nx,
            &sand[(last_row - nx)..last_row],
            &sand[last_row..(last_row + nx)],
            &mut max_card_diff,
            &mut max_diag_diff,
        );

        // Update row 0 using (land_{nz-1}, land_0, land_1).
        shadowed_total += apply_row_splash_and_shadow_pos_x_periodic(
            nx,
            drop,
            l_curr,
            land_0,
            land_1,
            rem_0,
            &mut sand[..nx],
            &mut in_shadow[..nx],
            &mut max_abs_delta,
            &mut vol_sum,
            &mut max_h,
        );
        accumulate_row_pair_slope_periodic(
            nx,
            &sand[last_row..(last_row + nx)],
            &sand[..nx],
            &mut max_card_diff,
            &mut max_diag_diff,
        );
        accumulate_row_pair_slope_periodic(
            nx,
            &sand[..nx],
            &sand[nx..(2 * nx)],
            &mut max_card_diff,
            &mut max_diag_diff,
        );

        let mean_flux = (active_count as f64 * mass_flux) / (n as f64);
        let inv_diag = core::f64::consts::FRAC_1_SQRT_2 * inv_cell;
        let max_tan = (max_card_diff * inv_cell).max(max_diag_diff * inv_diag);
        let slope_deg = atan(max_tan).to_degrees();
        return FlatXStepResult {
            mean_flux,
            moved: any_moved,
            max_abs_delta,
            vol_sum,
            max_h,
            shadowed_count: Some(shadowed_total),
            max_slope_deg: Some(slope_deg),
        };
    }

    landed_buf.fill(0.0);
    removed_buf.fill(0.0);
    let use_periodic_pos_x_cdf =
        pos_x && periodic && nx >= 2 && nz >= 5 && nx > MAX_BOUNCES * hop_cells && wx.abs() > 1e-12;
    let mut cdf_bed = [0u32; 7];
    if use_periodic_pos_x_cdf {
        let q = (1.0 - p_bed.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        let mut surv = 1.0_f64;
        for slot in &mut cdf_bed {
            surv *= q;
            *slot = ((1.0 - surv) * (u32::MAX as f64)) as u32;
        }
    }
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
            let mut prev_h = sand_row[nx - 1];
            let [c0, c1, c2, c3, c4, c5, c6] = cdf_bed;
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
                any_moved = true;
            }
            active_count += nx;
            continue;
        }

        for ix in 0..nx {
            if shadow_row[ix] != 0 {
                continue;
            }
            let h_loose = sand_row[ix];
            if h_loose <= 1e-12 {
                continue;
            }
            active_count += 1;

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
                any_moved = true;
            }
        }
    }

    let mean_flux = (active_count as f64 * mass_flux) / (n as f64);
    if !any_moved {
        return FlatXStepResult {
            mean_flux,
            moved: false,
            max_abs_delta: 0.0,
            vol_sum: 0.0,
            max_h: 0.0,
            shadowed_count: None,
            max_slope_deg: None,
        };
    }

    // Fused 5-point splash gather + sand height update + volume/max_h summary.
    let mut max_abs_delta = 0.0f64;
    let mut vol_sum = 0.0f64;
    let mut max_h = 0.0f64;

    if periodic {
        // Match the native L1-streaming fused row order (`1..nz`, then `0`) so
        // `vol_sum` accumulates bit-identically on native and wasm32.
        for iz in (1..nz).chain(core::iter::once(0)) {
            let row = iz * nx;
            let prev_row = if iz > 0 { row - nx } else { (nz - 1) * nx };
            let next_row = if iz + 1 < nz { row + nx } else { 0 };
            for ix in 0..nx {
                let idx = row + ix;
                let left = if ix > 0 { idx - 1 } else { row + nx - 1 };
                let right = if ix + 1 < nx { idx + 1 } else { row };
                let gain = 0.68 * landed_buf[idx]
                    + 0.08
                        * (landed_buf[left]
                            + landed_buf[right]
                            + landed_buf[prev_row + ix]
                            + landed_buf[next_row + ix]);
                let d = gain - removed_buf[idx];
                let abs_d = d.abs();
                if abs_d > max_abs_delta {
                    max_abs_delta = abs_d;
                }
                let next = (sand[idx] + d).max(0.0);
                sand[idx] = next;
                vol_sum += next;
                if next > max_h {
                    max_h = next;
                }
            }
        }
    } else {
        // Closed boundaries keep splash inside accessible neighbours.
        for iz in 0..nz {
            let row = iz * nx;
            let has_u = iz > 0;
            let has_d = iz + 1 < nz;
            for ix in 0..nx {
                let idx = row + ix;
                let has_l = ix > 0;
                let has_r = ix + 1 < nx;
                let nbr_count = usize::from(has_l)
                    + usize::from(has_r)
                    + usize::from(has_u)
                    + usize::from(has_d);
                let self_frac = 1.0 - 0.08 * (nbr_count as f64);
                let mut gain = self_frac * landed_buf[idx];
                if has_l {
                    gain += 0.08 * landed_buf[idx - 1];
                }
                if has_r {
                    gain += 0.08 * landed_buf[idx + 1];
                }
                if has_u {
                    gain += 0.08 * landed_buf[idx - nx];
                }
                if has_d {
                    gain += 0.08 * landed_buf[idx + nx];
                }
                let d = gain - removed_buf[idx];
                let abs_d = d.abs();
                if abs_d > max_abs_delta {
                    max_abs_delta = abs_d;
                }
                let next = (sand[idx] + d).max(0.0);
                sand[idx] = next;
                vol_sum += next;
                if next > max_h {
                    max_h = next;
                }
            }
        }
    }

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
