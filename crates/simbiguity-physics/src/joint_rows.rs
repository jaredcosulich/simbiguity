//! How a [`Joint`] is solved: its rules as *rows* of the sequential-impulse
//! solver.
//!
//! [`crate::joints`] says what a joint is; this module turns it into
//! impulses. Each sub-step the solver first re-applies last sub-step's
//! impulses ([`warm_start_joint`]), then sweeps every joint's rules
//! ([`solve_joint`]) in three groups:
//!
//! 1. **along the free coordinate** (hinge angle or slider travel): the
//!    door closer's spring, the motor and the limits;
//! 2. **orientation**: a hinge keeps its axis lined up; a slider or weld
//!    keeps its whole orientation;
//! 3. **position**: the pin stays together (a slider: the line does).

use simbiguity_math::Vec3;

use crate::contacts::tangent_basis;
use crate::impulse::{apply, apply_angular, relative_velocity, Softness, SolverBody};
use crate::joints::{hinge_angle, pose, Joint, JointKind};
use crate::rigid::RigidBody;

/// One scalar rule on the two bodies: its *Jacobian*. An impulse `λ`
/// along it moves `a` by `−lin·λ` and turns it by `−ang_a·λ`, and moves
/// `b` by `+lin·λ`, turning it by `+ang_b·λ`. The rule's speed is
/// `lin·(v_b − v_a) + ang_b·ω_b − ang_a·ω_a`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Row {
    lin: Vec3,
    ang_a: Vec3,
    ang_b: Vec3,
}

impl Row {
    pub(crate) fn angular(axis: Vec3) -> Row {
        Row {
            lin: Vec3::ZERO,
            ang_a: axis,
            ang_b: axis,
        }
    }

    /// A rule on the gap `d = p_b − p_a` measured along direction `n`
    /// fixed in body `a`: `C = d·n`.
    pub(crate) fn along(n: Vec3, ra: Vec3, rb: Vec3, d: Vec3) -> Row {
        Row {
            lin: n,
            ang_a: (ra + d).cross(n),
            ang_b: rb.cross(n),
        }
    }

    /// The effective mass: how much impulse it takes to change the rule's
    /// speed by 1. Zero when neither body can move.
    pub(crate) fn mass(&self, sa: &SolverBody, sb: &SolverBody) -> f64 {
        let k = (sa.inv_mass + sb.inv_mass) * self.lin.length_squared()
            + self.ang_a.dot(sa.inv_inertia(self.ang_a))
            + self.ang_b.dot(sb.inv_inertia(self.ang_b));
        if k > 0.0 {
            1.0 / k
        } else {
            0.0
        }
    }

    pub(crate) fn speed(&self, sa: &SolverBody, sb: &SolverBody) -> f64 {
        self.lin.dot(sb.v - sa.v) + self.ang_b.dot(sb.w) - self.ang_a.dot(sa.w)
    }

    pub(crate) fn apply(&self, solver: &mut [SolverBody], a: usize, b: usize, lambda: f64) {
        let sa = solver[a];
        solver[a].v -= self.lin * (lambda * sa.inv_mass);
        solver[a].w -= sa.inv_inertia(self.ang_a * lambda);
        let sb = solver[b];
        solver[b].v += self.lin * (lambda * sb.inv_mass);
        solver[b].w += sb.inv_inertia(self.ang_b * lambda);
    }
}

/// Solves `K·x = r` for a 3×3 matrix given by its columns (Cramer's rule).
pub(crate) fn solve3(c: [Vec3; 3], r: Vec3) -> Option<Vec3> {
    let det = c[0].dot(c[1].cross(c[2]));
    // `is_finite` also catches NaN, for which every comparison is false.
    if det.abs() <= 1e-300 || !det.is_finite() {
        return None;
    }
    let x = Vec3::new(
        r.dot(c[1].cross(c[2])),
        c[0].dot(r.cross(c[2])),
        c[0].dot(c[1].cross(r)),
    );
    Some(x * (1.0 / det))
}

/// The joint's geometry right now.
struct Frame {
    /// Lever arms from each centre to its pin.
    ra: Vec3,
    rb: Vec3,
    /// From `a`'s pin to `b`'s pin (zero when the joint holds).
    d: Vec3,
    /// The axis in the world.
    axis: Vec3,
    qa: simbiguity_math::Quat,
    qb: simbiguity_math::Quat,
}

fn frame(j: &Joint, bodies: &[RigidBody]) -> Frame {
    let (pos_a, qa) = pose(bodies, j.a);
    let body = &bodies[j.b];
    let pa = pos_a + qa.rotate(j.anchor_a);
    let pb = body.to_world(j.anchor_b);
    Frame {
        ra: pa - pos_a,
        rb: pb - body.position,
        d: pb - pa,
        axis: qa.rotate(j.axis_a),
        qa,
        qb: body.orientation,
    }
}

/// The pin's effective-mass matrix `K` (by columns): an impulse `P` at the
/// pin changes the two bodies' relative velocity there by
/// `K·P = (m_a⁻¹ + m_b⁻¹)P + (I_a⁻¹(r_a×P))×r_a + (I_b⁻¹(r_b×P))×r_b`.
fn pin_matrix(f: &Frame, sa: &SolverBody, sb: &SolverBody) -> [Vec3; 3] {
    let k = |e: Vec3| {
        e * (sa.inv_mass + sb.inv_mass)
            + sa.inv_inertia(f.ra.cross(e)).cross(f.ra)
            + sb.inv_inertia(f.rb.cross(e)).cross(f.rb)
    };
    [k(Vec3::X), k(Vec3::Y), k(Vec3::Z)]
}

/// The effective mass for turning a hinge about its axis *while the pin
/// holds*: a door turns about its hinge, not its middle, so it resists
/// with its inertia about the hinge (`I_centre + m·r²`, the parallel-axis
/// theorem), not about its centre.
///
/// In matrix terms it is the Schur complement `k_axis − g·K⁻¹·g`, where
/// `g` is how a twist about the axis moves the pin and `K` is the pin's
/// own effective mass ([`pin_matrix`]).
///
/// Returns that mass and `x = K⁻¹·g`: each twist `λ` about the axis is
/// paired with the pin impulse `−x·λ` that keeps the pin still, so a door
/// stop, a lock or a motor gets its impulse right in one sweep instead of
/// fighting the pin (and two such rules in a row cannot egg each other
/// on).
fn hinge_axial_mass(f: &Frame, sa: &SolverBody, sb: &SolverBody) -> (f64, Option<Vec3>) {
    let ax = f.axis;
    let k_axis = ax.dot(sa.inv_inertia(ax)) + ax.dot(sb.inv_inertia(ax));
    let g = sb.inv_inertia(ax).cross(f.rb) + sa.inv_inertia(ax).cross(f.ra);
    let x = solve3(pin_matrix(f, sa, sb), g);
    let k = k_axis - x.map_or(0.0, |x| g.dot(x));
    if k > 1e-12 * k_axis && k > 0.0 {
        (1.0 / k, x)
    } else if k_axis > 0.0 {
        (1.0 / k_axis, None)
    } else {
        (0.0, None)
    }
}

/// The rule along the free coordinate (hinge: turn about the axis;
/// slider: slide along it).
fn axial_row(kind: JointKind, f: &Frame) -> Row {
    match kind {
        JointKind::Slider => Row::along(f.axis, f.ra, f.rb, f.d),
        _ => Row::angular(f.axis),
    }
}

/// A handle on one joint's free coordinate, for rules that tie several
/// joints together ([`crate::mechanisms`]): how to push along the
/// coordinate, how hard that is, and how fast it is changing.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Handle {
    a: usize,
    b: usize,
    row: Row,
    ra: Vec3,
    rb: Vec3,
    /// The pin impulse paired with each unit of push (hinges), so the
    /// push turns the body about its pin, not its middle.
    couple: Option<Vec3>,
    /// 1 / effective mass: how much the coordinate's speed changes per
    /// unit of impulse along it.
    pub(crate) compliance: f64,
}

impl Handle {
    /// The coordinate's speed (rad/s or m/s) right now.
    pub(crate) fn speed(&self, solver: &[SolverBody]) -> f64 {
        self.row.speed(&solver[self.a], &solver[self.b])
    }

    /// Pushes along the coordinate with impulse `lambda` (N·m·s or N·s).
    pub(crate) fn push(&self, solver: &mut [SolverBody], lambda: f64) {
        self.row.apply(solver, self.a, self.b, lambda);
        if let Some(x) = self.couple {
            apply(solver, self.a, self.b, self.ra, self.rb, x * -lambda);
        }
    }
}

/// The handle on joint `j`'s free coordinate (hinge angle or slider
/// travel). Ball and fixed joints have none.
pub(crate) fn handle(j: &Joint, bodies: &[RigidBody], solver: &[SolverBody]) -> Option<Handle> {
    if !matches!(j.kind, JointKind::Hinge | JointKind::Slider) || j.b >= bodies.len() {
        return None;
    }
    let (a, b) = solver_indices(j, bodies.len());
    let f = frame(j, bodies);
    let row = axial_row(j.kind, &f);
    let (m, couple) = match j.kind {
        JointKind::Hinge => hinge_axial_mass(&f, &solver[a], &solver[b]),
        _ => (row.mass(&solver[a], &solver[b]), None),
    };
    Some(Handle {
        a,
        b,
        row,
        ra: f.ra,
        rb: f.rb,
        couple,
        compliance: if m > 0.0 { 1.0 / m } else { 0.0 },
    })
}

/// Indices of the joint's bodies in the solver array (`fixed` for the
/// world).
pub(crate) fn solver_indices(j: &Joint, fixed: usize) -> (usize, usize) {
    (j.a.unwrap_or(fixed), j.b)
}

/// Applies last sub-step's impulses again (warm starting). The spring's
/// impulse is not carried over: it is the spring's push during one
/// sub-step, worked out afresh each time.
pub(crate) fn warm_start_joint(j: &mut Joint, bodies: &[RigidBody], solver: &mut [SolverBody]) {
    let (a, b) = solver_indices(j, bodies.len());
    j.impulses.spring = 0.0;
    // A motor taken off (`motor = None`) must stop pushing at once, not
    // keep replaying its last impulse.
    if j.motor.is_none() {
        j.impulses.motor = 0.0;
    }
    let f = frame(j, bodies);
    let imp = j.impulses;
    apply(solver, a, b, f.ra, f.rb, imp.point);
    apply_angular(solver, a, b, imp.angular);
    if imp.perp != Vec3::ZERO {
        Row::along(imp.perp, f.ra, f.rb, f.d).apply(solver, a, b, 1.0);
    }
    let axial = imp.lower - imp.upper + imp.motor;
    if axial != 0.0 {
        axial_row(j.kind, &f).apply(solver, a, b, axial);
    }
}

/// How soft this sweep's rules are: `(bias_rate, mass_scale,
/// impulse_scale)`. Without a [`Softness`] (the relax pass) a rule only
/// fixes velocity: no drift correction, full mass, nothing forgotten.
fn scales(soft: Option<&Softness>) -> (f64, f64, f64) {
    match soft {
        Some(s) => (s.bias_rate, s.mass_scale, s.impulse_scale),
        None => (0.0, 1.0, 0.0),
    }
}

/// One sweep over a joint's rules. With `soft`, drift is pulled back by
/// the joint spring and the door-closer spring acts; without, only the
/// velocity rules apply (the relax pass; see [`crate::solver`]).
pub(crate) fn solve_joint(
    j: &mut Joint,
    bodies: &[RigidBody],
    solver: &mut [SolverBody],
    h: f64,
    soft: Option<&Softness>,
) {
    let ab = solver_indices(j, bodies.len());
    let f = frame(j, bodies);
    if matches!(j.kind, JointKind::Hinge | JointKind::Slider) {
        solve_axial(j, &f, solver, ab, h, soft);
    }
    solve_orientation(j, &f, solver, ab, scales(soft));
    solve_position(j, &f, solver, ab, scales(soft));
}

/// The rules along a hinge's or slider's free coordinate: spring, motor
/// and limits, in that order.
fn solve_axial(
    j: &mut Joint,
    f: &Frame,
    solver: &mut [SolverBody],
    (a, b): (usize, usize),
    h: f64,
    soft: Option<&Softness>,
) {
    let (bias_rate, mass_scale, impulse_scale) = scales(soft);
    let row = axial_row(j.kind, f);
    let (m, couple) = match j.kind {
        JointKind::Hinge => hinge_axial_mass(f, &solver[a], &solver[b]),
        _ => (row.mass(&solver[a], &solver[b]), None),
    };
    let mut point = j.impulses.point;
    let mut push = |solver: &mut [SolverBody], lambda: f64| {
        row.apply(solver, a, b, lambda);
        if let Some(x) = couple {
            let p = x * -lambda;
            apply(solver, a, b, f.ra, f.rb, p);
            point += p;
        }
    };
    let x = match j.kind {
        JointKind::Hinge => hinge_angle(f.qa, f.qb, j.reference, j.axis_a),
        _ => f.d.dot(f.axis),
    };

    // Spring and damper, implicit (Catto's soft constraint): the
    // impulse is the spring's push at the *end* of the sub-step,
    // `γ = 1/(h(c + hk))` acting as a compliance.
    if let (Some(s), Some(_)) = (j.spring, soft) {
        let g = h * (s.damping + h * s.stiffness);
        if g > 0.0 && m > 0.0 {
            let gamma = 1.0 / g;
            let bias = (x - s.rest) * h * s.stiffness * gamma;
            let k = 1.0 / m + gamma;
            let delta = -(row.speed(&solver[a], &solver[b]) + bias + gamma * j.impulses.spring) / k;
            j.impulses.spring += delta;
            push(solver, delta);
        }
    }

    // Motor: drive the speed, with at most `max_force` over the step.
    if let Some(mo) = j.motor {
        let max = mo.max_force * h;
        let old = j.impulses.motor;
        let delta = -m * (row.speed(&solver[a], &solver[b]) - mo.speed);
        let new = (old + delta).clamp(-max, max);
        j.impulses.motor = new;
        push(solver, new - old);
    }

    // Limits: "not below lower" pushes up, "not above upper" pushes
    // down. Short of the limit, the rule only stops the joint from
    // reaching past it this sub-step (speculative, as for contacts).
    if let Some(lim) = j.limit {
        for upper in [false, true] {
            let (gap, sign) = if upper {
                (lim.upper - x, -1.0)
            } else {
                (x - lim.lower, 1.0)
            };
            let (bias, ms, is) = if gap > 0.0 {
                (gap / h, 1.0, 0.0)
            } else {
                (bias_rate * gap, mass_scale, impulse_scale)
            };
            let old = if upper {
                j.impulses.upper
            } else {
                j.impulses.lower
            };
            let v = sign * row.speed(&solver[a], &solver[b]);
            let new = (old - m * ms * (v + bias) - is * old).max(0.0);
            if upper {
                j.impulses.upper = new;
            } else {
                j.impulses.lower = new;
            }
            push(solver, sign * (new - old));
        }
    }
    j.impulses.point = point;
}

/// The rules on orientation: a hinge keeps its axis lined up, a slider or
/// weld keeps its whole orientation, a ball is free.
fn solve_orientation(
    j: &mut Joint,
    f: &Frame,
    solver: &mut [SolverBody],
    (a, b): (usize, usize),
    (bias_rate, mass_scale, impulse_scale): (f64, f64, f64),
) {
    match j.kind {
        JointKind::Hinge => {
            // Keep b's copy of the axis lined up with a's: the error
            // `axis_a × axis_b` lies across the axis; two rules zero it.
            let axis_b = f.qb.rotate(j.reference.conjugate().rotate(j.axis_a));
            let err = f.axis.cross(axis_b);
            let (p1, p2) = tangent_basis(f.axis);
            let mut total = Vec3::ZERO;
            for p in [p1, p2] {
                let row = Row::angular(p);
                let m = row.mass(&solver[a], &solver[b]);
                let old = j.impulses.angular.dot(p);
                let c = err.dot(p);
                let v = row.speed(&solver[a], &solver[b]);
                let delta = -m * mass_scale * (v + bias_rate * c) - impulse_scale * old;
                row.apply(solver, a, b, delta);
                total += p * (old + delta);
            }
            j.impulses.angular = total;
        }
        JointKind::Slider | JointKind::Fixed => {
            // b must keep the orientation `q_a·ref`. The leftover turn
            // `q_b·(q_a·ref)⁻¹` is small: about (1, ½φ) for a turn φ.
            let mut q = f.qb * (f.qa * j.reference).conjugate();
            if q.w < 0.0 {
                q = -q;
            }
            let c = q.xyz() * 2.0;
            let (sa, sb) = (solver[a], solver[b]);
            let cols = [Vec3::X, Vec3::Y, Vec3::Z].map(|e| sa.inv_inertia(e) + sb.inv_inertia(e));
            let v = sb.w - sa.w;
            if let Some(x) = solve3(cols, v + c * bias_rate) {
                let delta = -(x * mass_scale) - j.impulses.angular * impulse_scale;
                j.impulses.angular += delta;
                apply_angular(solver, a, b, delta);
            }
        }
        JointKind::Ball => {}
    }
}

/// The rules on position: the pin (or, for a slider, the line) holds.
fn solve_position(
    j: &mut Joint,
    f: &Frame,
    solver: &mut [SolverBody],
    (a, b): (usize, usize),
    (bias_rate, mass_scale, impulse_scale): (f64, f64, f64),
) {
    match j.kind {
        JointKind::Slider => {
            let (p1, p2) = tangent_basis(f.axis);
            let mut total = Vec3::ZERO;
            for p in [p1, p2] {
                let row = Row::along(p, f.ra, f.rb, f.d);
                let m = row.mass(&solver[a], &solver[b]);
                let old = j.impulses.perp.dot(p);
                let c = f.d.dot(p);
                let v = row.speed(&solver[a], &solver[b]);
                let delta = -m * mass_scale * (v + bias_rate * c) - impulse_scale * old;
                row.apply(solver, a, b, delta);
                total += p * (old + delta);
            }
            j.impulses.perp = total;
        }
        _ => {
            let (sa, sb) = (solver[a], solver[b]);
            let cols = pin_matrix(f, &sa, &sb);
            let v = relative_velocity(&sa, &sb, f.ra, f.rb);
            if let Some(x) = solve3(cols, v + f.d * bias_rate) {
                let delta = -(x * mass_scale) - j.impulses.point * impulse_scale;
                j.impulses.point += delta;
                apply(solver, a, b, f.ra, f.rb, delta);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cramer's rule on a textbook system: x + y = 3, y + z = 5, x + z = 4
    /// has the answer (1, 2, 3). The joint solver uses this 3×3 solve to
    /// find the one impulse that stops a hinge pin moving in every
    /// direction at once.
    #[test]
    fn solve3_finds_the_textbook_answer() {
        // Columns of [[1,1,0],[0,1,1],[1,0,1]].
        let cols = [
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 1.0),
        ];
        let x = solve3(cols, Vec3::new(3.0, 5.0, 4.0)).unwrap();
        assert!((x - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-12, "{x:?}");
    }

    /// A singular matrix (two equal columns) has no single answer; the
    /// solve says so instead of dividing by zero, so a joint between two
    /// immovable bodies applies nothing.
    #[test]
    fn solve3_refuses_a_singular_matrix() {
        let c = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(solve3([c, c, Vec3::Z], Vec3::X), None);
    }

    /// The effective mass of a pure twist on a free unit cube (I = m·s²/6
    /// = 1/6 for m = 1, s = 1) against the fixed world is just that
    /// inertia: it takes 1/6 N·m·s to change the spin by 1 rad/s.
    #[test]
    fn angular_row_mass_is_the_moment_of_inertia() {
        let cube = RigidBody::new_box(1.0, Vec3::new(0.5, 0.5, 0.5), Vec3::ZERO).unwrap();
        let sb = SolverBody {
            v: Vec3::ZERO,
            w: Vec3::ZERO,
            inv_mass: cube.inv_mass,
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            inv_i: cube.inv_inertia_body,
        };
        let m = Row::angular(Vec3::Z).mass(&SolverBody::FIXED, &sb);
        assert!((m - 1.0 / 6.0).abs() < 1e-12, "{m}");
    }

    /// Nothing can move a joint between two immovable things, so its
    /// effective mass is zero (not infinite): the solver then applies no
    /// impulse at all.
    #[test]
    fn row_mass_between_fixed_bodies_is_zero() {
        let row = Row::along(Vec3::X, Vec3::Y, Vec3::Y, Vec3::ZERO);
        assert_eq!(row.mass(&SolverBody::FIXED, &SolverBody::FIXED), 0.0);
    }

    /// A door turning about its hinge resists with its inertia about the
    /// hinge, not its middle: for a 20 kg door 0.9 m wide that is
    /// I = m·w²/12 + m·(w/2)² = m·w²/3 = 5.4 kg·m² (about the vertical,
    /// ignoring its 4 cm thickness: 20·(0.81 + 0.0016)/12 + 20·0.2025 =
    /// 5.4027). The Schur-complement mass must come out at that, not at
    /// the 1.35 kg·m² about the centre.
    #[test]
    fn hinge_axial_mass_uses_the_inertia_about_the_hinge() {
        let door = RigidBody::new_box(20.0, Vec3::new(0.45, 1.0, 0.02), Vec3::new(0.45, 1.0, 0.0))
            .unwrap();
        let bodies = [door];
        let j = Joint::hinge(&bodies, None, 0, Vec3::new(0.0, 1.0, 0.0), Vec3::Y).unwrap();
        let f = frame(&j, &bodies);
        let sb = SolverBody {
            v: Vec3::ZERO,
            w: Vec3::ZERO,
            inv_mass: bodies[0].inv_mass,
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            inv_i: bodies[0].inv_inertia_body,
        };
        let (m, couple) = hinge_axial_mass(&f, &SolverBody::FIXED, &sb);
        let expected = 20.0 * (0.81 + 0.0016) / 12.0 + 20.0 * 0.2025;
        assert!((m - expected).abs() < 1e-9, "{m} vs {expected}");
        assert!(couple.is_some());
    }

    /// A joint to the world uses the solver's extra "fixed world" slot,
    /// which sits after the last body.
    #[test]
    fn solver_indices_put_the_world_in_the_fixed_slot() {
        let bodies = [RigidBody::new_box(1.0, Vec3::new(0.1, 0.1, 0.1), Vec3::ZERO).unwrap()];
        let j = Joint::ball(&bodies, None, 0, Vec3::Y).unwrap();
        assert_eq!(solver_indices(&j, 7), (7, 0));
    }
}
