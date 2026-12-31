//! Skeleton-to-geometry builders: pipe-model branch tapering and golden-angle
//! phyllotaxis leaf placement.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::leaf_optics::{LeafOptics, SeasonState};
use crate::phyllotaxis::{arrange_shoot_leaves, golden_angle_rad};
use crate::pipe_model::compute_tree_radii;
use crate::species::Species;
use crate::types::{BranchSegment, GrowthNode, Leaf};

/// Rebuilds pipe-model tapered [`BranchSegment`]s from skeleton `nodes`.
pub(crate) fn build_branches(nodes: &[GrowthNode], species: &Species) -> Vec<BranchSegment> {
    if nodes.len() < 2 {
        return Vec::new();
    }
    let seg_count = nodes.len() - 1;
    let mut seg_parents: Vec<Option<usize>> = Vec::with_capacity(seg_count);
    for node in nodes.iter().skip(1) {
        let p_node = node.parent.unwrap_or(0);
        seg_parents.push(if p_node == 0 { None } else { Some(p_node - 1) });
    }
    let radii = compute_tree_radii(&seg_parents, species.pipe_exponent, species.tip_radius_m);

    let mut child_counts = vec![0usize; seg_count];
    for &sp in &seg_parents {
        if let Some(p) = sp {
            if p < seg_count {
                child_counts[p] += 1;
            }
        }
    }

    let mut branches = Vec::with_capacity(seg_count);
    for (seg_idx, &seg_parent) in seg_parents.iter().enumerate() {
        let node = nodes[seg_idx + 1];
        let start = node
            .parent
            .and_then(|p| nodes.get(p))
            .map_or(Vec3::ZERO, |p| p.position);
        let r = radii[seg_idx];
        let r_start = match seg_parent {
            None => r * 1.12,
            Some(p) if child_counts[p] == 1 => radii[p],
            Some(p) => (r * 1.18).min(radii[p]),
        };
        branches.push(BranchSegment {
            id: seg_idx,
            parent: seg_parent,
            start,
            end: node.position,
            radius: r,
            radius_start: r_start,
            order: node.order,
            age_grown: node.age_grown,
            exposure: node.exposure,
        });
    }
    branches
}

/// Rebuilds golden-angle spiral [`Leaf`] placements tinted by `optics` and `season`.
pub(crate) fn build_leaves(
    branches: &[BranchSegment],
    species: &Species,
    season: &SeasonState,
    optics: &LeafOptics,
    max_height: f64,
    seed: u64,
) -> Vec<Leaf> {
    if season.leaf_fraction <= 0.01 || branches.is_empty() {
        return Vec::new();
    }
    let seg_count = branches.len();
    let mut child_counts = vec![0usize; seg_count];
    for b in branches {
        if let Some(p) = b.parent {
            if p < seg_count {
                child_counts[p] += 1;
            }
        }
    }
    let min_leaf_y = max_height.max(0.5) * (species.crown.base_fraction * 0.72);
    let leaf_size = species.leaf_size_m * season.leaf_scale_factor;
    let base_count = species.leaves_per_shoot;
    let golden = golden_angle_rad();

    let mut leaves = Vec::new();
    let mut leaf_serial = 0u64;
    for (i, b) in branches.iter().enumerate() {
        let is_tip = child_counts[i] == 0;
        let is_outer_twig = b.radius <= species.tip_radius_m * 1.85;
        if (!is_tip && !is_outer_twig) || (b.end.y < min_leaf_y && seg_count > 6) {
            continue;
        }
        let count = if is_tip {
            base_count
        } else {
            (base_count / 2).max(2)
        };
        let placements = arrange_shoot_leaves(
            b.start,
            b.end,
            b.radius,
            count,
            (i as f64) * golden,
            leaf_size,
            0.95,
        );
        for p in placements {
            leaf_serial += 1;
            let h = leaf_serial
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(seed);
            let frac = ((h >> 40) as f64) / ((1u64 << 24) as f64);
            if frac > season.leaf_fraction {
                continue;
            }
            let shade = (0.72 + 0.34 * b.exposure + 0.10 * (frac - 0.5)).clamp(0.55, 1.15) as f32;
            leaves.push(Leaf {
                position: p.position,
                rotation: p.rotation,
                scale: p.scale,
                color: optics.reflectance_rgb.map(|c| (c * shade).clamp(0.0, 1.0)),
                transmitted_color: optics
                    .transmittance_rgb
                    .map(|c| (c * shade).clamp(0.0, 1.0)),
                exposure: b.exposure,
                branch_id: b.id,
            });
        }
    }
    leaves
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::leaf_optics::{model_leaf_optics, seasonal_pigments};

    fn make_node(parent: Option<usize>, pos: Vec3, order: u32) -> GrowthNode {
        GrowthNode {
            parent,
            position: pos,
            direction: Vec3::Y,
            order,
            age_grown: 1,
            exposure: 0.9,
            shade_years: 0,
        }
    }

    /// Verifies `build_branches` returns empty for degenerate skeletons and
    /// conserves pipe-model area across a symmetric fork.
    #[test]
    fn build_branches_handles_degenerate_and_conserves_fork_area() {
        let oak = Species::oak();
        assert!(build_branches(&[], &oak).is_empty());
        assert!(build_branches(&[make_node(None, Vec3::ZERO, 0)], &oak).is_empty());

        let nodes = vec![
            make_node(None, Vec3::ZERO, 0),
            make_node(Some(0), Vec3::new(0.0, 1.0, 0.0), 0),
            make_node(Some(1), Vec3::new(0.5, 2.0, 0.0), 1),
            make_node(Some(1), Vec3::new(-0.5, 2.0, 0.0), 1),
        ];
        let branches = build_branches(&nodes, &oak);
        assert_eq!(branches.len(), 3);
        let r0 = branches[0].radius;
        let r1 = branches[1].radius;
        let r2 = branches[2].radius;
        assert!((r0 * r0 - (r1 * r1 + r2 * r2)).abs() <= 1e-12);
        assert!(branches[0].radius_start > r0);
    }

    /// Verifies `build_leaves` yields no leaves when winter abscission drops
    /// `leaf_fraction` near zero and populates foliage on summer terminal shoots.
    #[test]
    fn build_leaves_respects_season_fraction_and_populates_summer_tips() {
        let oak = Species::oak();
        let nodes = vec![
            make_node(None, Vec3::ZERO, 0),
            make_node(Some(0), Vec3::new(0.0, 2.0, 0.0), 0),
            make_node(Some(1), Vec3::new(0.5, 3.0, 0.0), 1),
        ];
        let branches = build_branches(&nodes, &oak);
        let summer = seasonal_pigments(&oak, 185.0, 22.0).expect("summer");
        let winter = seasonal_pigments(&oak, 355.0, 0.0).expect("winter");
        let summer_opt = model_leaf_optics(&summer.pigments);
        let winter_opt = model_leaf_optics(&winter.pigments);

        assert!(build_leaves(&[], &oak, &summer, &summer_opt, 3.0, 42).is_empty());
        assert!(build_leaves(&branches, &oak, &winter, &winter_opt, 3.0, 42).is_empty());

        let summer_leaves = build_leaves(&branches, &oak, &summer, &summer_opt, 3.0, 42);
        assert!(!summer_leaves.is_empty());
        assert!(summer_leaves.iter().all(|l| l.position.is_finite()));
    }
}
