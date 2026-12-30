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
use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::vec::Vec3;
use simbiguity_math::F64x2;

/// IEEE-754 correctly-rounded `f64` square root for cloth/XPBD projection.
///
/// On plain `wasm32` (`-simd128`) with `std`, emits WebAssembly 1.0's native
/// `f64.sqrt` instruction (0-ulp bit-identical to hardware `sqrtsd`/`fsqrt`/
/// `f64x2.sqrt`) instead of the pure-Rust `no_std` software routine, eliminating
/// the ~5x scalar cloth gap without perturbing other crates' scalar/SIMD parity.
#[inline(always)]
pub(crate) fn cloth_sqrt(x: f64) -> f64 {
    #[cfg(all(
        target_arch = "wasm32",
        not(target_feature = "simd128"),
        feature = "std"
    ))]
    {
        x.sqrt()
    }
    #[cfg(not(all(
        target_arch = "wasm32",
        not(target_feature = "simd128"),
        feature = "std"
    )))]
    {
        simbiguity_math::float::sqrt(x)
    }
}

/// Bit-identical twin of [`Vec3::normalize`] using [`cloth_sqrt`].
#[inline(always)]
pub(crate) fn cloth_normalize(v: Vec3) -> Option<Vec3> {
    let len = cloth_sqrt(v.length_squared());
    if len > 0.0 && len.is_finite() {
        Some(v / len)
    } else {
        None
    }
}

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
        let len = cloth_sqrt(d.length_squared());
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

/// Graph-coloured batches of [`DistanceConstraint`]s.
///
/// Within each range `(start, end)`, no two constraints share a particle and
/// every constraint has the same [`ConstraintKind::tension_only`] flag. That
/// guarantees projecting pairs of constraints in parallel with [`F64x2`]
/// produces the exact same bits as projecting them one by one in order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConstraintBatches {
    /// Constraints reordered by colour and tension-only kind.
    pub constraints: Vec<DistanceConstraint>,
    /// `(start, end)` index ranges in `constraints` for each independent batch.
    pub ranges: Vec<(usize, usize)>,
}

/// Partitions `constraints` into independent colour batches using a fast
/// deterministic greedy colouring (at most 32 bitmask colours before falling
/// back to linear colour scan).
pub fn color_constraints(
    constraints: &[DistanceConstraint],
    particle_count: usize,
) -> ConstraintBatches {
    if constraints.is_empty() {
        return ConstraintBatches::default();
    }
    let mut used_mask = vec![0u32; particle_count];
    // Each colour holds two buckets: [0] = tension-only (stretch/shear), [1] = bilateral (bend).
    let mut buckets: Vec<[Vec<DistanceConstraint>; 2]> = Vec::new();
    let mut extra_used: Vec<Vec<bool>> = Vec::new();

    for &c in constraints {
        let kind_idx = usize::from(!c.kind.tension_only());
        let mask = used_mask[c.a] | used_mask[c.b];
        let free = !mask;
        let color = if free != 0 {
            let bit = free.trailing_zeros() as usize;
            used_mask[c.a] |= 1u32 << bit;
            used_mask[c.b] |= 1u32 << bit;
            bit
        } else {
            let mut found = None;
            for (idx, used) in extra_used.iter_mut().enumerate() {
                if !used[c.a] && !used[c.b] {
                    used[c.a] = true;
                    used[c.b] = true;
                    found = Some(32 + idx);
                    break;
                }
            }
            match found {
                Some(col) => col,
                None => {
                    let mut used = vec![false; particle_count];
                    used[c.a] = true;
                    used[c.b] = true;
                    let col = 32 + extra_used.len();
                    extra_used.push(used);
                    col
                }
            }
        };
        if buckets.len() <= color {
            buckets.resize_with(color + 1, || [Vec::new(), Vec::new()]);
        }
        buckets[color][kind_idx].push(c);
    }

    let mut out = Vec::with_capacity(constraints.len());
    let mut ranges = Vec::new();
    for pair in buckets {
        for bucket in pair {
            if !bucket.is_empty() {
                let start = out.len();
                out.extend_from_slice(&bucket);
                ranges.push((start, out.len()));
            }
        }
    }
    ConstraintBatches {
        constraints: out,
        ranges,
    }
}

/// Clamps a two-lane XPBD multiplier delta `dl` for tension-only constraints
/// so the accumulated multiplier `lam + dl` never goes positive.
#[inline(always)]
fn clamp_tension_dl_x2(lam: F64x2, dl: F64x2, zero: F64x2) -> F64x2 {
    let sum = lam + dl;
    F64x2::select(sum.le(zero), sum, zero) - lam
}

/// Projects an independent batch of constraints (no two constraints in `batch`
/// may share a particle) two at a time using [`F64x2`].
///
/// Bit-identical to [`project_batch_scalar`] on the same batch.
pub fn project_batch_simd(
    batch: &[DistanceConstraint],
    positions: &mut [Vec3],
    inv_mass: &[f64],
    h: f64,
    lambdas: &mut [f64],
) {
    let n = batch.len().min(lambdas.len());
    let inv_h2 = h * h;
    let h2_v = F64x2::splat(inv_h2);
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let eps = F64x2::splat(1e-12);
    let mut i = 0;
    while i + 2 <= n {
        let c0 = batch[i];
        let c1 = batch[i + 1];
        let wa = F64x2::new(inv_mass[c0.a], inv_mass[c1.a]);
        let wb = F64x2::new(inv_mass[c0.b], inv_mass[c1.b]);
        let alpha = F64x2::new(c0.compliance, c1.compliance) / h2_v;
        let denom = wa + wb + alpha;
        let pa0 = positions[c0.a];
        let pa1 = positions[c1.a];
        let pb0 = positions[c0.b];
        let pb1 = positions[c1.b];
        let dx = F64x2::new(pa0.x, pa1.x) - F64x2::new(pb0.x, pb1.x);
        let dy = F64x2::new(pa0.y, pa1.y) - F64x2::new(pb0.y, pb1.y);
        let dz = F64x2::new(pa0.z, pa1.z) - F64x2::new(pb0.z, pb1.z);
        let len_sq = ((zero + dx * dx) + dy * dy) + dz * dz;
        let len = len_sq.sqrt();
        let active = denom.gt(zero) & len.gt(eps);
        if active.all() {
            let inv_len = one / len;
            let nx = dx * inv_len;
            let ny = dy * inv_len;
            let nz = dz * inv_len;
            let rest = F64x2::new(c0.rest, c1.rest);
            let lam = F64x2::load(&lambdas[i..]);
            let mut dl = (-(len - rest) - alpha * lam) / denom;
            let t0 = c0.kind.tension_only();
            let t1 = c1.kind.tension_only();
            if t0 && t1 {
                dl = clamp_tension_dl_x2(lam, dl, zero);
            } else if t0 || t1 {
                let clamped = clamp_tension_dl_x2(lam, dl, zero);
                let mask = simbiguity_math::simd::Mask64x2::from_bools([t0, t1]);
                dl = F64x2::select(mask, clamped, dl);
            }
            (lam + dl).store(&mut lambdas[i..i + 2]);
            let sa = wa * dl;
            let sb = wb * dl;
            let [ax0, ax1] = (F64x2::new(pa0.x, pa1.x) + nx * sa).to_array();
            let [ay0, ay1] = (F64x2::new(pa0.y, pa1.y) + ny * sa).to_array();
            let [az0, az1] = (F64x2::new(pa0.z, pa1.z) + nz * sa).to_array();
            let [bx0, bx1] = (F64x2::new(pb0.x, pb1.x) - nx * sb).to_array();
            let [by0, by1] = (F64x2::new(pb0.y, pb1.y) - ny * sb).to_array();
            let [bz0, bz1] = (F64x2::new(pb0.z, pb1.z) - nz * sb).to_array();
            positions[c0.a] = Vec3::new(ax0, ay0, az0);
            positions[c1.a] = Vec3::new(ax1, ay1, az1);
            positions[c0.b] = Vec3::new(bx0, by0, bz0);
            positions[c1.b] = Vec3::new(bx1, by1, bz1);
        } else if active.any() {
            c0.project(positions, inv_mass, h, &mut lambdas[i]);
            c1.project(positions, inv_mass, h, &mut lambdas[i + 1]);
        }
        i += 2;
    }
    if i < n {
        batch[i].project(positions, inv_mass, h, &mut lambdas[i]);
    }
}

/// Projects an independent batch over structure-of-arrays `(px, py, pz)`
/// positions, two constraints at a time using [`F64x2`]. Bit-identical to
/// [`project_batch_scalar`].
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn project_batch_simd_soa(
    batch: &[DistanceConstraint],
    px: &mut [f64],
    py: &mut [f64],
    pz: &mut [f64],
    inv_mass: &[f64],
    h: f64,
    lambdas: &mut [f64],
) {
    let n = batch.len().min(lambdas.len());
    if n == 0 {
        return;
    }
    let h2 = h * h;
    let h2_v = F64x2::splat(h2);
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let eps = F64x2::splat(1e-12);
    let all_tension = batch[0].kind.tension_only();
    let mut i = 0;
    while i + 2 <= n {
        let c0 = batch[i];
        let c1 = batch[i + 1];
        let wa = F64x2::new(inv_mass[c0.a], inv_mass[c1.a]);
        let wb = F64x2::new(inv_mass[c0.b], inv_mass[c1.b]);
        let alpha = F64x2::new(c0.compliance, c1.compliance) / h2_v;
        let denom = wa + wb + alpha;
        let ax = F64x2::new(px[c0.a], px[c1.a]);
        let ay = F64x2::new(py[c0.a], py[c1.a]);
        let az = F64x2::new(pz[c0.a], pz[c1.a]);
        let bx = F64x2::new(px[c0.b], px[c1.b]);
        let by = F64x2::new(py[c0.b], py[c1.b]);
        let bz = F64x2::new(pz[c0.b], pz[c1.b]);
        let dx = ax - bx;
        let dy = ay - by;
        let dz = az - bz;
        let len = (((zero + dx * dx) + dy * dy) + dz * dz).sqrt();
        let active = denom.gt(zero) & len.gt(eps);
        if active.all() {
            let inv_len = one / len;
            let nx = dx * inv_len;
            let ny = dy * inv_len;
            let nz = dz * inv_len;
            let rest = F64x2::new(c0.rest, c1.rest);
            let lam = F64x2::load(&lambdas[i..]);
            let mut dl = (-(len - rest) - alpha * lam) / denom;
            if all_tension {
                dl = clamp_tension_dl_x2(lam, dl, zero);
            }
            (lam + dl).store(&mut lambdas[i..i + 2]);
            let sa = wa * dl;
            let sb = wb * dl;
            let [nax0, nax1] = (ax + nx * sa).to_array();
            let [nay0, nay1] = (ay + ny * sa).to_array();
            let [naz0, naz1] = (az + nz * sa).to_array();
            let [nbx0, nbx1] = (bx - nx * sb).to_array();
            let [nby0, nby1] = (by - ny * sb).to_array();
            let [nbz0, nbz1] = (bz - nz * sb).to_array();
            px[c0.a] = nax0;
            px[c1.a] = nax1;
            py[c0.a] = nay0;
            py[c1.a] = nay1;
            pz[c0.a] = naz0;
            pz[c1.a] = naz1;
            px[c0.b] = nbx0;
            px[c1.b] = nbx1;
            py[c0.b] = nby0;
            py[c1.b] = nby1;
            pz[c0.b] = nbz0;
            pz[c1.b] = nbz1;
        } else if active.any() {
            project_one_soa(&c0, px, py, pz, inv_mass, h2, &mut lambdas[i]);
            project_one_soa(&c1, px, py, pz, inv_mass, h2, &mut lambdas[i + 1]);
        }
        i += 2;
    }
    if i < n {
        project_one_soa(&batch[i], px, py, pz, inv_mass, h2, &mut lambdas[i]);
    }
}

#[cfg(test)]
#[inline]
fn project_one_soa(
    c: &DistanceConstraint,
    px: &mut [f64],
    py: &mut [f64],
    pz: &mut [f64],
    inv_mass: &[f64],
    h2: f64,
    lambda: &mut f64,
) {
    let (wa, wb) = (inv_mass[c.a], inv_mass[c.b]);
    let alpha = c.compliance / h2;
    let denom = wa + wb + alpha;
    if denom <= 0.0 {
        return;
    }
    let dx = px[c.a] - px[c.b];
    let dy = py[c.a] - py[c.b];
    let dz = pz[c.a] - pz[c.b];
    let len = cloth_sqrt(((0.0 + dx * dx) + dy * dy) + dz * dz);
    if len <= 1e-12 {
        return;
    }
    let inv = 1.0 / len;
    let (nx, ny, nz) = (dx * inv, dy * inv, dz * inv);
    let mut dl = (-(len - c.rest) - alpha * *lambda) / denom;
    if c.kind.tension_only() {
        dl = (*lambda + dl).min(0.0) - *lambda;
    }
    *lambda += dl;
    let sa = wa * dl;
    let sb = wb * dl;
    px[c.a] += nx * sa;
    py[c.a] += ny * sa;
    pz[c.a] += nz * sa;
    px[c.b] -= nx * sb;
    py[c.b] -= ny * sb;
    pz[c.b] -= nz * sb;
}

/// Scalar reference twin of [`project_batch_simd`].
pub fn project_batch_scalar(
    batch: &[DistanceConstraint],
    positions: &mut [Vec3],
    inv_mass: &[f64],
    h: f64,
    lambdas: &mut [f64],
) {
    for (c, lambda) in batch.iter().zip(lambdas.iter_mut()) {
        c.project(positions, inv_mass, h, lambda);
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
        let len = cloth_sqrt(d.length_squared());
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

    /// `color_constraints` partitions arbitrary graphs (including hubs with
    /// degree > 32) into independent, uniform-kind batches with no lost
    /// constraints and no shared particles within any batch.
    #[test]
    fn color_constraints_partitions_into_independent_uniform_batches() {
        assert!(color_constraints(&[], 0).constraints.is_empty());
        let mut links = Vec::new();
        // Star hub at particle 0 with 36 edges forces the >32-colour spill path.
        for i in 1..=36 {
            let kind = if i % 3 == 0 {
                ConstraintKind::Bend
            } else {
                ConstraintKind::Stretch
            };
            links.push(DistanceConstraint::new(0, i, 1.0, 0.01, kind).unwrap());
        }
        let batches = color_constraints(&links, 37);
        assert_eq!(batches.constraints.len(), links.len());
        assert!(batches.ranges.len() >= 36);
        for &(start, end) in &batches.ranges {
            let slice = &batches.constraints[start..end];
            assert!(!slice.is_empty());
            let want_tension = slice[0].kind.tension_only();
            let mut seen = [false; 37];
            for c in slice {
                assert_eq!(c.kind.tension_only(), want_tension);
                assert!(!seen[c.a] && !seen[c.b], "shared particle in batch");
                seen[c.a] = true;
                seen[c.b] = true;
            }
        }
    }

    /// `project_batch_simd` and `project_batch_simd_soa` must match
    /// `project_batch_scalar` bit for bit across stretch/bend constraints,
    /// pinned particles, degenerate coincident pairs and odd batch lengths.
    #[test]
    fn project_batch_simd_and_soa_match_scalar_bit_for_bit() {
        let positions_init = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.4, 0.2, -0.1),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(2.5, 0.1, 0.3),
            Vec3::new(5.0, 5.0, 5.0),
            Vec3::new(5.0, 5.0, 5.0), // degenerate zero-length pair
            Vec3::new(-1.0, 0.3, 0.7),
            Vec3::new(0.2, -0.4, 0.1),
            Vec3::new(3.0, 1.0, -2.0),
            Vec3::new(4.1, 1.5, -1.7),
        ];
        let inv_mass = [0.0, 1.0, 0.5, 0.8, 1.0, 1.0, 0.0, 0.0, 1.2, 0.7];
        let stretch_batch = vec![
            DistanceConstraint::new(0, 1, 1.0, 0.0, ConstraintKind::Stretch).unwrap(),
            DistanceConstraint::new(2, 3, 1.0, 0.02, ConstraintKind::Stretch).unwrap(),
            DistanceConstraint::new(4, 5, 1.0, 0.0, ConstraintKind::Stretch).unwrap(),
            DistanceConstraint::new(6, 7, 1.0, 0.0, ConstraintKind::Stretch).unwrap(),
            DistanceConstraint::new(8, 9, 0.8, 0.05, ConstraintKind::Stretch).unwrap(),
        ];
        let mixed_batch = vec![
            DistanceConstraint::new(0, 1, 1.0, 0.01, ConstraintKind::Stretch).unwrap(),
            DistanceConstraint::new(2, 3, 1.0, 0.05, ConstraintKind::Bend).unwrap(),
            DistanceConstraint::new(8, 9, 1.5, 0.02, ConstraintKind::Bend).unwrap(),
        ];

        for batch in [&stretch_batch, &mixed_batch] {
            let mut p_scal = positions_init.clone();
            let mut l_scal = vec![-0.01; batch.len()];
            project_batch_scalar(batch, &mut p_scal, &inv_mass, 0.005, &mut l_scal);

            let mut p_simd = positions_init.clone();
            let mut l_simd = vec![-0.01; batch.len()];
            project_batch_simd(batch, &mut p_simd, &inv_mass, 0.005, &mut l_simd);

            for (a, b) in p_simd.iter().zip(&p_scal) {
                assert_eq!(a.x.to_bits(), b.x.to_bits());
                assert_eq!(a.y.to_bits(), b.y.to_bits());
                assert_eq!(a.z.to_bits(), b.z.to_bits());
            }
            for (a, b) in l_simd.iter().zip(&l_scal) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
        }

        // Uniform-kind SoA batch matches scalar bit for bit.
        let mut p_scal = positions_init.clone();
        let mut l_scal = vec![-0.01; stretch_batch.len()];
        project_batch_scalar(&stretch_batch, &mut p_scal, &inv_mass, 0.005, &mut l_scal);
        let mut px: Vec<f64> = positions_init.iter().map(|p| p.x).collect();
        let mut py: Vec<f64> = positions_init.iter().map(|p| p.y).collect();
        let mut pz: Vec<f64> = positions_init.iter().map(|p| p.z).collect();
        let mut l_soa = vec![-0.01; stretch_batch.len()];
        project_batch_simd_soa(
            &stretch_batch,
            &mut px,
            &mut py,
            &mut pz,
            &inv_mass,
            0.005,
            &mut l_soa,
        );
        for (i, want) in p_scal.iter().enumerate() {
            assert_eq!(px[i].to_bits(), want.x.to_bits());
            assert_eq!(py[i].to_bits(), want.y.to_bits());
            assert_eq!(pz[i].to_bits(), want.z.to_bits());
        }
        for (a, b) in l_soa.iter().zip(&l_scal) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }
}
