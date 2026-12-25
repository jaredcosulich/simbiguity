//! Deterministic walking-traffic path planning on room floors.
//!
//! Computes natural door-to-use-point walking lanes around furniture footprints
//! using an 8-connected grid A* with fixed tie-breaking and line-of-sight
//! string pulling. The resulting polylines drive floor scuffing and traffic-swept
//! dust suppression in the lived-in wear layer.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_geometry::Aabb;
use simbiguity_math::float;

use crate::{check_positive, PropError};

const MAX_GRID_DIM: usize = 512;
const CLEARANCE_PASSES: [f64; 3] = [0.40, 0.20, 0.0];
const NEIGHBOURS: [(isize, isize); 8] = [
    (-1, 0),
    (1, 0),
    (0, -1),
    (0, 1),
    (-1, -1),
    (1, -1),
    (-1, 1),
    (1, 1),
];

struct FloorGrid {
    min_x: f64,
    min_z: f64,
    dx: f64,
    dz: f64,
    nx: usize,
    nz: usize,
    blocked: Vec<u8>,
}

impl FloorGrid {
    fn new(floor: Aabb, cell_m: f64) -> FloorGrid {
        let nx = ((-float::floor(-((floor.max.x - floor.min.x) / cell_m))) as usize)
            .clamp(1, MAX_GRID_DIM);
        let nz = ((-float::floor(-((floor.max.z - floor.min.z) / cell_m))) as usize)
            .clamp(1, MAX_GRID_DIM);
        FloorGrid {
            min_x: floor.min.x,
            min_z: floor.min.z,
            dx: (floor.max.x - floor.min.x) / (nx as f64),
            dz: (floor.max.z - floor.min.z) / (nz as f64),
            nx,
            nz,
            blocked: vec![0u8; nx * nz],
        }
    }

    fn fill_blocked(&mut self, obstacles: &[Aabb], clearance: f64) {
        self.blocked.fill(0);
        for iz in 0..self.nz {
            let cz = self.min_z + (iz as f64 + 0.5) * self.dz;
            for ix in 0..self.nx {
                let cx = self.min_x + (ix as f64 + 0.5) * self.dx;
                if obstacles.iter().any(|o| {
                    cx >= o.min.x - clearance
                        && cx <= o.max.x + clearance
                        && cz >= o.min.z - clearance
                        && cz <= o.max.z + clearance
                }) {
                    self.blocked[iz * self.nx + ix] = 1;
                }
            }
        }
    }

    fn cell_center(&self, idx: usize) -> [f64; 2] {
        [
            self.min_x + ((idx % self.nx) as f64 + 0.5) * self.dx,
            self.min_z + ((idx / self.nx) as f64 + 0.5) * self.dz,
        ]
    }

    #[inline(never)]
    fn point_to_idx(&self, p: [f64; 2]) -> usize {
        let ix = (float::floor((p[0] - self.min_x) / self.dx) as isize)
            .max(0)
            .min(self.nx as isize - 1) as usize;
        let iz = (float::floor((p[1] - self.min_z) / self.dz) as isize)
            .max(0)
            .min(self.nz as isize - 1) as usize;
        iz * self.nx + ix
    }

    #[inline(never)]
    fn nearest_free(&self, start_idx: usize) -> Option<usize> {
        if self.blocked[start_idx] == 0 {
            return Some(start_idx);
        }
        let sx = (start_idx % self.nx) as isize;
        let sz = (start_idx / self.nx) as isize;
        let mut best_d2 = isize::MAX;
        let mut best_i = usize::MAX;
        for iz in 0..self.nz {
            let dz = iz as isize - sz;
            let row = iz * self.nx;
            for ix in 0..self.nx {
                if self.blocked[row + ix] != 0 {
                    continue;
                }
                let dx = ix as isize - sx;
                let d2 = dx * dx + dz * dz;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_i = row + ix;
                }
            }
        }
        (best_i != usize::MAX).then_some(best_i)
    }

    fn astar(
        &self,
        start: usize,
        goal: usize,
        g_score: &mut [u32],
        parent: &mut [u32],
        open: &mut Vec<u32>,
        cells: &mut Vec<u32>,
    ) -> bool {
        g_score.fill(u32::MAX);
        parent.fill(u32::MAX);
        open.clear();
        cells.clear();
        let gx = (goal % self.nx) as isize;
        let gz = (goal / self.nx) as isize;
        g_score[start] = 0;
        open.push(start as u32);

        while !open.is_empty() {
            let mut best = 0usize;
            let mut best_f = u32::MAX;
            for (i, &cell) in open.iter().enumerate() {
                let idx = cell as usize;
                let adx = ((idx % self.nx) as isize - gx).unsigned_abs() as u32;
                let adz = ((idx / self.nx) as isize - gz).unsigned_abs() as u32;
                let (lo, hi) = if adx < adz { (adx, adz) } else { (adz, adx) };
                let f = g_score[idx].saturating_add(lo * 141 + (hi - lo) * 100);
                if f < best_f {
                    best_f = f;
                    best = i;
                }
            }
            let cur = open.swap_remove(best) as usize;
            if cur == goal {
                let mut p = goal as u32;
                while p != u32::MAX {
                    cells.push(p);
                    if p as usize == start {
                        break;
                    }
                    p = parent[p as usize];
                }
                cells.reverse();
                return true;
            }

            let cur_g = g_score[cur];
            let cx = (cur % self.nx) as isize;
            let cz = (cur / self.nx) as isize;
            for (ox, oz) in NEIGHBOURS {
                let ux = cx.wrapping_add(ox) as usize;
                let uz = cz.wrapping_add(oz) as usize;
                if ux >= self.nx || uz >= self.nz {
                    continue;
                }
                let n_idx = uz * self.nx + ux;
                if self.blocked[n_idx] != 0 {
                    continue;
                }
                let diag = ox != 0 && oz != 0;
                if diag
                    && (self.blocked[(cz as usize) * self.nx + ux] != 0
                        || self.blocked[uz * self.nx + (cx as usize)] != 0)
                {
                    continue;
                }
                let tent_g = cur_g.saturating_add(if diag { 141 } else { 100 });
                if tent_g < g_score[n_idx] {
                    if g_score[n_idx] == u32::MAX {
                        open.push(n_idx as u32);
                    }
                    g_score[n_idx] = tent_g;
                    parent[n_idx] = cur as u32;
                }
            }
        }
        false
    }

    fn line_of_sight(&self, a: usize, b: usize) -> bool {
        let (x0, z0) = ((a % self.nx) as isize, (a / self.nx) as isize);
        let (x1, z1) = ((b % self.nx) as isize, (b / self.nx) as isize);
        let dx = x1 - x0;
        let dz = z1 - z0;
        let steps = (dx.abs().max(dz.abs()) * 2).max(1);
        for i in 0..=steps {
            let ix = (x0 + (dx * i * 2 + steps * dx.signum()) / (2 * steps))
                .max(0)
                .min(self.nx as isize - 1) as usize;
            let iz = (z0 + (dz * i * 2 + steps * dz.signum()) / (2 * steps))
                .max(0)
                .min(self.nz as isize - 1) as usize;
            if self.blocked[iz * self.nx + ix] != 0 {
                return false;
            }
        }
        true
    }
}

/// Computes deterministic walking-traffic polylines across `floor` from every
/// door threshold in `doors` to every destination in `use_points`, routing
/// around `obstacles` on an 8-connected grid of cell size `cell_m` (metres)
/// and simplifying with line-of-sight string pulling.
#[inline(never)]
pub fn traffic_paths(
    floor: Aabb,
    doors: &[[f64; 2]],
    use_points: &[[f64; 2]],
    obstacles: &[Aabb],
    cell_m: f64,
) -> Result<Vec<Vec<[f64; 2]>>, PropError> {
    check_positive(cell_m, "traffic cell size")?;
    if !(floor.min.x + floor.max.x + floor.min.z + floor.max.z).is_finite()
        || floor.max.x <= floor.min.x
        || floor.max.z <= floor.min.z
    {
        return Err(PropError::InvalidDimension("traffic floor AABB invalid"));
    }
    if doors.is_empty() || use_points.is_empty() {
        return Ok(Vec::new());
    }

    let mut grid = FloorGrid::new(floor, cell_m);
    let n = grid.nx * grid.nz;
    let mut g_score = vec![u32::MAX; n];
    let mut parent = vec![u32::MAX; n];
    let mut open = Vec::new();
    let mut cells = Vec::new();
    let total = doors.len() * use_points.len();
    let mut out: Vec<Vec<[f64; 2]>> = vec![Vec::new(); total];
    let mut remaining = total;
    for &clearance in &CLEARANCE_PASSES {
        if remaining == 0 {
            break;
        }
        grid.fill_blocked(obstacles, clearance);
        for (di, &door) in doors.iter().enumerate() {
            for (ui, &target) in use_points.iter().enumerate() {
                let slot = di * use_points.len() + ui;
                if !out[slot].is_empty() {
                    continue;
                }
                let (Some(si), Some(gi)) = (
                    grid.nearest_free(grid.point_to_idx(door)),
                    grid.nearest_free(grid.point_to_idx(target)),
                ) else {
                    continue;
                };
                if grid.astar(si, gi, &mut g_score, &mut parent, &mut open, &mut cells) {
                    let poly = &mut out[slot];
                    poly.push(door);
                    let mut anchor = 0usize;
                    while anchor + 1 < cells.len() {
                        let mut next = anchor + 1;
                        while next + 1 < cells.len()
                            && grid.line_of_sight(cells[anchor] as usize, cells[next + 1] as usize)
                        {
                            next += 1;
                        }
                        poly.push(if next + 1 == cells.len() {
                            target
                        } else {
                            grid.cell_center(cells[next] as usize)
                        });
                        anchor = next;
                    }
                    if poly.len() < 2 {
                        poly.push(target);
                    }
                    remaining -= 1;
                }
            }
        }
    }
    if remaining > 0 {
        for (di, &door) in doors.iter().enumerate() {
            for (ui, &target) in use_points.iter().enumerate() {
                let slot = di * use_points.len() + ui;
                if out[slot].is_empty() {
                    out[slot] = vec![door, target];
                }
            }
        }
    }
    Ok(out)
}

/// Computes total Euclidean length in metres of a 2D polyline.
pub fn polyline_length(poly: &[[f64; 2]]) -> f64 {
    let mut sum = 0.0;
    for pair in poly.windows(2) {
        let dx = pair[1][0] - pair[0][0];
        let dz = pair[1][1] - pair[0][1];
        sum += float::sqrt(dx * dx + dz * dz);
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::Vec3;

    /// Acceptance value (`traffic_path_straight_across_empty_floor`): a path
    /// from a door to a chair 4.0 m away across an unobstructed floor has
    /// length `4.0 ± 0.05 m`.
    #[test]
    fn traffic_path_straight_across_empty_floor() {
        let room = Aabb {
            min: Vec3::new(-3.0, 0.0, -3.0),
            max: Vec3::new(3.0, 3.0, 3.0),
        };
        let paths = traffic_paths(room, &[[-2.0, 0.0]], &[[2.0, 0.0]], &[], 0.10)
            .expect("empty floor path succeeds");
        assert_eq!(paths.len(), 1);
        let len = polyline_length(&paths[0]);
        assert!(
            (len - 4.0).abs() <= 0.05,
            "expected straight path length 4.0 ± 0.05 m, got {len:.4} m"
        );
    }

    /// Acceptance value (`traffic_path_goes_around_table`): a 1 m × 1 m table
    /// centred on the straight 4 m line forces a detour of length `>= 4.6 m`.
    #[test]
    fn traffic_path_goes_around_table() {
        let room = Aabb {
            min: Vec3::new(-3.0, 0.0, -3.0),
            max: Vec3::new(3.0, 3.0, 3.0),
        };
        let table = Aabb {
            min: Vec3::new(-0.5, 0.0, -0.5),
            max: Vec3::new(0.5, 0.75, 0.5),
        };
        let paths = traffic_paths(room, &[[-2.0, 0.0]], &[[2.0, 0.0]], &[table], 0.10)
            .expect("detour path succeeds");
        assert_eq!(paths.len(), 1);
        let len = polyline_length(&paths[0]);
        assert!(
            len >= 4.6,
            "expected table detour length >= 4.6 m, got {len:.4} m (pts={:?})",
            paths[0]
        );
    }

    /// Validates error rejection for bad cell sizes and empty door/target lists,
    /// and verifies determinism across repeated calls.
    #[test]
    fn traffic_paths_validation_and_determinism() {
        let room = Aabb {
            min: Vec3::new(-2.0, 0.0, -2.0),
            max: Vec3::new(2.0, 2.8, 2.0),
        };
        assert!(traffic_paths(room, &[[-1.0, 0.0]], &[[1.0, 0.0]], &[], 0.0).is_err());
        assert!(traffic_paths(room, &[[-1.0, 0.0]], &[[1.0, 0.0]], &[], f64::NAN).is_err());
        assert!(traffic_paths(room, &[], &[[1.0, 0.0]], &[], 0.10)
            .expect("empty doors")
            .is_empty());
        assert!(traffic_paths(room, &[[-1.0, 0.0]], &[], &[], 0.10)
            .expect("empty targets")
            .is_empty());
        assert_eq!(polyline_length(&[]), 0.0);
        assert_eq!(polyline_length(&[[1.0, 2.0]]), 0.0);

        let a = traffic_paths(room, &[[-1.5, -1.5]], &[[1.2, 1.2]], &[], 0.10).unwrap();
        let b = traffic_paths(room, &[[-1.5, -1.5]], &[[1.2, 1.2]], &[], 0.10).unwrap();
        assert_eq!(a, b);
    }
}
