//! Stand-scale canopy light field combining top-down height-sorted Beer–Lambert
//! leaf-area extinction with the shared [`ShadowGrid`] for directional lateral
//! gap shading.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::forest::traits::{beer_lambert_light, clamp_f64, crown_leaf_area_m2, ForestTraits};
use crate::forest::ForestTree;
use crate::light::ShadowGrid;

/// Target horizontal cell width (metres) matching a single canopy-tree gap
/// footprint (JABOWA/SORTIE ~5–7 m patch scale).
const TARGET_CELL_M: f64 = 6.0;

/// Minimum and maximum horizontal grid cells per axis.
const MIN_GRID_DIM: usize = 6;
const MAX_GRID_DIM: usize = 16;

/// Number of vertical strata in the stand-scale [`ShadowGrid`].
const SHADOW_GRID_NY: usize = 10;

/// Stand-scale canopy light and basal-area competition grid.
#[derive(Debug, Clone)]
pub(crate) struct StandCanopy {
    pub extent: [f64; 2],
    pub nx: usize,
    pub nz: usize,
    pub cell_w: f64,
    pub cell_d: f64,
    pub cell_area_m2: f64,
    /// Cumulative LAI accumulated across each `(ix, iz)` horizontal cell.
    pub cell_lai: Vec<f64>,
    /// Forest-floor relative light `I / I_0 ∈ [0, 1]` per cell.
    pub floor_light: Vec<f64>,
    /// Maximum tree height (m) recorded in each cell.
    pub cell_max_height: Vec<f64>,
    /// Total living stem basal area (m²) in each cell.
    pub cell_basal_area: Vec<f64>,
    /// Living tree count in each cell.
    pub cell_stem_count: Vec<u32>,
    /// Stand-scale 3D shadow-voxel grid for directional lateral gap shading.
    pub shadow_grid: ShadowGrid,
    /// Reusable buffer of `(height_m, id, tree_idx)` for top-down sorting.
    order_buf: Vec<(f64, u32, usize)>,
}

impl StandCanopy {
    /// Allocates an empty canopy light grid covering `[0, extent[0]] × [0, extent[1]]`.
    pub fn new(extent: [f64; 2]) -> Self {
        let nx =
            (float::round(extent[0] / TARGET_CELL_M) as usize).clamp(MIN_GRID_DIM, MAX_GRID_DIM);
        let nz =
            (float::round(extent[1] / TARGET_CELL_M) as usize).clamp(MIN_GRID_DIM, MAX_GRID_DIM);
        let cell_w = extent[0] / nx as f64;
        let cell_d = extent[1] / nz as f64;
        let voxel_size = (0.5 * (cell_w + cell_d)).max(1.0);
        let n_cells = nx * nz;
        Self {
            extent,
            nx,
            nz,
            cell_w,
            cell_d,
            cell_area_m2: (cell_w * cell_d).max(1e-6),
            cell_lai: vec![0.0; n_cells],
            floor_light: vec![1.0; n_cells],
            cell_max_height: vec![0.0; n_cells],
            cell_basal_area: vec![0.0; n_cells],
            cell_stem_count: vec![0; n_cells],
            shadow_grid: ShadowGrid::new(Vec3::ZERO, voxel_size, nx, SHADOW_GRID_NY, nz),
            order_buf: Vec::new(),
        }
    }

    #[inline]
    pub fn cell_index(&self, ix: usize, iz: usize) -> usize {
        ix + self.nx * iz
    }

    #[inline]
    pub fn position_to_cell(&self, x: f64, z: f64) -> (usize, usize) {
        let fx = float::floor(x / self.cell_w) as isize;
        let fz = float::floor(z / self.cell_d) as isize;
        let ix = fx.max(0).min((self.nx - 1) as isize) as usize;
        let iz = fz.max(0).min((self.nz - 1) as isize) as usize;
        (ix, iz)
    }

    /// Recomputes Beer–Lambert overhead light for every living tree via a
    /// top-down height-sorted sweep, updates cell floor light and basal-area
    /// totals, and populates the stand-scale [`ShadowGrid`] for directional
    /// lateral shading around canopy gaps.
    pub fn evaluate_stand(&mut self, trees: &mut [ForestTree], extinction_k: f64, light_dir: Vec3) {
        self.cell_lai.fill(0.0);
        self.cell_max_height.fill(0.0);
        self.cell_basal_area.fill(0.0);
        self.cell_stem_count.fill(0);

        self.order_buf.clear();
        self.order_buf.reserve(trees.len());
        for (idx, t) in trees.iter().enumerate() {
            self.order_buf.push((t.height_m, t.id, idx));
            let (ix, iz) = self.position_to_cell(t.position.x, t.position.z);
            let ci = self.cell_index(ix, iz);
            if t.height_m > self.cell_max_height[ci] {
                self.cell_max_height[ci] = t.height_m;
            }
            self.cell_basal_area[ci] += crate::forest::traits::stem_basal_area_m2(t.diameter_cm);
            self.cell_stem_count[ci] = self.cell_stem_count[ci].saturating_add(1);
        }

        // Tallest trees first; tie-break deterministically by ascending tree id.
        // Compact heapsort avoids pulling std's generic driftsort into WASM.
        heapsort_desc_height(&mut self.order_buf);

        let inv_cell_area = 1.0 / self.cell_area_m2;
        let lateral_threshold = 0.42 * self.cell_w.min(self.cell_d);

        // Top-down Beer–Lambert sweep: each tree sees the exact cumulative LAI
        // of all taller trees above its crown before depositing its own foliage.
        for i in 0..self.order_buf.len() {
            let tree_idx = self.order_buf[i].2;
            let t = &mut trees[tree_idx];
            let (ix, iz) = self.position_to_cell(t.position.x, t.position.z);
            let ci = self.cell_index(ix, iz);
            let traits = ForestTraits::for_species(t.species);
            let leaf_area = crown_leaf_area_m2(t.crown_radius_m, &traits);
            let d_lai = leaf_area * inv_cell_area;

            // Sample local overhead LAI strictly from taller trees above this
            // crown (never self-shading the canopy leader).
            let mut lai_above = self.cell_lai[ci];
            if t.crown_radius_m > lateral_threshold {
                let nb_avg = self.neighbour_mean_lai(ix, iz);
                lai_above = 0.75 * lai_above + 0.25 * nb_avg;
            }
            t.light = beer_lambert_light(extinction_k, lai_above);

            // Deposit this tree's leaf area across its crown footprint cells.
            if t.crown_radius_m <= lateral_threshold {
                self.cell_lai[ci] += d_lai;
            } else {
                let spill = clamp_f64(
                    (t.crown_radius_m / self.cell_w.min(self.cell_d)) * 0.45,
                    0.12,
                    0.60,
                );
                self.cell_lai[ci] += d_lai * (1.0 - spill);
                self.deposit_lateral_lai(ix, iz, d_lai * spill);
            }
        }

        // Populate stand-scale ShadowGrid from aggregated cell canopy tops
        // (O(nx * nz) regardless of tree count) for directional lateral shading.
        let voxel_size = (0.5 * (self.cell_w + self.cell_d)).max(1.0);
        let mut sg = ShadowGrid::new(Vec3::ZERO, voxel_size, self.nx, SHADOW_GRID_NY, self.nz);
        let height_scale = (SHADOW_GRID_NY as f64 * voxel_size) / 44.0;
        let cy_lo = voxel_size * 0.5;
        let cy_hi = (SHADOW_GRID_NY as f64 - 0.5) * voxel_size;
        for iz in 0..self.nz {
            for ix in 0..self.nx {
                let ci = self.cell_index(ix, iz);
                let lai = self.cell_lai[ci];
                if lai > 0.05 {
                    let cx = (ix as f64 + 0.5) * self.cell_w;
                    let cz = (iz as f64 + 0.5) * self.cell_d;
                    let cy =
                        clamp_f64(self.cell_max_height[ci] * 0.75 * height_scale, cy_lo, cy_hi);
                    sg.deposit_point(
                        Vec3::new(cx, cy, cz),
                        (extinction_k * lai * 0.35).min(2.2),
                        light_dir,
                    );
                }
            }
        }
        self.shadow_grid = sg;

        // Combine vertical Beer–Lambert transmission with mild lateral ShadowGrid
        // shading for forest-floor recruitment light and gap sunflecks.
        for iz in 0..self.nz {
            for ix in 0..self.nx {
                let ci = self.cell_index(ix, iz);
                let vertical = beer_lambert_light(extinction_k, self.cell_lai[ci]);
                let cx = (ix as f64 + 0.5) * self.cell_w;
                let cz = (iz as f64 + 0.5) * self.cell_d;
                let lateral = self
                    .shadow_grid
                    .exposure_at(Vec3::new(cx, voxel_size * 0.5, cz));
                // In an open gap (cell_lai ~ 0), surrounding tall crowns via ShadowGrid
                // still cast partial edge shade while leaving the gap centre bright.
                self.floor_light[ci] = clamp_f64(vertical * (0.78 + 0.22 * lateral), 0.0, 1.0);
            }
        }
    }

    fn neighbour_mean_lai(&self, ix: usize, iz: usize) -> f64 {
        let mut sum = 0.0;
        let mut count = 0.0;
        let offsets: [(isize, isize); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
        for (dx, dz) in offsets {
            let nx = ix as isize + dx;
            let nz = iz as isize + dz;
            if nx >= 0 && nz >= 0 && (nx as usize) < self.nx && (nz as usize) < self.nz {
                sum += self.cell_lai[self.cell_index(nx as usize, nz as usize)];
                count += 1.0;
            }
        }
        if count > 0.0 {
            sum / count
        } else {
            0.0
        }
    }

    fn deposit_lateral_lai(&mut self, ix: usize, iz: usize, total_spill: f64) {
        let mut n_valid = 0usize;
        let offsets: [(isize, isize); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
        for (dx, dz) in offsets {
            let nx = ix as isize + dx;
            let nz = iz as isize + dz;
            if nx >= 0 && nz >= 0 && (nx as usize) < self.nx && (nz as usize) < self.nz {
                n_valid += 1;
            }
        }
        if n_valid == 0 {
            let ci = self.cell_index(ix, iz);
            self.cell_lai[ci] += total_spill;
            return;
        }
        let share = total_spill / n_valid as f64;
        for (dx, dz) in offsets {
            let nx = ix as isize + dx;
            let nz = iz as isize + dz;
            if nx >= 0 && nz >= 0 && (nx as usize) < self.nx && (nz as usize) < self.nz {
                let ni = self.cell_index(nx as usize, nz as usize);
                self.cell_lai[ni] += share;
            }
        }
    }

    /// Cheap O(1) point query for relative light `I / I_0 ∈ [0, 1]` at world
    /// position `pos` (height `pos.y` above ground).
    pub fn light_at(&self, pos: Vec3, extinction_k: f64) -> f64 {
        let (ix, iz) = self.position_to_cell(pos.x, pos.z);
        let ci = self.cell_index(ix, iz);
        let top_h = self.cell_max_height[ci];
        if top_h <= 0.1 || pos.y >= top_h {
            return 1.0;
        }
        let depth_frac = clamp_f64((top_h - pos.y.max(0.0)) / top_h, 0.0, 1.0);
        let lai_above = self.cell_lai[ci] * depth_frac;
        let vertical = beer_lambert_light(extinction_k, lai_above);
        let voxel_size = (0.5 * (self.cell_w + self.cell_d)).max(1.0);
        let height_scale = (SHADOW_GRID_NY as f64 * voxel_size) / 44.0;
        let sy = clamp_f64(
            pos.y.max(0.0) * height_scale,
            0.0,
            (SHADOW_GRID_NY as f64 - 0.1) * voxel_size,
        );
        let lateral = self.shadow_grid.exposure_at(Vec3::new(pos.x, sy, pos.z));
        clamp_f64(vertical * (0.78 + 0.22 * lateral), 0.0, 1.0)
    }

    /// Local 3×3 neighborhood basal area in `m²/ha` around cell `(ix, iz)`
    /// (approximately a 0.03–0.05 ha JABOWA competition patch so a single
    /// mature tree never chokes on its own stem area).
    #[inline]
    pub fn local_basal_area_m2_ha(&self, ix: usize, iz: usize) -> f64 {
        let mut ba_sum = 0.0;
        let mut count = 0.0;
        let x0 = ix.saturating_sub(1);
        let x1 = (ix + 1).min(self.nx - 1);
        let z0 = iz.saturating_sub(1);
        let z1 = (iz + 1).min(self.nz - 1);
        for nz in z0..=z1 {
            for nx in x0..=x1 {
                ba_sum += self.cell_basal_area[self.cell_index(nx, nz)];
                count += 1.0;
            }
        }
        let patch_area = (count * self.cell_area_m2).max(1e-6);
        ba_sum * (10_000.0 / patch_area)
    }
}

/// Returns true if `a` should come strictly *after* `b` in descending-height,
/// ascending-id order (so the max-heap places the shortest / highest-id entry at root).
#[inline]
fn comes_after(a: (f64, u32, usize), b: (f64, u32, usize)) -> bool {
    a.0 < b.0 || (a.0 == b.0 && a.1 > b.1)
}

/// Compact in-place O(N log N) binary heapsort ordering `(height_m, id, idx)`
/// descending by `height_m`, tie-breaking by ascending `id`.
fn heapsort_desc_height(items: &mut [(f64, u32, usize)]) {
    let n = items.len();
    if n < 2 {
        return;
    }
    let sift = |slice: &mut [(f64, u32, usize)], mut root: usize, end: usize| loop {
        let left = 2 * root + 1;
        if left >= end {
            break;
        }
        let mut target = root;
        if comes_after(slice[left], slice[target]) {
            target = left;
        }
        let right = left + 1;
        if right < end && comes_after(slice[right], slice[target]) {
            target = right;
        }
        if target == root {
            break;
        }
        slice.swap(root, target);
        root = target;
    };
    let mut start = n / 2;
    while start > 0 {
        start -= 1;
        sift(items, start, n);
    }
    let mut end = n;
    while end > 1 {
        end -= 1;
        items.swap(0, end);
        sift(items, 0, end);
    }
}
