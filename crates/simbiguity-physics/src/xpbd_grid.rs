//! Structured 12-batch constraint builder for cloth grids.
//!
//! Partitions stretch, shear, and bend links into vertex-disjoint,
//! kind-uniform colour batches where 5 of 6 link directions pair adjacent
//! constraints contiguously (`a1 == a0 + 1` and `b1 == b0 + 1`).

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::cloth::ClothMaterial;
use crate::error::PhysicsError;
use crate::xpbd::{ConstraintBatches, ConstraintKind, DistanceConstraint};

fn push_link(
    out: &mut Vec<DistanceConstraint>,
    positions: &[Vec3],
    a: usize,
    b: usize,
    compliance: f64,
    kind: ConstraintKind,
) -> Result<(), PhysicsError> {
    let rest = (positions[a] - positions[b]).length();
    out.push(DistanceConstraint::new(a, b, rest, compliance, kind)?);
    Ok(())
}

fn push_range(ranges: &mut Vec<(usize, usize)>, start: usize, end: usize) {
    if end > start {
        ranges.push((start, end));
    }
}

fn add_stretch_and_shear(
    out: &mut Vec<DistanceConstraint>,
    ranges: &mut Vec<(usize, usize)>,
    positions: &[Vec3],
    columns: usize,
    rows: usize,
    material: ClothMaterial,
) -> Result<(), PhysicsError> {
    let nx = columns + 1;
    let ny = rows + 1;
    let idx = |i: usize, j: usize| j * nx + i;

    // Vertical stretch: j even, then j odd (contiguous along i).
    for parity in 0..2 {
        let start = out.len();
        for j in (parity..rows).step_by(2) {
            for i in 0..nx {
                push_link(
                    out,
                    positions,
                    idx(i, j),
                    idx(i, j + 1),
                    material.stretch,
                    ConstraintKind::Stretch,
                )?;
            }
        }
        push_range(ranges, start, out.len());
    }

    // Shear down (i, j) -> (i+1, j+1): j even, then j odd (contiguous).
    for parity in 0..2 {
        let start = out.len();
        for j in (parity..rows).step_by(2) {
            for i in 0..columns {
                push_link(
                    out,
                    positions,
                    idx(i, j),
                    idx(i + 1, j + 1),
                    material.shear,
                    ConstraintKind::Shear,
                )?;
            }
        }
        push_range(ranges, start, out.len());
    }

    // Shear up (i+1, j) -> (i, j+1): j even, then j odd (contiguous).
    for parity in 0..2 {
        let start = out.len();
        for j in (parity..rows).step_by(2) {
            for i in 0..columns {
                push_link(
                    out,
                    positions,
                    idx(i + 1, j),
                    idx(i, j + 1),
                    material.shear,
                    ConstraintKind::Shear,
                )?;
            }
        }
        push_range(ranges, start, out.len());
    }

    // Horizontal stretch (i, j) -> (i+1, j): i even, then i odd.
    for parity in 0..2 {
        let start = out.len();
        for j in 0..ny {
            for i in (parity..columns).step_by(2) {
                push_link(
                    out,
                    positions,
                    idx(i, j),
                    idx(i + 1, j),
                    material.stretch,
                    ConstraintKind::Stretch,
                )?;
            }
        }
        push_range(ranges, start, out.len());
    }
    Ok(())
}

fn add_bend(
    out: &mut Vec<DistanceConstraint>,
    ranges: &mut Vec<(usize, usize)>,
    positions: &[Vec3],
    columns: usize,
    rows: usize,
    material: ClothMaterial,
) -> Result<(), PhysicsError> {
    let nx = columns + 1;
    let ny = rows + 1;
    let idx = |i: usize, j: usize| j * nx + i;

    // Horizontal bend (i, j) -> (i+2, j): pairs (0,1), (4,5), ... then (2,3), (6,7), ...
    for parity in 0..2 {
        let start = out.len();
        for j in 0..ny {
            let mut i = parity * 2;
            while i + 2 < nx {
                push_link(
                    out,
                    positions,
                    idx(i, j),
                    idx(i + 2, j),
                    material.bend,
                    ConstraintKind::Bend,
                )?;
                if i + 3 < nx {
                    push_link(
                        out,
                        positions,
                        idx(i + 1, j),
                        idx(i + 3, j),
                        material.bend,
                        ConstraintKind::Bend,
                    )?;
                }
                i += 4;
            }
        }
        push_range(ranges, start, out.len());
    }

    // Vertical bend (i, j) -> (i, j+2): (j/2)%2 == 0, then 1 (contiguous).
    for parity in 0..2 {
        let start = out.len();
        let mut j = parity * 2;
        while j + 2 < ny {
            for r in 0..2 {
                if j + r + 2 < ny {
                    for i in 0..nx {
                        push_link(
                            out,
                            positions,
                            idx(i, j + r),
                            idx(i, j + r + 2),
                            material.bend,
                            ConstraintKind::Bend,
                        )?;
                    }
                }
            }
            j += 4;
        }
        push_range(ranges, start, out.len());
    }
    Ok(())
}

/// Builds a grid's stretch, shear, and bend constraints already partitioned
/// into 12 vertex-disjoint, kind-uniform colour batches.
pub(crate) fn build_grid_batches(
    positions: &[Vec3],
    columns: usize,
    rows: usize,
    material: ClothMaterial,
) -> Result<ConstraintBatches, PhysicsError> {
    let ny = rows + 1;
    let nx = columns + 1;
    let mut constraints = Vec::with_capacity(columns * ny + nx * rows + 4 * columns * rows);
    let mut ranges = Vec::with_capacity(12);
    add_stretch_and_shear(
        &mut constraints,
        &mut ranges,
        positions,
        columns,
        rows,
        material,
    )?;
    add_bend(
        &mut constraints,
        &mut ranges,
        positions,
        columns,
        rows,
        material,
    )?;
    Ok(ConstraintBatches {
        constraints,
        ranges,
    })
}
