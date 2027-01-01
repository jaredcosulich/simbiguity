//! Exact `2 × 2` Fourier amplification matrix and dominant eigenmode analysis
//! for the doubly-periodic plane delta-form ADI stepper.

use core::f64::consts::PI;

use simbiguity_morphogenesis::Model;

/// Dominant eigenmode of the `2 × 2` discrete plane ADI amplification matrix
/// `G(k_x, k_y, dx, dy, dt)`.
#[derive(Debug, Clone, Copy)]
pub struct DiscreteMode {
    /// Spectral radius `ρ(G) = |μ_dom|`, the exact per-step amplitude multiplier.
    pub radius: f64,
    /// High-precision `ln ρ(G)` computed without `1 + O(dt)` cancellation.
    pub log_radius: f64,
    /// Eigenvalue phase `|arg(μ_dom)|` in `[0, π]`.
    pub angle: f64,
    /// Whether `G` has a complex-conjugate eigenvalue pair.
    pub oscillatory: bool,
    /// Real part of a unit-normalized dominant eigenvector `(w_u, w_v)`.
    pub eig_re: (f64, f64),
    /// Imaginary part of the dominant eigenvector (zero when real).
    pub eig_im: (f64, f64),
}

impl DiscreteMode {
    /// Maps a projected modal pair `(δu_k, δv_k)` to its exact `G`-invariant
    /// amplitude: `|w^T · y|` for a real dominant eigenmode, or `‖P⁻¹ y‖₂` in
    /// the real-imaginary eigenbasis `P = [eig_re, eig_im]` for a complex
    /// conjugate pair, where `G` acts as a pure scaled rotation by `radius`.
    pub fn modal_norm(&self, du: f64, dv: f64) -> f64 {
        if self.oscillatory {
            let (p0, p1) = self.eig_re;
            let (q0, q1) = self.eig_im;
            let det = p0 * q1 - q0 * p1;
            let z0 = (q1 * du - q0 * dv) / det;
            let z1 = (-p1 * du + p0 * dv) / det;
            z0.hypot(z1)
        } else {
            (du * self.eig_re.0 + dv * self.eig_re.1).abs()
        }
    }
}

/// Perturbation `ΔG = G - I` of the `2 × 2` Fourier amplification matrix for
/// one zero-growth plane delta-form ADI step, kept separate from the identity
/// diagonal so small-`dt` discriminants and eigenvectors suffer no `1 - 1`
/// catastrophic cancellation.
pub fn amplification_delta(
    model: &Model,
    kx: f64,
    ky: f64,
    dx: f64,
    dy: f64,
    dt: f64,
) -> [[f64; 2]; 2] {
    let j = model.jacobian();
    let (d_u, d_v) = model.diffusions();

    let sx = (0.5 * kx * dx).sin();
    let sy = (0.5 * ky * dy).sin();
    let k_hat_x2 = 4.0 * sx * sx / (dx * dx);
    let k_hat_y2 = 4.0 * sy * sy / (dy * dy);
    let k_hat2 = k_hat_x2 + k_hat_y2;

    let s_u = (1.0 + dt * d_u * k_hat_x2) * (1.0 + dt * d_u * k_hat_y2);
    let s_v = (1.0 + dt * d_v * k_hat_x2) * (1.0 + dt * d_v * k_hat_y2);

    [
        [(dt / s_u) * (j.f_u - d_u * k_hat2), (dt / s_u) * j.f_v],
        [(dt / s_v) * j.g_u, (dt / s_v) * (j.g_v - d_v * k_hat2)],
    ]
}

/// Extracts the dominant real eigenpair of `G = I + dg` when `disc >= 0`.
fn real_dominant_mode(dg: [[f64; 2]; 2], tr_delta: f64, disc: f64) -> DiscreteMode {
    let root = disc.sqrt();
    let da = 0.5 * (tr_delta + root);
    let db = 0.5 * (tr_delta - root);
    let (dom_delta, dom) = if (1.0 + da).abs() >= (1.0 + db).abs() {
        (da, 1.0 + da)
    } else {
        (db, 1.0 + db)
    };
    let (c0_u, c0_v) = (-dg[0][1], dg[0][0] - dom_delta);
    let (c1_u, c1_v) = (dg[1][1] - dom_delta, -dg[1][0]);
    let n0 = c0_u * c0_u + c0_v * c0_v;
    let n1 = c1_u * c1_u + c1_v * c1_v;
    let (eu, ev) = if n0 >= n1 && n0 > 0.0 {
        let inv = n0.sqrt().recip();
        (c0_u * inv, c0_v * inv)
    } else if n1 > 0.0 {
        let inv = n1.sqrt().recip();
        (c1_u * inv, c1_v * inv)
    } else {
        (1.0, 0.0)
    };
    let log_radius = if dom > 0.0 {
        dom_delta.ln_1p()
    } else {
        dom.abs().ln()
    };
    DiscreteMode {
        radius: dom.abs(),
        log_radius,
        angle: if dom >= 0.0 { 0.0 } else { PI },
        oscillatory: false,
        eig_re: (eu, ev),
        eig_im: (0.0, 0.0),
    }
}

/// Extracts the complex-conjugate eigenpair of `G = I + dg` when `disc < 0`.
fn complex_dominant_mode(dg: [[f64; 2]; 2], tr_delta: f64, disc: f64) -> DiscreteMode {
    let re_delta = 0.5 * tr_delta;
    let re = 1.0 + re_delta;
    let im = 0.5 * (-disc).sqrt();
    let radius = re.hypot(im);
    let log_radius = 0.5 * (2.0 * re_delta + re_delta * re_delta + im * im).ln_1p();
    let angle = im.atan2(re);
    let d0 = dg[0][0] - re_delta;
    let d1 = dg[1][1] - re_delta;
    let n0 = dg[0][1] * dg[0][1] + d0 * d0 + im * im;
    let n1 = d1 * d1 + im * im + dg[1][0] * dg[1][0];
    let (re_vec, im_vec) = if n0 >= n1 {
        let inv = n0.sqrt().recip();
        ((-dg[0][1] * inv, d0 * inv), (0.0, -im * inv))
    } else {
        let inv = n1.sqrt().recip();
        ((d1 * inv, -dg[1][0] * inv), (-im * inv, 0.0))
    };
    DiscreteMode {
        radius,
        log_radius,
        angle,
        oscillatory: true,
        eig_re: re_vec,
        eig_im: im_vec,
    }
}

/// Builds the exact `2 × 2` Fourier amplification matrix `G(k_x, k_y, dx, dy, dt)`
/// for one zero-growth plane delta-form ADI step and returns its dominant
/// [`DiscreteMode`].
pub fn discrete_amplification(
    model: &Model,
    kx: f64,
    ky: f64,
    dx: f64,
    dy: f64,
    dt: f64,
) -> DiscreteMode {
    let dg = amplification_delta(model, kx, ky, dx, dy, dt);
    let tr_delta = dg[0][0] + dg[1][1];
    let diff = dg[0][0] - dg[1][1];
    let disc = diff * diff + 4.0 * dg[0][1] * dg[1][0];
    if disc >= 0.0 {
        real_dominant_mode(dg, tr_delta, disc)
    } else {
        complex_dominant_mode(dg, tr_delta, disc)
    }
}
