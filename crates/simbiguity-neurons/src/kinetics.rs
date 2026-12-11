//! Hodgkin–Huxley (1952) voltage-gated channel kinetics and Rush–Larsen gate stepping.

use simbiguity_math::float;

/// Reference temperature of Hodgkin & Huxley's 1952 squid experiments (°C).
pub const HH_REFERENCE_TEMP_C: f64 = 6.3;

/// Q10 temperature coefficient of Hodgkin–Huxley channel gating (`3.0`).
pub const HH_Q10: f64 = 3.0;

/// Smooth evaluation of `x / (exp(x / y) - 1)` avoiding `0/0` near `x = 0`.
#[inline]
pub(crate) fn vtrap(x: f64, y: f64) -> f64 {
    let u = x / y;
    if float::abs(u) < 1e-6 {
        // y * (1 - u/2 + u^2/12 - u^4/720)
        let u2 = u * u;
        y * (1.0 - 0.5 * u + u2 * (1.0 / 12.0 - u2 / 720.0))
    } else {
        x / (float::exp(u) - 1.0)
    }
}

/// Temperature scaling factor `phi(T) = 3^((T - 6.3) / 10)` applied to all
/// Hodgkin–Huxley gating rates.
///
/// At the reference temperature `6.3 °C`, `phi = 1.0`. Warming by `10 °C` to
/// `16.3 °C` triples every gating rate (`phi = 3.0`).
pub fn temperature_factor(temp_c: f64) -> f64 {
    let exp_arg = (temp_c - HH_REFERENCE_TEMP_C) / 10.0;
    // Exact integer exponents avoid tiny powf rounding at exact 10 °C steps.
    if exp_arg == 0.0 {
        1.0
    } else if exp_arg == 1.0 {
        HH_Q10
    } else if exp_arg == -1.0 {
        1.0 / HH_Q10
    } else {
        float::powf(HH_Q10, exp_arg)
    }
}

/// Sodium activation forward rate `alpha_m(V)` in ms⁻¹ at `6.3 °C`.
#[inline]
pub fn alpha_m(v_mv: f64) -> f64 {
    0.1 * vtrap(-(v_mv + 40.0), 10.0)
}

/// Sodium activation backward rate `beta_m(V)` in ms⁻¹ at `6.3 °C`.
#[inline]
pub fn beta_m(v_mv: f64) -> f64 {
    4.0 * float::exp(-(v_mv + 65.0) / 18.0)
}

/// Sodium inactivation forward rate `alpha_h(V)` in ms⁻¹ at `6.3 °C`.
#[inline]
pub fn alpha_h(v_mv: f64) -> f64 {
    0.07 * float::exp(-(v_mv + 65.0) / 20.0)
}

/// Sodium inactivation backward rate `beta_h(V)` in ms⁻¹ at `6.3 °C`.
#[inline]
pub fn beta_h(v_mv: f64) -> f64 {
    1.0 / (1.0 + float::exp(-(v_mv + 35.0) / 10.0))
}

/// Potassium activation forward rate `alpha_n(V)` in ms⁻¹ at `6.3 °C`.
#[inline]
pub fn alpha_n(v_mv: f64) -> f64 {
    0.01 * vtrap(-(v_mv + 55.0), 10.0)
}

/// Potassium activation backward rate `beta_n(V)` in ms⁻¹ at `6.3 °C`.
#[inline]
pub fn beta_n(v_mv: f64) -> f64 {
    0.125 * float::exp(-(v_mv + 65.0) / 80.0)
}

/// Steady-state gating values `(m_inf, h_inf, n_inf)` at membrane voltage `v_mv`.
#[inline]
pub fn steady_state_gates(v_mv: f64) -> (f64, f64, f64) {
    let am = alpha_m(v_mv);
    let bm = beta_m(v_mv);
    let ah = alpha_h(v_mv);
    let bh = beta_h(v_mv);
    let an = alpha_n(v_mv);
    let bn = beta_n(v_mv);
    (am / (am + bm), ah / (ah + bh), an / (an + bn))
}

/// Advances one gating variable by `dt_ms` using Rush–Larsen exponential Euler.
#[inline]
pub(crate) fn rush_larsen(x: f64, alpha: f64, beta: f64, phi: f64, dt_ms: f64) -> f64 {
    let sum = alpha + beta;
    let x_inf = alpha / sum;
    let decay = float::exp(-phi * sum * dt_ms);
    x_inf + (x - x_inf) * decay
}

#[cfg(test)]
mod tests {
    use super::*;

    /// vtrap handles the removable singularity at x = 0 smoothly without NaN.
    #[test]
    fn vtrap_smooth_at_singularity() {
        assert!(float::abs(vtrap(0.0, 10.0) - 10.0) < 1e-12);
        assert!(float::abs(vtrap(1e-9, 10.0) - 10.0) < 1e-7);
        assert!(alpha_m(-40.0).is_finite());
        assert!(alpha_n(-55.0).is_finite());
    }

    /// Steady-state gates lie in (0, 1) and Rush-Larsen converges toward x_inf.
    #[test]
    fn rush_larsen_converges_to_steady_state() {
        let (m_inf, h_inf, n_inf) = steady_state_gates(-65.0);
        assert!((0.0..1.0).contains(&m_inf));
        assert!((0.0..1.0).contains(&h_inf));
        assert!((0.0..1.0).contains(&n_inf));
        let stepped = rush_larsen(0.9, alpha_m(-65.0), beta_m(-65.0), 1.0, 5.0);
        assert!(float::abs(stepped - m_inf) < 1e-4);
    }

    /// All six Hodgkin-Huxley gating rate functions return positive finite rates at rest.
    #[test]
    fn hh_all_gating_rates_positive_at_rest() {
        let v = -65.0;
        assert!(alpha_m(v) > 0.0 && beta_m(v) > 0.0);
        assert!(alpha_h(v) > 0.0 && beta_h(v) > 0.0);
        assert!(alpha_n(v) > 0.0 && beta_n(v) > 0.0);
    }
}
