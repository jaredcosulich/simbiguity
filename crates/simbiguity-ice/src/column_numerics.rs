//! Internal numerical kernels for [`crate::IceColumn`]: implicit tridiagonal
//! vertical diffusion (Thomas algorithm) and Rahmstorf (1993) stack-merge
//! convective adjustment.

use alloc::vec::Vec;

use crate::water::seawater_density;

/// Solves `(I - λ L) u^{n+1} = u^n` with Neumann (zero-flux) boundary
/// conditions at both ends via the unconditionally stable Thomas algorithm.
#[allow(clippy::too_many_arguments)]
pub(crate) fn diffuse_implicit(
    u: &mut [f64],
    kappa: f64,
    dt_s: f64,
    dz: f64,
    b: &mut [f64],
    d: &mut [f64],
    c_prime: &mut [f64],
    d_prime: &mut [f64],
) {
    let n = u.len();
    if n < 2 || kappa <= 0.0 || dt_s <= 0.0 {
        return;
    }
    let r = kappa * dt_s / (dz * dz);
    if r <= 1e-15 {
        return;
    }

    for i in 0..n {
        d[i] = u[i];
        b[i] = if i == 0 || i == n - 1 {
            1.0 + r
        } else {
            1.0 + 2.0 * r
        };
    }

    // Forward sweep: sub-diagonal a_i = -r, super-diagonal c_i = -r.
    c_prime[0] = -r / b[0];
    d_prime[0] = d[0] / b[0];
    for i in 1..n {
        let m = b[i] - (-r) * c_prime[i - 1];
        c_prime[i] = if i < n - 1 { -r / m } else { 0.0 };
        d_prime[i] = (d[i] - (-r) * d_prime[i - 1]) / m;
    }

    // Back substitution.
    u[n - 1] = d_prime[n - 1];
    for i in (0..n - 1).rev() {
        u[i] = d_prime[i] - c_prime[i] * u[i + 1];
    }
}

/// Stack-merge convective adjustment (Rahmstorf 1993): merges adjacent
/// gravitationally unstable blocks (`ρ_upper > ρ_lower`) while strictly
/// conserving layer heat and salt. Returns `true` if any mixing occurred.
pub(crate) fn convective_adjust_columns(temp_c: &mut [f64], salinity_psu: &mut [f64]) -> bool {
    let n = temp_c.len();
    let mut mixed = false;
    // Stack entries: (start_idx, count, mean_t, mean_s, density)
    let mut stack: Vec<(usize, usize, f64, f64, f64)> = Vec::with_capacity(n);

    for i in 0..n {
        let t = temp_c[i];
        let s = salinity_psu[i];
        let rho = seawater_density(t, s);
        stack.push((i, 1, t, s, rho));

        while stack.len() >= 2 {
            let len = stack.len();
            let upper = stack[len - 2];
            let lower = stack[len - 1];
            if upper.4 > lower.4 + 1e-12 {
                mixed = true;
                let total_cnt = upper.1 + lower.1;
                let inv = 1.0 / (total_cnt as f64);
                let mean_t = (upper.2 * (upper.1 as f64) + lower.2 * (lower.1 as f64)) * inv;
                let mean_s = (upper.3 * (upper.1 as f64) + lower.3 * (lower.1 as f64)) * inv;
                let mean_rho = seawater_density(mean_t, mean_s);
                stack.pop();
                stack[len - 2] = (upper.0, total_cnt, mean_t, mean_s, mean_rho);
            } else {
                break;
            }
        }
    }

    if mixed {
        for (start, count, mean_t, mean_s, _) in stack {
            for j in start..start + count {
                temp_c[j] = mean_t;
                salinity_psu[j] = mean_s;
            }
        }
    }
    mixed
}

/// Deterministic 64-bit FNV-1a hash over column scalars, profiles, and RNG bits.
pub(crate) fn column_fingerprint(
    scalars: &[f64],
    temps: &[f64],
    sals: &[f64],
    rng_bits: u64,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: f64| {
        let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
        for b in bits.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for &v in scalars {
        mix(v);
    }
    for &t in temps {
        mix(t);
    }
    for &s in sals {
        mix(s);
    }
    for b in rng_bits.to_le_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}
