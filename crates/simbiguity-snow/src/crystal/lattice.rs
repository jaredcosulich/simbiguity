//! Hexagonal lattice topology, axial/Cartesian transforms, and
//! bit-exact 60°-invariant six-neighbor summation.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

/// Sentinel stored in neighbor tables for cells outside the hexagonal boundary.
pub(super) const OUT_OF_BOUNDS: u32 = u32::MAX;

/// The six axial lattice directions in counter-clockwise order so rotating
/// 60° shifts `HEX_DIRS[k]` to `HEX_DIRS[(k + 1) % 6]`.
pub(super) const HEX_DIRS: [(i32, i32); 6] = [(1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)];

/// Square root of 3 used to project axial `(q, r)` coordinates onto the plane.
pub(super) const SQRT_3: f64 = 1.732_050_807_568_877_2;

/// Precomputed hexagonal grid topology of radius `R`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct HexLattice {
    pub(super) radius: i32,
    pub(super) coords: Vec<(i32, i32)>,
    pub(super) neighbors: Vec<[u32; 6]>,
    pub(super) rot60: Vec<u32>,
    grid_index: Vec<u32>,
    pub(super) center_idx: usize,
}

impl HexLattice {
    pub(super) fn new(radius: i32) -> Self {
        let side = (2 * radius + 1) as usize;
        let count = (1 + 3 * radius * (radius + 1)) as usize;
        let mut coords = Vec::with_capacity(count);
        let mut grid_index = vec![OUT_OF_BOUNDS; side * side];
        let mut center_idx = 0;

        for r in -radius..=radius {
            let q_lo = (-radius).max(-radius - r);
            let q_hi = radius.min(radius - r);
            for q in q_lo..=q_hi {
                let idx = coords.len();
                if q == 0 && r == 0 {
                    center_idx = idx;
                }
                coords.push((q, r));
                let slot = ((r + radius) as usize) * side + (q + radius) as usize;
                grid_index[slot] = idx as u32;
            }
        }

        let lookup = |q: i32, r: i32| -> u32 {
            if q.abs() > radius || r.abs() > radius || (q + r).abs() > radius {
                return OUT_OF_BOUNDS;
            }
            let slot = ((r + radius) as usize) * side + (q + radius) as usize;
            grid_index[slot]
        };

        let mut neighbors = Vec::with_capacity(coords.len());
        let mut rot60 = Vec::with_capacity(coords.len());
        for &(q, r) in &coords {
            let mut n = [OUT_OF_BOUNDS; 6];
            for (k, &(dq, dr)) in HEX_DIRS.iter().enumerate() {
                n[k] = lookup(q + dq, r + dr);
            }
            neighbors.push(n);
            // 60° counter-clockwise rotation in axial coordinates: (q, r) -> (-r, q + r).
            rot60.push(lookup(-r, q + r));
        }

        Self {
            radius,
            coords,
            neighbors,
            rot60,
            grid_index,
            center_idx,
        }
    }

    #[inline]
    pub(super) fn index_of(&self, q: i32, r: i32) -> Option<usize> {
        let rad = self.radius;
        if q.abs() > rad || r.abs() > rad || (q + r).abs() > rad {
            return None;
        }
        let side = (2 * rad + 1) as usize;
        let slot = ((r + rad) as usize) * side + (q + rad) as usize;
        let idx = self.grid_index[slot];
        if idx == OUT_OF_BOUNDS {
            None
        } else {
            Some(idx as usize)
        }
    }
}

/// Six-neighbor floating-point sum that is bit-exact invariant under all 60°
/// rotations and reflections of the hexagonal lattice.
///
/// Pairing opposite neighbors `(n0 + n3, n1 + n4, n2 + n5)` uses IEEE-754
/// commutativity (`a + b == b + a`), and sorting the three pair sums into
/// ascending order eliminates addition-order dependence across the three axes.
#[inline]
pub(super) fn symmetric_sum6(n: [f64; 6]) -> f64 {
    let mut a = n[0] + n[3];
    let mut b = n[1] + n[4];
    let mut c = n[2] + n[5];
    if a > b {
        core::mem::swap(&mut a, &mut b);
    }
    if b > c {
        core::mem::swap(&mut b, &mut c);
    }
    if a > b {
        core::mem::swap(&mut a, &mut b);
    }
    (a + b) + c
}

/// Converts axial hex coordinates `(q, r)` to 2D Cartesian coordinates `(x, y)`
/// for a unit hex spacing (`1.0` between adjacent cell centres).
#[inline]
pub fn axial_to_xy(q: i32, r: i32) -> [f64; 2] {
    let qf = f64::from(q);
    let rf = f64::from(r);
    [SQRT_3 * (qf + 0.5 * rf), 1.5 * rf]
}

/// Rounds 2D Cartesian coordinates `(x, y)` (in unit hex spacing) to the nearest
/// axial hex cell `(q, r)` via exact cube-coordinate rounding.
#[inline]
pub fn xy_to_axial(x: f64, y: f64) -> (i32, i32) {
    let qf = (SQRT_3 / 3.0) * x - (1.0 / 3.0) * y;
    let rf = (2.0 / 3.0) * y;
    let sf = -qf - rf;

    let mut rq = float::floor(qf + 0.5);
    let mut rr = float::floor(rf + 0.5);
    let rs = float::floor(sf + 0.5);

    let dq = (rq - qf).abs();
    let dr = (rr - rf).abs();
    let ds = (rs - sf).abs();

    if dq > dr && dq > ds {
        rq = -rr - rs;
    } else if dr > ds {
        rr = -rq - rs;
    }
    (rq as i32, rr as i32)
}
