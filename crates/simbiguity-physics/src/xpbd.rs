//! Extended position-based dynamics (XPBD): the solver behind cloth and rope.
//!
//! # Why not springs?
//!
//! A tablecloth barely stretches. Modelled with Hooke's-law springs
//! ([`crate::forces::Spring`]) that means a very large stiffness `k`, and an
//! explicit integrator is only stable while the time step is shorter than
//! the spring's period `2π√(m/k)`. Stiff springs therefore force tiny steps.
//!
//! # The position-based idea
//!
//! Position-based dynamics turns the problem around. Each step it first
//! moves every particle as if nothing held it (gravity, drag, its own
//! velocity), then *moves the particles back* until the constraints hold
//! again (each pair of neighbours the right distance apart), and finally
//! reads the velocity off how far each particle actually travelled:
//!
//! ```text
//! v ← v + h·a             predict: forces only
//! x_prev ← x;  x ← x + h·v
//! project x onto the constraints
//! v ← (x − x_prev) / h    the velocity is whatever motion survived
//! ```
//!
//! A constraint is a function `C(x)` that is zero when it is satisfied. For
//! a distance constraint `C = |x_a − x_b| − rest`. Projection moves the two
//! particles along the gradient of `C`, each by an amount proportional to
//! its inverse mass `w = 1/m`, so a heavy particle moves less than a light
//! one and momentum is conserved.
//!
//! # The "extended" part: compliance
//!
//! Plain PBD's stiffness depends on how many times you project per second,
//! so the same cloth looks stretchier at a smaller time step. XPBD (Macklin,
//! Müller and Chentanez, 2016) adds a *compliance* `α`, the inverse of a
//! stiffness (metres per newton), and solves for a Lagrange multiplier `λ`
//! (the constraint's force times `h²`):
//!
//! ```text
//! α̃  = α / h²
//! Δλ = (−C − α̃·λ) / (w_a + w_b + α̃)
//! x_a += w_a·Δλ·n,   x_b −= w_b·Δλ·n      (n = unit vector from b to a)
//! ```
//!
//! Dividing `α` by `h²` is what makes the stiffness a property of the
//! material, not of the step size. `α = 0` is a perfectly rigid link.
//!
//! This module runs XPBD with *small steps* (Macklin et al., 2019): each
//! frame is split into several substeps with one projection pass each, which
//! converges better than many passes over one big step.

use crate::error::PhysicsError;
use simbiguity_math::vec::Vec3;

/// What a distance constraint stands for in a cloth. The solver treats all
/// three the same way; the kind only decides which compliance it gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstraintKind {
    /// Between direct neighbours along a thread: resists stretching.
    Stretch,
    /// Across the diagonal of a cell: resists the weave sliding into a
    /// diamond (shear).
    Shear,
    /// Between particles two apart, across the particle between them:
    /// resists folding. Keeping the far pair apart keeps the hinge between
    /// them from closing, which is a cheap stand-in for a true bending
    /// angle (Provot 1995; Jakobsen 2001).
    Bend,
}

impl ConstraintKind {
    /// Stretch and shear links are threads: they pull when taut and go
    /// slack when pushed, so cloth buckles instead of compressing. This is
    /// also what keeps the solver from adding energy: "no farther apart
    /// than `rest`" is a convex set, and projecting onto a convex set
    /// never moves a particle farther than it was going to go, whereas
    /// "exactly `rest` apart" can push a squashed pair outward and speed it
    /// up. Bend links push as well as pull, since folding shortens them.
    pub fn tension_only(self) -> bool {
        !matches!(self, ConstraintKind::Bend)
    }
}

/// Keeps particles `a` and `b` a distance `rest` apart, with compliance
/// `compliance` (m/N; `0` is rigid).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DistanceConstraint {
    /// The first particle.
    pub a: usize,
    /// The second particle.
    pub b: usize,
    /// The length the constraint wants, in metres.
    pub rest: f64,
    /// Inverse stiffness in metres per newton. `0` never stretches.
    pub compliance: f64,
    /// What it stands for in the cloth.
    pub kind: ConstraintKind,
}

impl DistanceConstraint {
    /// A constraint holding `a` and `b` `rest` metres apart. Refuses a
    /// particle joined to itself, and a negative or non-finite length or
    /// compliance.
    pub fn new(
        a: usize,
        b: usize,
        rest: f64,
        compliance: f64,
        kind: ConstraintKind,
    ) -> Result<Self, PhysicsError> {
        if a == b {
            return Err(PhysicsError::SelfConnectedRod);
        }
        if !rest.is_finite() || rest < 0.0 || !compliance.is_finite() || compliance < 0.0 {
            return Err(PhysicsError::InvalidParameter);
        }
        Ok(Self {
            a,
            b,
            rest,
            compliance,
            kind,
        })
    }

    /// How far the constraint is from satisfied: `|x_a − x_b| − rest`.
    /// Positive when stretched, negative when squashed.
    pub fn error(&self, positions: &[Vec3]) -> f64 {
        (positions[self.a] - positions[self.b]).length() - self.rest
    }

    /// The elastic energy stored in the constraint, `C² / (2α)`, the same
    /// as a spring of stiffness `1/α`. A rigid constraint (`α = 0`) stores
    /// none.
    pub fn potential(&self, positions: &[Vec3]) -> f64 {
        if self.compliance > 0.0 {
            let mut c = self.error(positions);
            if self.kind.tension_only() {
                c = c.max(0.0);
            }
            0.5 * c * c / self.compliance
        } else {
            0.0
        }
    }

    /// One XPBD projection over a substep of `h` seconds. `lambda` is the
    /// multiplier accumulated so far this substep (start it at `0`); it is
    /// updated in place, so repeated passes converge to the same answer
    /// however many passes are made. Moves the two particles toward
    /// satisfying the constraint, each in proportion to its inverse mass.
    pub fn project(&self, positions: &mut [Vec3], inv_mass: &[f64], h: f64, lambda: &mut f64) {
        let (wa, wb) = (inv_mass[self.a], inv_mass[self.b]);
        let alpha = self.compliance / (h * h);
        let denom = wa + wb + alpha;
        if denom <= 0.0 {
            return;
        }
        let d = positions[self.a] - positions[self.b];
        let len = d.length();
        if len <= 1e-12 {
            return;
        }
        let n = d * (1.0 / len);
        let mut dl = (-(len - self.rest) - alpha * *lambda) / denom;
        if self.kind.tension_only() {
            // A thread can pull but never push: the total multiplier may
            // only ever pull the pair together (λ ≤ 0).
            dl = (*lambda + dl).min(0.0) - *lambda;
        }
        *lambda += dl;
        positions[self.a] += n * (wa * dl);
        positions[self.b] -= n * (wb * dl);
    }
}

/// Solves every link of a chain at once: constraint `k` must join
/// particles `k` and `k + 1` (a rope). `lambdas` holds one multiplier per
/// link, accumulated over this substep, and `scratch` is reused storage.
///
/// Projecting links one at a time (Gauss–Seidel) passes a correction along
/// a rope one link per pass, so a long rope hangs stretched unless it gets
/// very many passes. But in a chain each link only shares a particle with
/// the links either side of it, so the linearised XPBD system
///
/// ```text
/// (J·W·Jᵀ + α̃)·Δλ = −C − α̃·λ
/// ```
///
/// is *tridiagonal*: row `k` has `w_k + w_{k+1} + α̃` on the diagonal and
/// `−w_{k+1}·(n_k·n_{k+1})` beside it. A tridiagonal system is solved
/// exactly in linear time by the Thomas algorithm (Gaussian elimination
/// that never has to touch a zero), which is the direct rod solver of
/// Deul, Kugelstadt, Weiler and Bender (2018) for the simplest tree.
///
/// The links are solved as equalities, pushing as well as pulling. That
/// is right for a rope hanging under its own weight, which is taut
/// everywhere; a rope dropped in a heap behaves more like a chain of rods.
pub fn project_chain(
    links: &[DistanceConstraint],
    positions: &mut [Vec3],
    inv_mass: &[f64],
    h: f64,
    lambdas: &mut [f64],
    scratch: &mut ChainScratch,
) {
    let m = links.len();
    if m == 0 {
        return;
    }
    let ChainScratch {
        normals,
        diag,
        upper,
        rhs,
    } = scratch;
    normals.clear();
    diag.clear();
    upper.clear();
    rhs.clear();
    for (k, c) in links.iter().enumerate() {
        let d = positions[c.a] - positions[c.b];
        let len = d.length();
        let n = if len > 1e-12 {
            d * (1.0 / len)
        } else {
            Vec3::ZERO
        };
        let alpha = c.compliance / (h * h);
        normals.push(n);
        diag.push(inv_mass[c.a] + inv_mass[c.b] + alpha);
        rhs.push(-(len - c.rest) - alpha * lambdas[k]);
    }
    for k in 0..m - 1 {
        // Links k and k+1 share particle k+1 (b of k, a of k+1).
        upper.push(-inv_mass[links[k].b] * normals[k].dot(normals[k + 1]));
    }
    // Thomas algorithm: eliminate below the diagonal, then back-substitute.
    for k in 1..m {
        if diag[k - 1] == 0.0 {
            continue;
        }
        let f = upper[k - 1] / diag[k - 1];
        diag[k] -= f * upper[k - 1];
        rhs[k] -= f * rhs[k - 1];
    }
    for k in (0..m).rev() {
        let next = if k + 1 < m {
            upper[k] * rhs[k + 1]
        } else {
            0.0
        };
        rhs[k] = if diag[k] != 0.0 {
            (rhs[k] - next) / diag[k]
        } else {
            0.0
        };
    }
    for (k, c) in links.iter().enumerate() {
        let dl = rhs[k];
        lambdas[k] += dl;
        positions[c.a] += normals[k] * (inv_mass[c.a] * dl);
        positions[c.b] -= normals[k] * (inv_mass[c.b] * dl);
    }
}

/// Reusable storage for [`project_chain`], so a step allocates nothing.
#[derive(Debug, Clone, Default)]
pub struct ChainScratch {
    normals: alloc::vec::Vec<Vec3>,
    diag: alloc::vec::Vec<f64>,
    upper: alloc::vec::Vec<f64>,
    rhs: alloc::vec::Vec<f64>,
}

/// Holds a particle at a point in space: a curtain ring on its rail, the
/// end of a rope tied to a hook. A pinned particle has infinite mass as
/// far as the solver is concerned. Moving the target moves the particle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pin {
    /// The particle held.
    pub particle: usize,
    /// Where it is held.
    pub target: Vec3,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(rest: f64, compliance: f64, kind: ConstraintKind) -> DistanceConstraint {
        DistanceConstraint::new(0, 1, rest, compliance, kind).unwrap()
    }

    /// A constraint must join two different particles, with a length and a
    /// compliance that are finite and not negative. Anything else is
    /// refused when it is built, not discovered as NaN mid-simulation.
    #[test]
    fn distance_constraint_refuses_bad_parameters() {
        let k = ConstraintKind::Stretch;
        assert_eq!(
            DistanceConstraint::new(2, 2, 1.0, 0.0, k),
            Err(PhysicsError::SelfConnectedRod)
        );
        for (rest, alpha) in [
            (-1.0, 0.0),
            (f64::NAN, 0.0),
            (1.0, -0.1),
            (1.0, f64::INFINITY),
        ] {
            assert_eq!(
                DistanceConstraint::new(0, 1, rest, alpha, k),
                Err(PhysicsError::InvalidParameter)
            );
        }
    }

    /// Two equal masses 2 m apart joined by a rigid 1 m link: one
    /// projection closes the 1 m gap exactly, each particle moving half of
    /// it, so their centre (and so their momentum) stays put.
    #[test]
    fn rigid_projection_moves_equal_masses_equally() {
        let c = link(1.0, 0.0, ConstraintKind::Stretch);
        let mut x = [Vec3::new(-1.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)];
        let mut lambda = 0.0;
        c.project(&mut x, &[1.0, 1.0], 0.01, &mut lambda);
        assert!((x[0].x + 0.5).abs() < 1e-12);
        assert!((x[1].x - 0.5).abs() < 1e-12);
        assert!(c.error(&x).abs() < 1e-12);
    }

    /// A pinned particle (inverse mass 0) does not move at all; its free
    /// partner does all the moving. Two pinned particles: nothing moves.
    #[test]
    fn projection_leaves_pinned_particles_alone() {
        let c = link(1.0, 0.0, ConstraintKind::Stretch);
        let mut x = [Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0)];
        let mut lambda = 0.0;
        c.project(&mut x, &[0.0, 1.0], 0.01, &mut lambda);
        assert_eq!(x[0], Vec3::ZERO);
        assert!((x[1].x - 1.0).abs() < 1e-12);
        let before = x;
        c.project(&mut x, &[0.0, 0.0], 0.01, &mut lambda);
        assert_eq!(x, before);
    }

    /// A thread pulls but never pushes: a squashed stretch link is left
    /// alone, so cloth wrinkles instead of springing apart. A bend link
    /// does push, because folding is what shortens it.
    #[test]
    fn stretch_links_are_tension_only_but_bend_links_push() {
        let squashed = [Vec3::ZERO, Vec3::new(0.5, 0.0, 0.0)];
        let mut x = squashed;
        let mut lambda = 0.0;
        link(1.0, 0.0, ConstraintKind::Shear).project(&mut x, &[1.0, 1.0], 0.01, &mut lambda);
        assert_eq!(x, squashed);
        assert!(ConstraintKind::Stretch.tension_only());
        assert!(!ConstraintKind::Bend.tension_only());
        let mut lambda = 0.0;
        link(1.0, 0.0, ConstraintKind::Bend).project(&mut x, &[1.0, 1.0], 0.01, &mut lambda);
        assert!((x[1].x - x[0].x - 1.0).abs() < 1e-12);
    }

    /// Compliance makes a link soft. A link with α = h² (so α̃ = 1) between
    /// two unit masses, stretched 0.3 m too long, gets Δλ = −C / (1 + 1 + 1)
    /// = −0.1: each particle moves 0.1 m, closing two thirds of the gap
    /// where a rigid link would close all of it, leaving 0.1 m. A soft link
    /// stores energy C²/(2α) = 0.09 / 0.02 = 4.5 J, like a spring of
    /// stiffness 1/α; a rigid one stores none.
    #[test]
    fn compliant_link_closes_part_of_the_gap_and_stores_energy() {
        let h = 0.1;
        let c = link(1.0, h * h, ConstraintKind::Bend);
        let mut x = [Vec3::ZERO, Vec3::new(1.3, 0.0, 0.0)];
        assert!((c.potential(&x) - 0.5 * 0.09 / 0.01).abs() < 1e-9);
        let mut lambda = 0.0;
        c.project(&mut x, &[1.0, 1.0], h, &mut lambda);
        assert!((c.error(&x) - 0.1).abs() < 1e-12);
        assert_eq!(link(1.0, 0.0, ConstraintKind::Bend).potential(&x), 0.0);
    }

    /// The chain solver handles every link of a rope at once. A straight
    /// rope of three unit masses, each 1.5 m apart, with rigid 1 m links
    /// and the left end pinned: one exact solve makes both links 1 m long,
    /// where one Gauss–Seidel pass would leave error behind.
    #[test]
    fn chain_solve_fixes_every_link_in_one_pass() {
        let links = [
            DistanceConstraint::new(0, 1, 1.0, 0.0, ConstraintKind::Stretch).unwrap(),
            DistanceConstraint::new(1, 2, 1.0, 0.0, ConstraintKind::Stretch).unwrap(),
        ];
        let mut x = [
            Vec3::ZERO,
            Vec3::new(1.5, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 0.0),
        ];
        let w = [0.0, 1.0, 1.0];
        let mut lambdas = [0.0; 2];
        let mut scratch = ChainScratch::default();
        project_chain(&links, &mut x, &w, 0.01, &mut lambdas, &mut scratch);
        assert_eq!(x[0], Vec3::ZERO);
        assert!(links[0].error(&x).abs() < 1e-12);
        assert!(links[1].error(&x).abs() < 1e-12);
        // An empty chain is nothing to do, not a panic.
        project_chain(&[], &mut x, &w, 0.01, &mut [], &mut scratch);
    }
}
