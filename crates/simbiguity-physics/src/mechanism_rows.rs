//! How the solver applies a [`Coupling`]'s rules: the sequential-impulse
//! rows behind the gears, ratchets, cams, locks and escapements of
//! [`crate::mechanisms`].
//!
//! A rule `C = Σ cᵢ·qᵢ` is pushed along each joint's coordinate through a
//! [`Handle`]. The push `λ` that fixes the rule's speed `Ċ = Σ cᵢ·q̇ᵢ` is
//! `−Ċ / K`, where `K = Σ cᵢ²·(compliance of qᵢ)`: the inverse of how
//! heavy the rule feels. A one-sided rule (a ratchet's pawl, a lock's
//! stump) may only push one way, so its total impulse is clamped at zero.

use alloc::vec::Vec;

use crate::impulse::{Softness, SolverBody};
use crate::joint_rows::{handle, Handle};
use crate::joints::Joint;
use crate::mechanisms::Coupling;
use crate::rigid::RigidBody;

/// One scalar rule: `C = Σ coef·q(joint)` (already offset) must be zero,
/// or with `one_sided`, at least zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rule {
    pub(crate) terms: [(usize, f64); 2],
    pub(crate) len: usize,
    pub(crate) c: f64,
    pub(crate) one_sided: bool,
}

impl Rule {
    /// `coef·q(joint)` with value `c`.
    pub(crate) fn one(joint: usize, coef: f64, c: f64, one_sided: bool) -> Rule {
        Rule {
            terms: [(joint, coef), (joint, 0.0)],
            len: 1,
            c,
            one_sided,
        }
    }

    /// `c1·q(j1) + c2·q(j2)` with value `c`.
    pub(crate) fn two(t1: (usize, f64), t2: (usize, f64), c: f64, one_sided: bool) -> Rule {
        Rule {
            terms: [t1, t2],
            len: 2,
            c,
            one_sided,
        }
    }

    /// Which way the rule pushes: rules with the same signature can share
    /// warm-started impulse.
    pub(crate) fn signature(&self) -> [(usize, bool); 2] {
        let s = |(j, c): (usize, f64)| (j, c > 0.0);
        [s(self.terms[0]), s(self.terms[1])]
    }
}

/// The handles on a rule's joints, or `None` if any is missing.
fn handles(
    rule: &Rule,
    joints: &[Joint],
    bodies: &[RigidBody],
    solver: &[SolverBody],
) -> Option<[Option<Handle>; 2]> {
    let mut out = [None, None];
    for (slot, &(j, _)) in out.iter_mut().zip(&rule.terms[..rule.len]) {
        *slot = Some(handle(joints.get(j)?, bodies, solver)?);
    }
    Some(out)
}

/// Pushes `lambda` along the rule: `coef·lambda` on each joint.
fn push(rule: &Rule, hs: &[Option<Handle>; 2], solver: &mut [SolverBody], lambda: f64) {
    for (h, &(_, coef)) in hs.iter().zip(&rule.terms) {
        if let Some(h) = h {
            h.push(solver, coef * lambda);
        }
    }
}

/// The rule's compliance `K = Σ cᵢ²·complianceᵢ` (1 / effective mass) and
/// its speed `Ċ = Σ cᵢ·q̇ᵢ` right now.
fn rule_compliance_and_speed(
    rule: &Rule,
    hs: &[Option<Handle>; 2],
    solver: &[SolverBody],
) -> (f64, f64) {
    let mut k = 0.0;
    let mut v = 0.0;
    for (h, &(_, coef)) in hs.iter().zip(&rule.terms) {
        if let Some(h) = h {
            k += coef * coef * h.compliance;
            v += coef * h.speed(solver);
        }
    }
    (k, v)
}

/// The soft-step terms `(bias rate, mass scale, impulse scale)`: those of
/// `soft` when drift is being pulled back, or `(0, 1, 0)` for the relax
/// pass, which only fixes speeds.
fn soft_terms(soft: Option<&Softness>) -> (f64, f64, f64) {
    match soft {
        Some(s) => (s.bias_rate, s.mass_scale, s.impulse_scale),
        None => (0.0, 1.0, 0.0),
    }
}

/// The `(bias, mass scale, impulse scale)` one rule uses this sweep. A
/// one-sided rule still short of its edge (`C > 0`) is *speculative*, as
/// for joint limits: it only stops the coordinates closing more than the
/// gap `C` in this sub-step of `h` s, so it is rigid with bias `C/h`.
/// Otherwise it is the soft spring of `terms`.
fn rule_bias(rule: &Rule, h: f64, terms: (f64, f64, f64)) -> (f64, f64, f64) {
    let (bias_rate, mass_scale, impulse_scale) = terms;
    if rule.one_sided && rule.c > 0.0 {
        (rule.c / h, 1.0, 0.0)
    } else {
        (bias_rate * rule.c, mass_scale, impulse_scale)
    }
}

/// Re-applies last sub-step's impulses where the rule still pushes the
/// same way, and forgets them where it does not (a ratchet released, an
/// escapement's pallet changed).
fn warm_start_coupling(
    c: &mut Coupling,
    joints: &[Joint],
    bodies: &[RigidBody],
    solver: &mut [SolverBody],
) {
    let rules = c.rules(joints, bodies);
    for (slot, rule) in rules.iter().enumerate() {
        let Some(rule) = rule else {
            c.impulses[slot] = 0.0;
            continue;
        };
        if rule.signature() != c.signatures[slot] {
            c.signatures[slot] = rule.signature();
            c.impulses[slot] = 0.0;
            continue;
        }
        if let Some(hs) = handles(rule, joints, bodies, solver) {
            push(rule, &hs, solver, c.impulses[slot]);
        }
    }
}

/// One sweep over a coupling's rules, like a joint's limit: with `soft`,
/// drift is pulled back; without, only speeds are fixed (relax pass).
fn solve_coupling(
    c: &mut Coupling,
    joints: &[Joint],
    bodies: &[RigidBody],
    solver: &mut [SolverBody],
    h: f64,
    soft: Option<&Softness>,
) {
    let terms = soft_terms(soft);
    let rules = c.rules(joints, bodies);
    for (slot, rule) in rules.iter().enumerate() {
        let Some(rule) = rule else { continue };
        let Some(hs) = handles(rule, joints, bodies, solver) else {
            continue;
        };
        let (k, v) = rule_compliance_and_speed(rule, &hs, solver);
        if k <= 0.0 {
            continue;
        }
        let (bias, ms, is) = rule_bias(rule, h, terms);
        let old = c.impulses[slot];
        let mut new = old - (ms / k) * (v + bias) - is * old;
        if rule.one_sided {
            new = new.max(0.0);
        }
        c.impulses[slot] = new;
        push(rule, &hs, solver, new - old);
    }
}

/// Once per sub-step: lets every valid coupling update its state (turn
/// counts, ratchet tooth, escapement pallet), then warm-starts it.
pub(crate) fn warm_start_couplings(
    couplings: &mut [Coupling],
    joints: &[Joint],
    bodies: &[RigidBody],
    solver: &mut [SolverBody],
) {
    let n = bodies.len();
    for c in couplings.iter_mut().filter(|c| c.valid(joints, n)) {
        c.begin_substep(joints, bodies);
        warm_start_coupling(c, joints, bodies, solver);
    }
}

/// One solver sweep over every valid coupling (see [`solve_coupling`]).
pub(crate) fn solve_couplings(
    couplings: &mut [Coupling],
    joints: &[Joint],
    bodies: &[RigidBody],
    solver: &mut [SolverBody],
    h: f64,
    soft: Option<&Softness>,
) {
    let n = bodies.len();
    for c in couplings.iter_mut().filter(|c| c.valid(joints, n)) {
        solve_coupling(c, joints, bodies, solver, h, soft);
    }
}

/// Bodies a coupling ties together, as pairs: they wake together and
/// fall asleep together (a gear cannot sleep while its driver turns).
pub(crate) fn coupling_links(couplings: &[Coupling], joints: &[Joint]) -> Vec<(usize, usize)> {
    let mut links = Vec::new();
    for c in couplings {
        let mut bodies = Vec::new();
        for j in c.joints() {
            if let Some(j) = joints.get(j.index()) {
                bodies.push(j.b.index());
                bodies.extend(j.a.map(crate::id::BodyId::index));
            }
        }
        for w in bodies.windows(2) {
            if w[0] != w[1] {
                links.push((w[0], w[1]));
            }
        }
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    use simbiguity_math::Vec3;

    use crate::id::{BodyId, JointId};
    use crate::rigid::RigidBody;

    /// Two 1 kg, 10 cm boxes, each on a hinge about z at its centre: the
    /// smallest pair of joints a gear rule can tie.
    fn two_hinges() -> (Vec<RigidBody>, Vec<Joint>, Vec<SolverBody>) {
        let half = Vec3::new(0.1, 0.1, 0.1);
        let bodies = alloc::vec![
            RigidBody::new_box(1.0, half, Vec3::ZERO).unwrap(),
            RigidBody::new_box(1.0, half, Vec3::new(1.0, 0.0, 0.0)).unwrap(),
        ];
        let joints = alloc::vec![
            Joint::hinge(&bodies, None, BodyId(0), Vec3::ZERO, Vec3::Z).unwrap(),
            Joint::hinge(&bodies, None, BodyId(1), Vec3::new(1.0, 0.0, 0.0), Vec3::Z).unwrap(),
        ];
        let mut solver: Vec<SolverBody> = bodies
            .iter()
            .map(|b| SolverBody {
                v: Vec3::ZERO,
                w: Vec3::ZERO,
                inv_mass: b.inv_mass,
                axes: [Vec3::X, Vec3::Y, Vec3::Z],
                inv_i: b.inv_inertia_body,
            })
            .collect();
        solver.push(SolverBody::FIXED);
        (bodies, joints, solver)
    }

    /// The relax pass (no softness) fixes speeds only: no bias, full
    /// mass, no impulse decay.
    #[test]
    fn relax_pass_has_no_bias_and_full_mass() {
        assert_eq!(soft_terms(None), (0.0, 1.0, 0.0));
    }

    /// With softness, the rule uses the spring's own terms.
    #[test]
    fn soft_pass_uses_the_springs_terms() {
        let s = Softness::new(30.0, 1.0, 1.0 / 720.0);
        assert_eq!(
            soft_terms(Some(&s)),
            (s.bias_rate, s.mass_scale, s.impulse_scale)
        );
    }

    /// A ratchet pawl still 1 mrad short of its tooth, in a 1 ms
    /// sub-step: speculative, so it stops the wheel closing more than
    /// 1 mrad this sub-step — bias 0.001 / 0.001 = 1 rad/s, rigid.
    #[test]
    fn a_one_sided_rule_short_of_its_edge_is_speculative() {
        let rule = Rule::one(0, 1.0, 0.001, true);
        let (bias, ms, is) = rule_bias(&rule, 0.001, (50.0, 0.9, 0.1));
        assert!((bias - 1.0).abs() < 1e-12);
        assert_eq!((ms, is), (1.0, 0.0));
    }

    /// A one-sided rule pushed past its edge (C < 0) is pulled back by the
    /// soft spring, like a two-sided rule: bias = rate·C.
    #[test]
    fn a_one_sided_rule_past_its_edge_is_soft() {
        let rule = Rule::one(0, 1.0, -0.002, true);
        let (bias, ms, is) = rule_bias(&rule, 0.001, (50.0, 0.9, 0.1));
        assert!((bias + 0.1).abs() < 1e-12);
        assert_eq!((ms, is), (0.9, 0.1));
    }

    /// A two-sided gear rule is always soft, even with positive drift.
    #[test]
    fn a_two_sided_rule_is_always_soft() {
        let rule = Rule::one(0, 1.0, 0.002, false);
        let (bias, ms, is) = rule_bias(&rule, 0.001, (50.0, 0.9, 0.1));
        assert!((bias - 0.1).abs() < 1e-12);
        assert_eq!((ms, is), (0.9, 0.1));
    }

    /// A 2:1 gear rule `θ₁ + 2·θ₀` over two identical hinges feels
    /// 1² + 2² = 5 times as compliant as one hinge alone, and with hinge 0
    /// turning at 1 rad/s its speed is 2·1 = 2 rad/s.
    #[test]
    fn a_gear_rules_compliance_weights_each_joint_by_its_ratio_squared() {
        let (bodies, joints, mut solver) = two_hinges();
        solver[0].w = Vec3::new(0.0, 0.0, 1.0);
        let rule = Rule::two((1, 1.0), (0, 2.0), 0.0, false);
        let hs = handles(&rule, &joints, &bodies, &solver).unwrap();
        let one = hs[0].unwrap().compliance;
        let (k, v) = rule_compliance_and_speed(&rule, &hs, &solver);
        assert!((k - 5.0 * one).abs() < 1e-9 * one, "{k} vs {one}");
        assert!((v - 2.0).abs() < 1e-12, "{v}");
    }

    /// A rule naming a joint that does not exist has no handles, so the
    /// solver skips it instead of indexing out of range.
    #[test]
    fn a_rule_on_a_missing_joint_has_no_handles() {
        let (bodies, joints, solver) = two_hinges();
        let rule = Rule::one(7, 1.0, 0.0, false);
        assert!(handles(&rule, &joints, &bodies, &solver).is_none());
    }

    /// One solve of a rigid gear rule leaves the pair turning in step:
    /// afterwards `θ̇₁ + 2·θ̇₀ = 0` (relax pass, no drift).
    #[test]
    fn solving_a_gear_rule_makes_its_speed_zero() {
        let (bodies, joints, mut solver) = two_hinges();
        solver[0].w = Vec3::new(0.0, 0.0, 1.0);
        let mut c = Coupling::gear_pair(JointId(0), JointId(1), 2, 1).unwrap();
        c.begin_substep(&joints, &bodies);
        solve_coupling(&mut c, &joints, &bodies, &mut solver, 1.0 / 720.0, None);
        let speed = solver[1].w.z + 2.0 * solver[0].w.z;
        assert!(speed.abs() < 1e-9, "{speed}");
    }

    /// Two gears on hinges are one link for sleeping: the driver and the
    /// follower wake and sleep together.
    #[test]
    fn a_gear_pair_links_its_two_bodies() {
        let (_, joints, _) = two_hinges();
        let c = Coupling::gear_pair(JointId(0), JointId(1), 21, 9).unwrap();
        assert_eq!(coupling_links(&[c], &joints), alloc::vec![(0, 1)]);
    }

    /// A ratchet watches one joint on one body: nothing to link.
    #[test]
    fn a_ratchet_links_nothing() {
        let (_, joints, _) = two_hinges();
        let c = Coupling::ratchet(JointId(0), 20).unwrap();
        assert!(coupling_links(&[c], &joints).is_empty());
    }
}
