//! Impact-centred 3D Voronoi seed generation and exact half-space cell
//! partitioning for brittle fragmentation.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::rng::Rng;
use simbiguity_math::Vec3;

use crate::rigid::Shape;

use super::ConvexPolyhedron;

/// Generates `count` deterministic Voronoi seeds inside `poly`, concentrated
/// closer to `local_impact` so fine shards cluster around the strike site
/// while larger chunks remain farther away.
pub fn sample_voronoi_seeds(
    poly: &ConvexPolyhedron,
    local_impact: Vec3,
    count: usize,
    seed: u64,
) -> Vec<Vec3> {
    let (lo, hi) = poly.bounds();
    let span = hi - lo;
    let diag = span.length().max(1e-4);
    let impact = Vec3::new(
        simbiguity_math::clamp_f64(local_impact.x, lo.x, hi.x),
        simbiguity_math::clamp_f64(local_impact.y, lo.y, hi.y),
        simbiguity_math::clamp_f64(local_impact.z, lo.z, hi.z),
    );
    let mut rng = Rng::new(seed);
    let mut seeds: Vec<Vec3> = Vec::with_capacity(count);
    let min_sep2 = (diag * 0.02) * (diag * 0.02);

    for attempt in 0..(count * 12).max(count) {
        if seeds.len() >= count {
            break;
        }
        let candidate = if seeds.len() * 5 < count * 3 {
            // Impact-centred radial bias: pull toward impact with quadratic r^2.
            let target = Vec3::new(
                lo.x + span.x * rng.next_f64(),
                lo.y + span.y * rng.next_f64(),
                lo.z + span.z * rng.next_f64(),
            );
            let t = rng.next_f64();
            let blend = 0.15 + 0.85 * t * t;
            impact + (target - impact) * blend
        } else {
            // Broad coverage across the body so outer chunks break apart cleanly.
            Vec3::new(
                lo.x + span.x * rng.next_f64(),
                lo.y + span.y * rng.next_f64(),
                lo.z + span.z * rng.next_f64(),
            )
        };
        let sep_ok = attempt > count * 8
            || !seeds
                .iter()
                .any(|&s| (s - candidate).length_squared() < min_sep2);
        if sep_ok {
            seeds.push(candidate);
        }
    }
    seeds
}

/// Clips `poly` into convex Voronoi cells around `seeds` by exact half-space
/// bisectors. Any cell whose volume falls below `min_volume_fraction` of
/// `poly`'s volume has its seed dropped and its neighbours re-clipped so every
/// returned cell remains strictly convex and total volume is conserved to
/// floating-point precision.
pub fn voronoi_cells(
    poly: &ConvexPolyhedron,
    seeds: &[Vec3],
    min_volume_fraction: f64,
) -> Vec<ConvexPolyhedron> {
    if seeds.len() < 2 {
        return vec![poly.clone()];
    }
    let (total_vol, _) = poly.volume_and_centroid();
    if total_vol <= 1e-18 {
        return vec![poly.clone()];
    }

    let mut active: Vec<Vec3> = Vec::with_capacity(seeds.len());
    for &s in seeds {
        if !active.iter().any(|&a| (a - s).length_squared() < 1e-18) {
            active.push(s);
        }
    }
    if active.len() < 2 {
        return vec![poly.clone()];
    }

    let min_vol = total_vol * min_volume_fraction.clamp(0.0, 0.45);
    loop {
        let mut cells: Vec<(usize, f64, ConvexPolyhedron)> = Vec::with_capacity(active.len());
        for (i, &si) in active.iter().enumerate() {
            let mut cell = poly.clone();
            let mut alive = true;
            for (j, &sj) in active.iter().enumerate() {
                if i == j {
                    continue;
                }
                let diff = sj - si;
                let len = diff.length();
                if len < 1e-12 {
                    continue;
                }
                let n = diff * (1.0 / len);
                let mid = (si + sj) * 0.5;
                let offset = n.dot(mid);
                match cell.clip_half_space(n, offset) {
                    Some(clipped) => cell = clipped,
                    None => {
                        alive = false;
                        break;
                    }
                }
            }
            if alive {
                let (v, _) = cell.volume_and_centroid();
                if v > 1e-16 * total_vol {
                    cells.push((i, v, cell));
                }
            }
        }

        if cells.len() <= 2 || min_vol <= 0.0 {
            return cells.into_iter().map(|(_, _, c)| c).collect();
        }

        // Find the smallest cell; if it is below min_vol, prune its seed so
        // its volume merges seamlessly into adjacent convex Voronoi cells.
        let mut smallest_pos = None;
        let mut smallest_vol = min_vol;
        for (pos, &(_, v, _)) in cells.iter().enumerate() {
            if v < smallest_vol {
                smallest_vol = v;
                smallest_pos = Some(pos);
            }
        }
        if let Some(pos) = smallest_pos {
            let drop_seed_idx = cells[pos].0;
            active.remove(drop_seed_idx);
            if active.len() < 2 {
                return cells.into_iter().map(|(_, _, c)| c).collect();
            }
        } else {
            return cells.into_iter().map(|(_, _, c)| c).collect();
        }
    }
}

/// Splits `hull` into convex [`Shape::Hull`] fragments using a 3D Voronoi
/// partition around `seeds` (each returned shape is recentered on its own
/// exact centroid).
pub fn voronoi_fragments(hull: &Shape, seeds: &[Vec3]) -> Vec<Shape> {
    let poly = ConvexPolyhedron::from_shape(hull);
    voronoi_cells(&poly, seeds, 0.0)
        .into_iter()
        .map(|cell| cell.recentered().0.to_shape())
        .collect()
}
