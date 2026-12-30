//! Deterministic multi-pass short-range personal-space clearance projection
//! over active close-watch boids.

use alloc::vec::Vec;

use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;

use crate::boids::{copy_positions, Boid, BoidScratch};
use crate::neighbours::{
    cell_coords, resize_buf, sort_and_sum_keyed, SpatialHash, FLAG_ACTIVE, FLAG_CLOSE,
};

/// Computes the deterministic clearance push vector for agent `i` at `pi`
/// matching the exact coarse-cell `(tx, ty, tz)` and agent-index `j` summation
/// order of the original `cell_size` scan.
#[allow(clippy::too_many_arguments)]
fn compute_clearance_push(
    i: usize,
    pi: Vec3,
    min_sep: f64,
    min_sep_sq: f64,
    inv_coarse: f64,
    positions: &[Vec3],
    hash: &SpatialHash,
    hit_buf: &mut Vec<(u64, Vec3)>,
) -> (Vec3, u32) {
    let (cx, cy, cz) = cell_coords(pi, inv_coarse);
    hit_buf.clear();
    hash.for_each_within_radius(i, pi, min_sep, |j, delta, d2| {
        if d2 < min_sep_sq {
            let d = sqrt(d2);
            let dir = if d > 1e-6 {
                -delta / d
            } else if i < j {
                Vec3::X
            } else {
                -Vec3::X
            };
            let term = dir * ((min_sep - d) * 0.62);
            let (tx, ty, tz) = cell_coords(positions[j], inv_coarse);
            let rank = ((tx - cx + 2) * 25 + (ty - cy + 2) * 5 + (tz - cz + 2)) as u64;
            hit_buf.push(((rank << 32) | (j as u64), term));
        }
    });
    let hits = hit_buf.len() as u32;
    (sort_and_sum_keyed(hit_buf), hits)
}

/// Populates `scratch.work_indices` with the candidate set for clearance `pass`:
/// pass 0 scans half-neighbourhood close pairs (or all `FLAG_CLOSE` agents in
/// sparse mode); later passes expand around agents that moved in the prior pass.
#[inline]
fn collect_clearance_candidates(
    pass: usize,
    min_sep: f64,
    min_sep_sq: f64,
    clearance_cell: f64,
    hash: &SpatialHash,
    scratch: &mut BoidScratch,
) {
    if pass == 0 {
        scratch.work_indices.clear();
        if hash.is_dense() && min_sep <= clearance_cell {
            hash.collect_close_violators_dense(
                min_sep_sq,
                &mut scratch.flags,
                &mut scratch.work_indices,
            );
        } else {
            for &idx_u32 in hash.sorted_indices() {
                let i = idx_u32 as usize;
                if (scratch.flags[i] & FLAG_CLOSE) != 0 {
                    scratch.flags[i] |= FLAG_ACTIVE;
                    scratch.work_indices.push(i);
                }
            }
        }
    } else {
        let prev_moved = scratch.work_indices.len();
        let flags = scratch.flags.as_mut_slice();
        for &m in &scratch.work_indices {
            flags[m] |= FLAG_ACTIVE;
        }
        for k in 0..prev_moved {
            let m = scratch.work_indices[k];
            let pm = scratch.positions[m];
            hash.for_each_within_radius(m, pm, min_sep, |j, _, d2| {
                if d2 < min_sep_sq && (flags[j] & (FLAG_CLOSE | FLAG_ACTIVE)) == FLAG_CLOSE {
                    flags[j] |= FLAG_ACTIVE;
                    scratch.work_indices.push(j);
                }
            });
        }
    }
}

/// Runs one pass of personal-space clearance projection and returns `true`
/// if at least one agent moved.
#[allow(clippy::too_many_arguments)]
fn clearance_pass(
    pass: usize,
    boids: &mut [Boid],
    min_sep: f64,
    min_sep_sq: f64,
    inv_coarse: f64,
    clearance_cell: f64,
    max_push: f64,
    floor_y: f64,
    hash: &mut SpatialHash,
    scratch: &mut BoidScratch,
) -> bool {
    copy_positions(boids, &mut scratch.positions);
    hash.rebuild(&scratch.positions, clearance_cell);
    collect_clearance_candidates(pass, min_sep, min_sep_sq, clearance_cell, hash, scratch);

    let mut moved_len = 0usize;
    for k in 0..scratch.work_indices.len() {
        let i = scratch.work_indices[k];
        scratch.flags[i] &= !FLAG_ACTIVE;
        let pi = scratch.positions[i];
        let (mut push, hits) = compute_clearance_push(
            i,
            pi,
            min_sep,
            min_sep_sq,
            inv_coarse,
            &scratch.positions,
            hash,
            &mut scratch.sep_buf,
        );
        if hits > 0 {
            let plen = push.length();
            if plen > max_push {
                push = push * (max_push / plen);
            }
            scratch.disp[i] = push;
            scratch.work_indices[moved_len] = i;
            moved_len += 1;
        }
    }
    scratch.work_indices.truncate(moved_len);

    if moved_len == 0 {
        return false;
    }
    for &i in &scratch.work_indices {
        let d = scratch.disp[i];
        if d.length_squared() > 0.0 {
            boids[i].position += d;
            if boids[i].position.y < floor_y {
                boids[i].position.y = floor_y;
            }
        }
    }
    true
}

/// Deterministic up-to-three-pass short-range personal-space clearance
/// projection over agents flagged within the close-watch radius.
#[inline(never)]
pub(crate) fn project_clearance(
    boids: &mut [Boid],
    min_sep: f64,
    coarse_cell_size: f64,
    floor_y: f64,
    hash: &mut SpatialHash,
    scratch: &mut BoidScratch,
) {
    let n = boids.len();
    let min_sep_sq = min_sep * min_sep;
    let inv_coarse = 1.0 / coarse_cell_size.max(1e-6);
    let clearance_cell = (min_sep * 1.45).max(0.25);
    let max_push = min_sep * 0.85;

    resize_buf(&mut scratch.disp, n, Vec3::ZERO);
    if scratch.work_indices.capacity() < n {
        scratch.work_indices.reserve(n - scratch.work_indices.len());
    }

    for pass in 0..3 {
        if !clearance_pass(
            pass,
            boids,
            min_sep,
            min_sep_sq,
            inv_coarse,
            clearance_cell,
            max_push,
            floor_y,
            hash,
            scratch,
        ) {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boid_at(pos: Vec3) -> Boid {
        Boid {
            position: pos,
            velocity: Vec3::Z,
            bank_rad: 0.0,
            agitation: 0.0,
        }
    }

    /// Verifies `project_clearance` separates overlapping agents symmetrically, respects `floor_y`, and leaves already-separated agents untouched.
    #[test]
    fn project_clearance_separates_overlapping_and_clamps_floor() {
        let mut boids = [
            boid_at(Vec3::new(0.0, 0.2, 0.0)),
            boid_at(Vec3::new(0.0, 0.2, 0.0)), // exact overlap triggers index tie-break
            boid_at(Vec3::new(10.0, 5.0, 0.0)),
        ];
        let mut hash = SpatialHash::new();
        let mut scratch = BoidScratch {
            positions: alloc::vec![Vec3::ZERO; 3],
            flags: alloc::vec![FLAG_CLOSE; 3],
            ..BoidScratch::default()
        };

        project_clearance(&mut boids, 1.0, 3.0, 0.5, &mut hash, &mut scratch);
        let sep = (boids[0].position - boids[1].position).length();
        assert!(
            sep >= 0.99,
            "expected overlapping pair separated, got {sep}"
        );
        assert!(boids[0].position.y >= 0.5 && boids[1].position.y >= 0.5);
        assert_eq!(boids[2].position, Vec3::new(10.0, 5.0, 0.0));
    }

    /// Verifies `compute_clearance_push` returns zero hits when no neighbour lies within `min_sep`.
    #[test]
    fn compute_clearance_push_zero_when_clear() {
        let positions = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)];
        let mut hash = SpatialHash::new();
        hash.rebuild(&positions, 1.5);
        let mut buf = Vec::new();
        let (push, hits) = compute_clearance_push(
            0,
            positions[0],
            1.0,
            1.0,
            1.0 / 3.0,
            &positions,
            &hash,
            &mut buf,
        );
        assert_eq!(hits, 0);
        assert_eq!(push, Vec3::ZERO);
    }
}
