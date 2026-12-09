//! Leonardo da Vinci's rule / Shinozaki's pipe model for branch thickness.
//!
//! Leonardo observed in his notebooks that the combined cross-sectional area
//! of all branches at any height equals the cross-sectional area of the trunk
//! below them:
//!
//! ```text
//! r_parent^n = Σ r_child_i^n
//! ```
//!
//! With `n = 2`, `π r_parent² = Σ π r_child_i²`, conserving vascular
//! conducting area exactly across every fork (Shinozaki et al. 1964).
//! Real trees span `n ≈ 1.8..2.3`; `n = 2.0` is the exact area-conserving
//! baseline.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

/// Computes a parent branch radius from its child radii by Leonardo's rule:
/// `(Σ r_i^n)^(1/n)`. Returns `tip_radius` when `child_radii` is empty.
pub fn parent_radius(child_radii: &[f64], exponent: f64, tip_radius: f64) -> f64 {
    if child_radii.is_empty() {
        return tip_radius.max(0.0);
    }
    if (exponent - 2.0).abs() <= 1e-12 {
        let sum_sq: f64 = child_radii.iter().map(|&r| r * r).sum();
        return float::sqrt(sum_sq.max(0.0));
    }
    let sum_p: f64 = child_radii
        .iter()
        .map(|&r| {
            let r = r.max(0.0);
            if r == 0.0 {
                0.0
            } else {
                float::powf(r, exponent)
            }
        })
        .sum();
    if sum_p <= 0.0 {
        0.0
    } else {
        float::powf(sum_p, 1.0 / exponent)
    }
}

/// Cross-sectional area conservation residual at a fork for `n = 2`:
/// `|r_parent² − Σ r_child_i²|`. Zero when area is conserved exactly.
pub fn area_conservation_residual(parent_r: f64, child_radii: &[f64]) -> f64 {
    let sum_sq: f64 = child_radii.iter().map(|&r| r * r).sum();
    float::abs(parent_r * parent_r - sum_sq)
}

/// Computes radii for every node in a tree given each node's `parent` index
/// (`None` for the root) in topological order (every parent appears before its
/// children, as produced by space colonisation).
///
/// Terminal nodes (zero children) receive `tip_radius`; internal nodes satisfy
/// `r_parent^exponent = Σ r_child^exponent`.
pub fn compute_tree_radii(parents: &[Option<usize>], exponent: f64, tip_radius: f64) -> Vec<f64> {
    let n = parents.len();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (idx, &p) in parents.iter().enumerate() {
        if let Some(parent) = p {
            if parent < n {
                children[parent].push(idx);
            }
        }
    }
    let mut radii = vec![tip_radius.max(0.0); n];
    // Traverse bottom-up (children have higher indices than parents).
    let mut child_buf = Vec::new();
    for i in (0..n).rev() {
        if !children[i].is_empty() {
            child_buf.clear();
            for &c in &children[i] {
                child_buf.push(radii[c]);
            }
            radii[i] = parent_radius(&child_buf, exponent, tip_radius);
        }
    }
    radii
}
