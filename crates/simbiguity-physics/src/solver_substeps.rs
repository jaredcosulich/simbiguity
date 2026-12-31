//! Substep integration and constraint-solving loops for [`crate::solver`].
//!
//! Bodies coupled by body-body contacts, joints, hands, couplings, or ropes
//! step together across `substeps` in fixed Gauss-Seidel order. Bodies whose
//! only active constraint is a single ground or static-mesh contact (and that
//! have no joints, grips, couplings, or ropes) are mathematically independent
//! during the substep loop and run all `substeps` with their constraint and
//! solver state resident in registers/L1 cache, producing bit-identical results.

#[cfg(not(target_arch = "wasm32"))]
use alloc::vec::Vec;

use simbiguity_math::Vec3;

#[cfg(not(target_arch = "wasm32"))]
use crate::contacts::MAX_MANIFOLD_POINTS;
use crate::hands::grip::{solve_grips, GripImpulse, GripRow};
use crate::impulse::{solve, update_stick_slip, warm_start, Constraint, Softness, SolverBody};
#[cfg(not(target_arch = "wasm32"))]
use crate::impulse::{
    solve_isolated_fixed_a, solve_isolated_fixed_a_4pt_x2, solve_isolated_fixed_a_4pt_x4,
};
use crate::joints::{solve_joint, warm_start_joint, Joint};
use crate::mechanism_rows::{solve_couplings, warm_start_couplings};
use crate::mechanisms::Coupling;
use crate::rigid::RigidBody;
use crate::rope::{check_breaking_ropes, solve_ropes, warm_start_ropes, Rope};
#[cfg(not(target_arch = "wasm32"))]
use crate::vec_inline::{add, scale};

/// Splits `&mut slice` at four strictly ascending indices `i0 < i1 < i2 < i3`.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn four_mut_sorted<T>(slice: &mut [T], idx: [usize; 4]) -> [&mut T; 4] {
    let (s0, rest) = slice.split_at_mut(idx[1]);
    let (s1, rest) = rest.split_at_mut(idx[2] - idx[1]);
    let (s2, s3) = rest.split_at_mut(idx[3] - idx[2]);
    [&mut s0[idx[0]], &mut s1[0], &mut s2[0], &mut s3[0]]
}

/// Splits `&mut slice` at four distinct arbitrary indices, returning mutable
/// references in the caller's requested order (`None` if indices duplicate).
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn four_mut<T>(slice: &mut [T], idx: [usize; 4]) -> Option<[&mut T; 4]> {
    let mut order = [0usize, 1, 2, 3];
    for a in 0..4 {
        for b in (a + 1)..4 {
            if idx[order[b]] < idx[order[a]] {
                order.swap(a, b);
            }
        }
    }
    let sorted = [idx[order[0]], idx[order[1]], idx[order[2]], idx[order[3]]];
    if sorted[0] >= sorted[1] || sorted[1] >= sorted[2] || sorted[2] >= sorted[3] {
        return None;
    }
    let [r0, r1, r2, r3] = four_mut_sorted(slice, sorted);
    let mut slots: [Option<&mut T>; 4] = [None, None, None, None];
    slots[order[0]] = Some(r0);
    slots[order[1]] = Some(r1);
    slots[order[2]] = Some(r2);
    slots[order[3]] = Some(r3);
    let [Some(a), Some(b), Some(c), Some(d)] = slots else {
        return None;
    };
    Some([a, b, c, d])
}

/// Splits `&mut slice` at two distinct indices `i` and `j`, returning mutable
/// references `(slice[i], slice[j])` in original `(i, j)` order.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn two_mut<T>(slice: &mut [T], i: usize, j: usize) -> (&mut T, &mut T) {
    if i < j {
        let (left, right) = slice.split_at_mut(j);
        (&mut left[i], &mut right[0])
    } else {
        let (left, right) = slice.split_at_mut(i);
        (&mut right[0], &mut left[j])
    }
}

/// Solves all isolated single-constraint fixed-A bodies (in 2-wide `F64x2`
/// pairs when `point_count == 4`, and scalar otherwise), returning
/// `(isolated_body_flags, coupled_constraint_indices)`.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
fn solve_isolated_bodies(
    bodies: &mut [RigidBody],
    solver: &mut [SolverBody],
    constraints: &mut [Constraint],
    has_mechanisms: bool,
    substeps: usize,
    iters: usize,
    h: f64,
    inv_h: f64,
    soft: &Softness,
) -> (Vec<bool>, Vec<usize>) {
    let n = bodies.len();
    let mut isolated_body = alloc::vec![false; n];
    let mut coupled_constraints: Vec<usize> = Vec::new();
    if has_mechanisms || constraints.is_empty() {
        coupled_constraints.extend(0..constraints.len());
        return (isolated_body, coupled_constraints);
    }

    let mut counts = alloc::vec![0u16; n];
    let mut non_fixed = alloc::vec![false; n];
    for c in constraints.iter() {
        if c.a < n {
            counts[c.a] = counts[c.a].saturating_add(1);
            non_fixed[c.a] = true;
            non_fixed[c.b] = true;
        }
        counts[c.b] = counts[c.b].saturating_add(1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    let mut iso_4pt: Vec<(usize, usize)> = Vec::new();
    let mut iso_scalar: Vec<(usize, usize)> = Vec::new();
    for (ci, c) in constraints.iter().enumerate() {
        if c.a >= n && counts[c.b] == 1 && !non_fixed[c.b] {
            isolated_body[c.b] = true;
            #[cfg(not(target_arch = "wasm32"))]
            if c.point_count == MAX_MANIFOLD_POINTS {
                iso_4pt.push((ci, c.b));
                continue;
            }
            iso_scalar.push((ci, c.b));
        } else {
            coupled_constraints.push(ci);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut k = 0;
        while k + 3 < iso_4pt.len() {
            let [(ci0, bi0), (ci1, bi1), (ci2, bi2), (ci3, bi3)] =
                [iso_4pt[k], iso_4pt[k + 1], iso_4pt[k + 2], iso_4pt[k + 3]];
            if let (Some(bs), Some(ss)) = (
                four_mut(bodies, [bi0, bi1, bi2, bi3]),
                four_mut(solver, [bi0, bi1, bi2, bi3]),
            ) {
                let cs = four_mut_sorted(constraints, [ci0, ci1, ci2, ci3]);
                solve_isolated_fixed_a_4pt_x4(cs, bs, ss, h, inv_h, substeps, iters, soft);
                k += 4;
                continue;
            }
            break;
        }
        while k + 1 < iso_4pt.len() {
            let (ci0, bi0) = iso_4pt[k];
            let (ci1, bi1) = iso_4pt[k + 1];
            let (c0, c1) = two_mut(constraints, ci0, ci1);
            let (b0, b1) = two_mut(bodies, bi0, bi1);
            let (s0, s1) = two_mut(solver, bi0, bi1);
            solve_isolated_fixed_a_4pt_x2(c0, c1, b0, b1, s0, s1, h, inv_h, substeps, iters, soft);
            k += 2;
        }
        if k < iso_4pt.len() {
            let (ci, bi) = iso_4pt[k];
            solve_isolated_fixed_a(
                &mut constraints[ci],
                &mut bodies[bi],
                &mut solver[bi],
                h,
                inv_h,
                substeps,
                iters,
                soft,
            );
        }
    }
    for (ci, bi) in iso_scalar {
        solve_isolated_fixed_a(
            &mut constraints[ci],
            &mut bodies[bi],
            &mut solver[bi],
            h,
            inv_h,
            substeps,
            iters,
            soft,
        );
    }
    (isolated_body, coupled_constraints)
}

/// Runs `substeps` of force application, warm-starting, contact/joint solving,
/// position/gyroscopic integration, relaxation, and stick-slip updates.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_substeps(
    bodies: &mut [RigidBody],
    solver: &mut [SolverBody],
    constraints: &mut [Constraint],
    joints: &mut [Joint],
    grips: &[GripRow],
    grip_impulses: &mut [GripImpulse],
    couplings: &mut [Coupling],
    ropes: &mut [Rope],
    substeps: usize,
    iters: usize,
    h: f64,
    soft: &Softness,
    joint_soft: &Softness,
    valid: impl Fn(&Joint) -> bool,
) {
    let inv_h = 1.0 / h;
    let has_grips = !grips.is_empty();
    let has_joints = !joints.is_empty();
    let has_couplings = !couplings.is_empty();
    let has_ropes = !ropes.is_empty();
    let has_mechanisms = has_grips || has_joints || has_couplings || has_ropes;

    let (isolated_body, coupled_constraints) = solve_isolated_bodies(
        bodies,
        solver,
        constraints,
        has_mechanisms,
        substeps,
        iters,
        h,
        inv_h,
        soft,
    );

    let moving: Vec<usize> = bodies
        .iter()
        .enumerate()
        .filter_map(|(i, b)| (!isolated_body[i] && (!b.sleeping || b.kinematic)).then_some(i))
        .collect();

    if moving.is_empty() && coupled_constraints.is_empty() && !has_mechanisms {
        return;
    }

    for _ in 0..substeps {
        for &i in &moving {
            let b = &bodies[i];
            if b.kinematic {
                continue;
            }
            let s = &mut solver[i];
            s.v = add(s.v, scale(b.force, b.inv_mass * h));
            if b.torque != Vec3::ZERO {
                s.w = add(s.w, scale(s.inv_inertia(b.torque), h));
            }
        }
        if has_joints {
            for j in joints.iter_mut().filter(|j| valid(j)) {
                warm_start_joint(j, bodies, solver);
            }
        }
        if has_couplings {
            warm_start_couplings(couplings, joints, bodies, solver);
        }
        if has_ropes {
            warm_start_ropes(ropes, bodies, joints, solver);
        }
        for &ci in &coupled_constraints {
            warm_start(&constraints[ci], solver);
        }
        if has_grips {
            grip_impulses.fill(GripImpulse::default());
        }
        for iter in 0..iters {
            if has_grips {
                solve_grips(grips, bodies, solver, grip_impulses, h);
            }
            if has_joints {
                for j in joints.iter_mut().filter(|j| valid(j)) {
                    solve_joint(j, bodies, solver, h, Some(joint_soft));
                }
            }
            if has_couplings {
                solve_couplings(couplings, joints, bodies, solver, h, Some(joint_soft));
            }
            if has_ropes {
                solve_ropes(ropes, bodies, joints, solver, h, Some(joint_soft));
            }
            for &ci in &coupled_constraints {
                solve(
                    &mut constraints[ci],
                    bodies,
                    solver,
                    inv_h,
                    Some(soft),
                    iter == 0,
                );
            }
        }
        if has_ropes {
            check_breaking_ropes(ropes, bodies, joints, solver);
        }
        for &i in &moving {
            let b = &mut bodies[i];
            let s = &mut solver[i];
            b.position = add(b.position, scale(s.v, h));
            if s.w != Vec3::ZERO {
                b.angular_velocity = s.w;
                b.step_gyroscopic(h);
                s.w = b.angular_velocity;
            } else {
                b.angular_velocity = Vec3::ZERO;
            }
        }
        for iter in 0..iters {
            if has_joints {
                for j in joints.iter_mut().filter(|j| valid(j)) {
                    solve_joint(j, bodies, solver, h, None);
                }
            }
            if has_couplings {
                solve_couplings(couplings, joints, bodies, solver, h, None);
            }
            if has_ropes {
                solve_ropes(ropes, bodies, joints, solver, h, None);
            }
            for &ci in &coupled_constraints {
                solve(&mut constraints[ci], bodies, solver, inv_h, None, iter == 0);
            }
        }
        for &ci in &coupled_constraints {
            update_stick_slip(&mut constraints[ci], solver);
        }
    }
}
