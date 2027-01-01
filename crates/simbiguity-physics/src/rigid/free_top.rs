//! Closed-form Landau & Lifshitz (*Mechanics*, 3rd ed., §37) elliptic-integral
//! period and first-flip timing for a torque-free asymmetric rigid body.

use core::f64::consts::FRAC_PI_2;

use simbiguity_math::float::{abs, agm, sqrt};

/// Sorts principal moments into `I₁ ≤ I₂ ≤ I₃` and reorders `omega_body` into
/// a right-handed frame (flipping the first sorted axis on an odd permutation).
fn sort_free_top_axes(inertia: [f64; 3], omega_body: [f64; 3]) -> Option<([f64; 3], [f64; 3])> {
    if !inertia.iter().all(|v| v.is_finite() && *v > 0.0)
        || !omega_body.iter().all(|v| v.is_finite())
    {
        return None;
    }
    let mut idx = [0usize, 1, 2];
    let mut odd = false;
    if inertia[idx[0]] > inertia[idx[1]] {
        idx.swap(0, 1);
        odd = !odd;
    }
    if inertia[idx[1]] > inertia[idx[2]] {
        idx.swap(1, 2);
        odd = !odd;
    }
    if inertia[idx[0]] > inertia[idx[1]] {
        idx.swap(0, 1);
        odd = !odd;
    }
    let sorted_i = [inertia[idx[0]], inertia[idx[1]], inertia[idx[2]]];
    let mut sorted_w = [omega_body[idx[0]], omega_body[idx[1]], omega_body[idx[2]]];
    if odd {
        sorted_w[0] = -sorted_w[0];
    }
    Some((sorted_i, sorted_w))
}

/// Carlson symmetric elliptic integral of the first kind `R_F(x, y, z)`.
fn carlson_rf(mut x: f64, mut y: f64, mut z: f64) -> f64 {
    for _ in 0..20 {
        let lam = sqrt(x * y) + sqrt(y * z) + sqrt(z * x);
        x = 0.25 * (x + lam);
        y = 0.25 * (y + lam);
        z = 0.25 * (z + lam);
        let avg = (x + y + z) / 3.0;
        let dx = 1.0 - x / avg;
        let dy = 1.0 - y / avg;
        let dz = 1.0 - z / avg;
        if abs(dx).max(abs(dy)).max(abs(dz)) < 1e-6 {
            let e2 = dx * dy - dz * dz;
            let e3 = dx * dy * dz;
            return (1.0 - e2 / 10.0 + e3 / 14.0 + e2 * e2 / 24.0 - 3.0 * e2 * e3 / 44.0)
                / sqrt(avg);
        }
    }
    1.0 / sqrt((x + y + z) / 3.0)
}

/// Elliptic parameters of a torque-free asymmetric top (Landau & Lifshitz,
/// *Mechanics*, 3rd ed., §37).
struct FreeTopElliptic {
    s: f64,
    k2: f64,
    k_complete: f64,
    o2: f64,
    oc: f64,
    w2: f64,
    wc: f64,
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn free_top_elliptic(inertia: [f64; 3], omega_body: [f64; 3]) -> Result<FreeTopElliptic, f64> {
    let Some(([i1, i2, i3], [w1, w2, w3])) = sort_free_top_axes(inertia, omega_body) else {
        return Err(f64::NAN);
    };
    let d21 = i2 - i1;
    let d32 = i3 - i2;
    let d31 = i3 - i1;
    if !(d21 > 0.0 && d32 > 0.0) || (w1 == 0.0 && w2 == 0.0 && w3 == 0.0) {
        return Err(f64::INFINITY);
    }
    // Cancellation-free forms of (M² − 2E·I₁), (2E·I₃ − M²), and (M² − 2E·I₂).
    let m2_minus_2e_i1 = i2 * d21 * w2 * w2 + i3 * d31 * w3 * w3;
    let two_e_i3_minus_m2 = i1 * d31 * w1 * w1 + i2 * d32 * w2 * w2;
    let sep = i3 * d32 * w3 * w3 - i1 * d21 * w1 * w1;
    if sep == 0.0 {
        return Err(f64::INFINITY);
    }
    let (s, k2, one_minus_k2, o2, oc, wc) = if sep > 0.0 {
        let denom = d32 * m2_minus_2e_i1;
        let s = sqrt(denom / (i1 * i2 * i3));
        let k2 = (d21 * two_e_i3_minus_m2) / denom;
        let one_minus_k2 = (d31 * sep) / denom;
        let o2 = sqrt(two_e_i3_minus_m2 / (i2 * d32));
        let oc = sqrt(two_e_i3_minus_m2 / (i1 * d31));
        let wc = if w3 < 0.0 { -w1 } else { w1 };
        (s, k2, one_minus_k2, o2, oc, wc)
    } else {
        let denom = d21 * two_e_i3_minus_m2;
        let s = sqrt(denom / (i1 * i2 * i3));
        let k2 = (d32 * m2_minus_2e_i1) / denom;
        let one_minus_k2 = (d31 * (-sep)) / denom;
        let o2 = sqrt(m2_minus_2e_i1 / (i2 * d21));
        let oc = sqrt(m2_minus_2e_i1 / (i3 * d31));
        let wc = if w1 < 0.0 { -w3 } else { w3 };
        (s, k2, one_minus_k2, o2, oc, wc)
    };
    let k_prime = sqrt(one_minus_k2.max(0.0));
    if !(s > 0.0 && k_prime > 0.0) {
        return Err(f64::INFINITY);
    }
    let k_complete = FRAC_PI_2 / agm(1.0, k_prime);
    Ok(FreeTopElliptic {
        s,
        k2,
        k_complete,
        o2,
        oc,
        w2,
        wc,
    })
}

/// Exact half-period `T / 2 = 2 K(k) / s` (seconds) between consecutive sign
/// changes of the intermediate-axis body-frame angular velocity for a
/// torque-free rigid body (Landau & Lifshitz, *Mechanics*, 3rd ed., §37).
///
/// Sorts `inertia` to identify `I₁ < I₂ < I₃` and selects either the
/// `M² > 2E·I₂` or `M² < 2E·I₂` branch automatically. Returns `f64::INFINITY`
/// on the separatrix or for degenerate/zero-spin cases, and `f64::NAN` for
/// non-positive or non-finite inputs.
pub fn free_top_flip_interval(inertia: [f64; 3], omega_body: [f64; 3]) -> f64 {
    match free_top_elliptic(inertia, omega_body) {
        Ok(p) => 2.0 * p.k_complete / p.s,
        Err(v) => v,
    }
}

/// Exact time (seconds) from the initial body-frame angular velocity
/// `omega_body` to the first sign change of the intermediate-axis spin
/// component, evaluated via the incomplete elliptic integral `F(φ₀, k)`.
///
/// Equals `T / 4 = K(k) / s` whenever the non-`dn` orthogonal axis starts at
/// zero (the peak of `sn`).
pub fn free_top_first_flip_time(inertia: [f64; 3], omega_body: [f64; 3]) -> f64 {
    let p = match free_top_elliptic(inertia, omega_body) {
        Ok(p) => p,
        Err(v) => return v,
    };
    if !(p.o2 > 0.0 && p.oc > 0.0) {
        return 2.0 * p.k_complete / p.s;
    }
    let (w2_s, wc_s) = if p.w2 >= 0.0 {
        (p.w2, p.wc)
    } else {
        (-p.w2, -p.wc)
    };
    if w2_s == 0.0 {
        return 2.0 * p.k_complete / p.s;
    }
    let s0 = (w2_s / p.o2).min(1.0);
    let c0 = (abs(wc_s) / p.oc).min(1.0);
    let f_phi = if c0 == 0.0 {
        p.k_complete
    } else {
        s0 * carlson_rf(c0 * c0, (1.0 - p.k2 * s0 * s0).max(0.0), 1.0)
    };
    let dtau = if wc_s >= 0.0 {
        2.0 * p.k_complete - f_phi
    } else {
        f_phi
    };
    dtau / p.s
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::PI;

    /// `sort_free_top_axes` sorts principal moments into ascending order while
    /// preserving right-handedness (flipping one axis sign on odd permutations)
    /// and rejecting non-positive or non-finite inputs.
    #[test]
    fn sort_free_top_axes_handles_permutations_and_invalid_inputs() {
        let (i, w) = sort_free_top_axes([3.0, 1.0, 2.0], [10.0, 20.0, 30.0]).unwrap();
        assert_eq!(i, [1.0, 2.0, 3.0]);
        assert_eq!(w, [20.0, 30.0, 10.0]); // even cyclic permutation

        let (i_odd, w_odd) = sort_free_top_axes([1.0, 3.0, 2.0], [10.0, 20.0, 30.0]).unwrap();
        assert_eq!(i_odd, [1.0, 2.0, 3.0]);
        assert_eq!(w_odd, [-10.0, 30.0, 20.0]); // odd swap flips sorted axis 0

        assert!(sort_free_top_axes([0.0, 1.0, 2.0], [1.0, 0.0, 0.0]).is_none());
        assert!(sort_free_top_axes([-1.0, 1.0, 2.0], [1.0, 0.0, 0.0]).is_none());
        assert!(sort_free_top_axes([f64::NAN, 1.0, 2.0], [1.0, 0.0, 0.0]).is_none());
        assert!(sort_free_top_axes([1.0, 2.0, 3.0], [f64::INFINITY, 0.0, 0.0]).is_none());
    }

    /// `carlson_rf` reproduces exact elliptic integral identities (`R_F(1,1,1)=1`,
    /// `R_F(0,1,1)=π/2`, `R_F(0,1-k²,1)=K(k)`) and is symmetric in its arguments.
    #[test]
    fn carlson_rf_matches_known_elliptic_integrals() {
        assert!((carlson_rf(1.0, 1.0, 1.0) - 1.0).abs() < 1e-15);
        assert!((carlson_rf(0.0, 1.0, 1.0) - FRAC_PI_2).abs() < 1e-14);
        for k2 in [0.25, 0.5, 0.9, 0.99] {
            let k_rf = carlson_rf(0.0, 1.0 - k2, 1.0);
            let k_agm = FRAC_PI_2 / agm(1.0, sqrt(1.0 - k2));
            assert!(
                (k_rf - k_agm).abs() < 1e-13,
                "k2={k2}: R_F={k_rf} vs AGM={k_agm}"
            );
        }
        let a = carlson_rf(0.3, 0.7, 1.9);
        let b = carlson_rf(1.9, 0.3, 0.7);
        assert!((a - b).abs() < 1e-15);
    }

    /// `free_top_flip_interval` matches all three benchmark boxes, recovers the
    /// linear wobble period in both `k -> 0` limits (`M² < 2E·I₂` near I₁ and
    /// `M² > 2E·I₂` near I₃), diverges logarithmically as `k -> 1`, and returns
    /// `INFINITY` / `NAN` on separatrix, symmetric, zero-spin, or invalid inputs.
    #[test]
    fn free_top_flip_interval_matches_reference_boxes_and_limits() {
        let box_i = [13.0 / 12.0, 10.0 / 12.0, 5.0 / 12.0];
        let t1 = free_top_flip_interval(box_i, [0.2, 2.0, 0.0]);
        assert!((t1 - 6.89187).abs() < 1e-4, "got {t1}");

        let t2 = free_top_flip_interval(box_i, [0.02, 2.0, 0.0]);
        assert!((t2 - 11.70945).abs() < 1e-4, "got {t2}");

        // Demo tennis-racket box (2 × 6 × 0.4 m, 1 kg): half extents (1, 3, 0.2).
        let demo_i = [
            (36.0 + 0.16) / 12.0,
            (4.0 + 0.16) / 12.0,
            (4.0 + 36.0) / 12.0,
        ];
        let t_demo = free_top_flip_interval(demo_i, [10.0, 0.1, 0.1]);
        assert!((t_demo - 1.603897).abs() < 1e-5, "got {t_demo}");

        // k -> 0 near smallest axis I₁ (M² < 2E·I₂): half-period -> π / Ω_linear.
        let (i1, i2, i3) = (0.4, 0.9, 1.5);
        let omega = 5.0;
        let w_lin_small = omega * sqrt((i2 - i1) * (i3 - i1) / (i2 * i3));
        let half_t_small = free_top_flip_interval([i1, i2, i3], [omega, 1e-5, 0.0]);
        assert!(
            ((half_t_small - PI / w_lin_small) / (PI / w_lin_small)).abs() < 1e-6,
            "near I₁: got {half_t_small} vs {}",
            PI / w_lin_small
        );

        // k -> 0 near largest axis I₃ (M² > 2E·I₂): half-period -> π / Ω_linear.
        let w_lin_large = omega * sqrt((i3 - i1) * (i3 - i2) / (i1 * i2));
        let half_t_large = free_top_flip_interval([i1, i2, i3], [0.0, 1e-5, omega]);
        assert!(
            ((half_t_large - PI / w_lin_large) / (PI / w_lin_large)).abs() < 1e-6,
            "near I₃: got {half_t_large} vs {}",
            PI / w_lin_large
        );

        // k -> 1 separatrix approach grows monotonically without bound.
        let g1 = free_top_flip_interval([i1, i2, i3], [1e-2, 2.0, 0.0]);
        let g2 = free_top_flip_interval([i1, i2, i3], [1e-4, 2.0, 0.0]);
        let g3 = free_top_flip_interval([i1, i2, i3], [1e-6, 2.0, 0.0]);
        assert!(g1 < g2 && g2 < g3 && g3 > 20.0);

        // Separatrix, symmetric top, zero spin -> INFINITY; invalid -> NAN.
        assert!(free_top_flip_interval([i1, i2, i3], [0.0, 2.0, 0.0]).is_infinite());
        assert!(free_top_flip_interval([1.0, 1.0, 2.0], [0.2, 2.0, 0.0]).is_infinite());
        assert!(free_top_flip_interval([i1, i2, i3], [0.0, 0.0, 0.0]).is_infinite());
        assert!(free_top_flip_interval([0.0, 1.0, 2.0], [0.2, 2.0, 0.0]).is_nan());
        assert!(free_top_flip_interval([i1, i2, i3], [f64::NAN, 2.0, 0.0]).is_nan());
    }

    /// `free_top_first_flip_time` equals `T/4` at the peak of `sn`, splits the
    /// half-period complementarily when reversing the orthogonal spin sign, and
    /// propagates `INFINITY`/`NAN` on degenerate or invalid states.
    #[test]
    fn free_top_first_flip_time_matches_quarter_period_and_arbitrary_phase() {
        let box_i = [13.0 / 12.0, 10.0 / 12.0, 5.0 / 12.0];
        let half_t = free_top_flip_interval(box_i, [0.2, 2.0, 0.0]);
        let first = free_top_first_flip_time(box_i, [0.2, 2.0, 0.0]);
        assert!((first - 3.44593).abs() < 1e-4, "got {first}");
        assert!((first - 0.5 * half_t).abs() < 1e-12);

        // Starting with both non-intermediate axes non-zero shifts off T/4, and
        // flipping ω_z mirrors the phase across the sn peak so t_+ + t_- = T/2.
        let half_gen = free_top_flip_interval(box_i, [0.4, 2.0, 0.3]);
        let t_pos = free_top_first_flip_time(box_i, [0.4, 2.0, 0.3]);
        let t_neg = free_top_first_flip_time(box_i, [0.4, 2.0, -0.3]);
        assert!(t_pos > 0.0 && t_neg > 0.0 && (t_pos - t_neg).abs() > 0.1);
        assert!(
            ((t_pos + t_neg) - half_gen).abs() < 1e-12,
            "t_pos={t_pos} + t_neg={t_neg} != {half_gen}"
        );

        // Starting right at ω_2 = 0 waits a full half-period until the next flip.
        let at_zero = free_top_first_flip_time(box_i, [0.4, 0.0, 0.3]);
        let half_at_zero = free_top_flip_interval(box_i, [0.4, 0.0, 0.3]);
        assert!((at_zero - half_at_zero).abs() < 1e-12);

        assert!(free_top_first_flip_time([0.0, 1.0, 2.0], [0.2, 2.0, 0.0]).is_nan());
        assert!(free_top_first_flip_time(box_i, [0.0, 2.0, 0.0]).is_infinite());
    }
}
