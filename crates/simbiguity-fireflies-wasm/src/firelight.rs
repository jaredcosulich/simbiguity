//! Cluster firelight extraction for the 3D firefly meadow.
//!
//! Evaluates peak flash intensity and local Kuramoto order across an 8×8 coarse
//! grid covering the meadow, applies 3×3 non-maximum suppression, and emits up
//! to [`MAX_FIRELIGHTS`] (7) spherical point lights at the winning clusters'
//! flash-weighted centroids without heap allocation on warm frames.

use std::vec::Vec;

use simbiguity_math::{float, Vec3};
use simbiguity_render::LightSource;
use simbiguity_rhythms::Swarm;

use crate::glow::{FIRELIGHT_RADIUS_M, FIRELIGHT_RANGE_M, MAX_FIRELIGHTS};

const GRID: usize = 8;
const CELLS: usize = GRID * GRID;
const QUERY_Y: f64 = 1.1;
const MIN_INTENSITY: f64 = 0.08;

struct GridMetrics {
    half: f64,
    cell: f64,
    inv_cell: f64,
    query_r: f64,
    r2: f64,
}

impl GridMetrics {
    #[inline]
    fn new(field_size: f64) -> Self {
        let half = 0.5 * field_size;
        let cell = field_size / GRID as f64;
        let inv_cell = 1.0 / cell;
        let query_r = cell * 0.85;
        let r2 = query_r * query_r;
        Self {
            half,
            cell,
            inv_cell,
            query_r,
            r2,
        }
    }

    #[inline]
    fn cell_span(&self, coord: f64) -> (usize, usize) {
        let lo = (float::floor((coord + self.half - self.query_r) * self.inv_cell) as isize)
            .clamp(0, (GRID - 1) as isize) as usize;
        let hi = (float::floor((coord + self.half + self.query_r) * self.inv_cell) as isize)
            .clamp(0, (GRID - 1) as isize) as usize;
        (lo, hi)
    }

    #[inline]
    fn cell_center(&self, idx: usize) -> f64 {
        -self.half + (idx as f64 + 0.5) * self.cell
    }
}

/// Pass 1: scatters each glowing firefly into only the grid cells within
/// `m.query_r`, returning per-cell peak flash intensity and whether any cell
/// reached `MIN_INTENSITY`.
fn scatter_cell_peaks(
    positions: &[Vec3],
    flashes: &[f64],
    m: &GridMetrics,
) -> ([f64; CELLS], bool) {
    let mut grid_intensity = [0.0f64; CELLS];
    let mut any_active = false;

    for (&p, &f) in positions.iter().zip(flashes.iter()) {
        if !f.is_finite() || f <= 0.0 || !p.is_finite() {
            continue;
        }
        let dy = p.y - QUERY_Y;
        let dy2 = dy * dy;
        if dy2 > m.r2 {
            continue;
        }
        let (gx_lo, gx_hi) = m.cell_span(p.x);
        let (gz_lo, gz_hi) = m.cell_span(p.z);

        for gz in gz_lo..=gz_hi {
            let dz = p.z - m.cell_center(gz);
            let dz2 = dz * dz + dy2;
            if dz2 > m.r2 {
                continue;
            }
            for gx in gx_lo..=gx_hi {
                let dx = p.x - m.cell_center(gx);
                if dx * dx + dz2 <= m.r2 {
                    let idx = gz * GRID + gx;
                    if f > grid_intensity[idx] {
                        grid_intensity[idx] = f;
                        if f >= MIN_INTENSITY {
                            any_active = true;
                        }
                    }
                }
            }
        }
    }

    (grid_intensity, any_active)
}

/// Pass 2: computes local Kuramoto order only for active cells, evaluating
/// `sin_cos(phase * TAU)` at most once per contributing firefly, and combines
/// peak intensity with coherence into `grid_score`.
fn score_active_cells(
    positions: &[Vec3],
    phases: &[f64],
    grid_intensity: &[f64; CELLS],
    m: &GridMetrics,
) -> [f64; CELLS] {
    let mut sum_sin = [0.0f64; CELLS];
    let mut sum_cos = [0.0f64; CELLS];
    let mut count = [0usize; CELLS];

    for (&p, &phi) in positions.iter().zip(phases.iter()) {
        if !p.is_finite() {
            continue;
        }
        let dy = p.y - QUERY_Y;
        let dy2 = dy * dy;
        if dy2 > m.r2 {
            continue;
        }
        let (gx_lo, gx_hi) = m.cell_span(p.x);
        let (gz_lo, gz_hi) = m.cell_span(p.z);

        let mut sc: Option<(f64, f64)> = None;
        for gz in gz_lo..=gz_hi {
            let dz = p.z - m.cell_center(gz);
            let dz2 = dz * dz + dy2;
            if dz2 > m.r2 {
                continue;
            }
            for gx in gx_lo..=gx_hi {
                let idx = gz * GRID + gx;
                if grid_intensity[idx] < MIN_INTENSITY {
                    continue;
                }
                let dx = p.x - m.cell_center(gx);
                if dx * dx + dz2 <= m.r2 {
                    let (s, c) =
                        *sc.get_or_insert_with(|| float::sin_cos(phi * core::f64::consts::TAU));
                    sum_sin[idx] += s;
                    sum_cos[idx] += c;
                    count[idx] += 1;
                }
            }
        }
    }

    let mut grid_score = [0.0f64; CELLS];
    for idx in 0..CELLS {
        let intensity = grid_intensity[idx];
        if intensity >= MIN_INTENSITY {
            let order = if count[idx] > 0 {
                let inv = 1.0 / (count[idx] as f64);
                let re = sum_cos[idx] * inv;
                let im = sum_sin[idx] * inv;
                float::sqrt(re * re + im * im)
            } else {
                0.0
            };
            // Prefer coherent bright clusters while keeping strong flashes lit.
            grid_score[idx] = intensity * (0.65 + 0.35 * order);
        }
    }
    grid_score
}

/// Applies 3×3 non-maximum suppression over `grid_score` and returns up to
/// [`MAX_FIRELIGHTS`] winning `(score, gx, gz)` peaks in deterministic order.
fn select_top_cluster_peaks(
    grid_score: &[f64; CELLS],
) -> ([(f64, usize, usize); MAX_FIRELIGHTS], usize) {
    let mut top: [(f64, usize, usize); MAX_FIRELIGHTS] = [(0.0, 0, 0); MAX_FIRELIGHTS];
    let mut top_len: usize = 0;

    for gz in 0..GRID {
        for gx in 0..GRID {
            let idx = gz * GRID + gx;
            let val = grid_score[idx];
            if val <= 0.0 || !is_local_maximum(grid_score, gx, gz, val) {
                continue;
            }
            let mut pos = top_len;
            while pos > 0
                && (val > top[pos - 1].0
                    || (val == top[pos - 1].0 && (gz, gx) < (top[pos - 1].2, top[pos - 1].1)))
            {
                if pos < MAX_FIRELIGHTS {
                    top[pos] = top[pos - 1];
                }
                pos -= 1;
            }
            if pos < MAX_FIRELIGHTS {
                top[pos] = (val, gx, gz);
                if top_len < MAX_FIRELIGHTS {
                    top_len += 1;
                }
            }
        }
    }

    (top, top_len)
}

#[inline]
fn is_local_maximum(grid_score: &[f64; CELLS], gx: usize, gz: usize, val: f64) -> bool {
    let idx = gz * GRID + gx;
    for dz in -1isize..=1 {
        let nz = gz as isize + dz;
        if !(0..GRID as isize).contains(&nz) {
            continue;
        }
        for dx in -1isize..=1 {
            if dx == 0 && dz == 0 {
                continue;
            }
            let nx = gx as isize + dx;
            if !(0..GRID as isize).contains(&nx) {
                continue;
            }
            let n_idx = (nz as usize) * GRID + (nx as usize);
            let n_val = grid_score[n_idx];
            if n_val > val || (n_val == val && n_idx < idx) {
                return false;
            }
        }
    }
    true
}

/// Pass 3: computes flash-weighted centroids for the winning clusters in a
/// single pass over glowing fireflies and appends their point lights to `out`.
fn emit_cluster_lights(
    positions: &[Vec3],
    flashes: &[f64],
    grid_intensity: &[f64; CELLS],
    top: &[(f64, usize, usize)],
    m: &GridMetrics,
    color: [f32; 3],
    out: &mut Vec<LightSource>,
) {
    let top_len = top.len();
    let mut centers = [Vec3::ZERO; MAX_FIRELIGHTS];
    for (t, &(_, gx, gz)) in top.iter().enumerate() {
        centers[t] = Vec3::new(m.cell_center(gx), QUERY_Y, m.cell_center(gz));
    }
    let mut weight_sums = [0.0f64; MAX_FIRELIGHTS];
    let mut weighted_pos = [Vec3::ZERO; MAX_FIRELIGHTS];

    for (&p, &f) in positions.iter().zip(flashes.iter()) {
        if f <= 0.05 {
            continue;
        }
        for t in 0..top_len {
            let d = p - centers[t];
            if d.x * d.x + d.z * d.z <= m.r2 {
                weight_sums[t] += f;
                weighted_pos[t] += p * f;
            }
        }
    }

    for (t, &(_, gx, gz)) in top.iter().enumerate() {
        let weight_sum = weight_sums[t];
        let centroid = if weight_sum > 1e-6 {
            weighted_pos[t] * (1.0 / weight_sum)
        } else {
            centers[t]
        };

        // Luminous flux scales from summed flash so synchronous clusters cast
        // warm yellow-green light across nearby moonlit grass tips (~0.1–1.0 lx).
        let flux_driver = weight_sum.max(grid_intensity[gz * GRID + gx]);
        let raw_lumens = flux_driver * 2.4;
        let lumens = crate::terrain::clamp_f64(raw_lumens, 0.8, 45.0);
        out.push(LightSource::sphere(
            centroid,
            FIRELIGHT_RADIUS_M,
            lumens,
            FIRELIGHT_RANGE_M,
            color,
        ));
    }
}

/// Precomputes the 64-bit `(cell_mask_3d, cell_mask_xz)` grid-membership
/// bitmasks for one firefly position `p` over the 8×8 cluster grid.
///
/// Bit `gz * 8 + gx` is set in `cell_mask_3d` iff `p` lies within `query_r`
/// in 3D of cell `(gx, gz)`, and set in `cell_mask_xz` iff `p` lies within
/// `query_r` in XZ of cell `(gx, gz)`.
#[inline]
pub(crate) fn firefly_cell_masks(p: Vec3, field_size: f64) -> (u64, u64) {
    if !p.is_finite() || !field_size.is_finite() || field_size <= 0.0 {
        return (0, 0);
    }
    let m = GridMetrics::new(field_size);
    let dy = p.y - QUERY_Y;
    let dy2 = dy * dy;
    let (gx_lo, gx_hi) = m.cell_span(p.x);
    let (gz_lo, gz_hi) = m.cell_span(p.z);

    let mut mask_3d = 0u64;
    let mut mask_xz = 0u64;
    for gz in gz_lo..=gz_hi {
        let dz = p.z - m.cell_center(gz);
        let dz_sq = dz * dz;
        let dz2_3d = dz_sq + dy2;
        for gx in gx_lo..=gx_hi {
            let dx = p.x - m.cell_center(gx);
            let dx_sq = dx * dx;
            let bit = 1u64 << (gz * GRID + gx);
            if dx_sq + dz_sq <= m.r2 {
                mask_xz |= bit;
            }
            if dy2 <= m.r2 && dz2_3d <= m.r2 && dx_sq + dz2_3d <= m.r2 {
                mask_3d |= bit;
            }
        }
    }
    (mask_3d, mask_xz)
}

/// Extracts up to [`MAX_FIRELIGHTS`] (7) spherical point lights from `swarm`
/// using precomputed per-firefly 64-bit cell masks (`cell_masks_3d`,
/// `cell_masks_xz`), skipping per-frame grid-span and distance recomputation
/// while producing bit-identical lights to [`firelight_into`].
pub(crate) fn firelight_into_cached(
    swarm: &Swarm,
    field_size: f64,
    color: [f32; 3],
    cell_masks_3d: &[u64],
    cell_masks_xz: &[u64],
    out: &mut Vec<LightSource>,
) {
    out.clear();
    if swarm.is_empty() || !field_size.is_finite() || field_size <= 0.0 {
        return;
    }

    let metrics = GridMetrics::new(field_size);
    let positions = swarm.positions();
    let flashes = swarm.flashes();
    let phases = swarm.phases();

    // Pass 1: peak flash intensity per cell using cached 3D membership masks.
    let mut grid_intensity = [0.0f64; CELLS];
    let mut active_mask = 0u64;
    for (&f, &mask) in flashes.iter().zip(cell_masks_3d.iter()) {
        if !f.is_finite() || f <= 0.0 || mask == 0 {
            continue;
        }
        let mut m = mask;
        while m != 0 {
            let idx = m.trailing_zeros() as usize;
            m &= m - 1;
            if f > grid_intensity[idx] {
                grid_intensity[idx] = f;
                if f >= MIN_INTENSITY {
                    active_mask |= 1u64 << idx;
                }
            }
        }
    }
    if active_mask == 0 {
        return;
    }

    // Pass 2: local Kuramoto order only for active cells.
    let mut sum_sin = [0.0f64; CELLS];
    let mut sum_cos = [0.0f64; CELLS];
    let mut count = [0usize; CELLS];
    for (&phi, &mask) in phases.iter().zip(cell_masks_3d.iter()) {
        let mut m = mask & active_mask;
        if m == 0 {
            continue;
        }
        let (s, c) = float::sin_cos(phi * core::f64::consts::TAU);
        while m != 0 {
            let idx = m.trailing_zeros() as usize;
            m &= m - 1;
            sum_sin[idx] += s;
            sum_cos[idx] += c;
            count[idx] += 1;
        }
    }

    let mut grid_score = [0.0f64; CELLS];
    let mut am = active_mask;
    while am != 0 {
        let idx = am.trailing_zeros() as usize;
        am &= am - 1;
        let intensity = grid_intensity[idx];
        let order = if count[idx] > 0 {
            let inv = 1.0 / (count[idx] as f64);
            let re = sum_cos[idx] * inv;
            let im = sum_sin[idx] * inv;
            float::sqrt(re * re + im * im)
        } else {
            0.0
        };
        grid_score[idx] = intensity * (0.65 + 0.35 * order);
    }

    let (top, top_len) = select_top_cluster_peaks(&grid_score);
    if top_len == 0 {
        return;
    }

    // Pass 3: flash-weighted centroids for winning clusters filtered by cached XZ masks.
    let mut centers = [Vec3::ZERO; MAX_FIRELIGHTS];
    let mut top_bits = [0u64; MAX_FIRELIGHTS];
    let mut top_union = 0u64;
    for (t, &(_, gx, gz)) in top[..top_len].iter().enumerate() {
        centers[t] = Vec3::new(metrics.cell_center(gx), QUERY_Y, metrics.cell_center(gz));
        let bit = 1u64 << (gz * GRID + gx);
        top_bits[t] = bit;
        top_union |= bit;
    }

    let mut weight_sums = [0.0f64; MAX_FIRELIGHTS];
    let mut weighted_pos = [Vec3::ZERO; MAX_FIRELIGHTS];
    for ((&p, &f), &xz_mask) in positions
        .iter()
        .zip(flashes.iter())
        .zip(cell_masks_xz.iter())
    {
        if f <= 0.05 || (xz_mask & top_union) == 0 {
            continue;
        }
        for t in 0..top_len {
            if (xz_mask & top_bits[t]) != 0 {
                weight_sums[t] += f;
                weighted_pos[t] += p * f;
            }
        }
    }

    for (t, &(_, gx, gz)) in top[..top_len].iter().enumerate() {
        let weight_sum = weight_sums[t];
        let centroid = if weight_sum > 1e-6 {
            weighted_pos[t] * (1.0 / weight_sum)
        } else {
            centers[t]
        };
        let flux_driver = weight_sum.max(grid_intensity[gz * GRID + gx]);
        let raw_lumens = flux_driver * 2.4;
        let lumens = crate::terrain::clamp_f64(raw_lumens, 0.8, 45.0);
        out.push(LightSource::sphere(
            centroid,
            FIRELIGHT_RADIUS_M,
            lumens,
            FIRELIGHT_RANGE_M,
            color,
        ));
    }
}

/// Extracts up to [`MAX_FIRELIGHTS`] (7) spherical point lights from the brightest
/// flashing clusters in `swarm`, writing into caller-owned `out` without heap
/// allocation once `out.capacity() >= MAX_FIRELIGHTS`.
pub(crate) fn firelight_into(
    swarm: &Swarm,
    field_size: f64,
    color: [f32; 3],
    out: &mut Vec<LightSource>,
) {
    out.clear();
    if swarm.is_empty() || !field_size.is_finite() || field_size <= 0.0 {
        return;
    }

    let metrics = GridMetrics::new(field_size);
    let positions = swarm.positions();
    let flashes = swarm.flashes();

    let (grid_intensity, any_active) = scatter_cell_peaks(positions, flashes, &metrics);
    if !any_active {
        return;
    }

    let grid_score = score_active_cells(positions, swarm.phases(), &grid_intensity, &metrics);
    let (top, top_len) = select_top_cluster_peaks(&grid_score);
    if top_len == 0 {
        return;
    }

    emit_cluster_lights(
        positions,
        flashes,
        &grid_intensity,
        &top[..top_len],
        &metrics,
        color,
        out,
    );
}
