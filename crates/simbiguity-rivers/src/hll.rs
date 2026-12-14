//! HLL (Harten-Lax-van Leer) approximate Riemann solver for the 2D shallow-water equations.
//!
//! Uses Toro's two-rarefaction star-region wave-speed estimate for wet-wet
//! interfaces and the exact Ritter rarefaction front speed (`u +/- 2c`) for
//! wet-dry interfaces so dry-bed dam breaks propagate at the analytic front
//! speed `2 * sqrt(g * h0)`.

use crate::wetdry::{wave_celerity, GRAVITY, H_DRY};

/// Numerical flux `(F_h, F_mom_n, F_mom_t)` across a cell interface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flux {
    /// Mass (depth) flux `h * u_n` in m^2/s.
    pub h: f64,
    /// Normal momentum flux `h * u_n^2 + 0.5 * g * h^2` in m^3/s^2.
    pub mom_n: f64,
    /// Tangential momentum flux `h * u_n * u_t` in m^3/s^2.
    pub mom_t: f64,
}

impl Flux {
    /// Zero flux across a completely dry interface.
    pub const ZERO: Flux = Flux {
        h: 0.0,
        mom_n: 0.0,
        mom_t: 0.0,
    };
}

/// Evaluates the physical shallow-water flux for state `(h, u_n, u_t)`.
#[inline]
pub fn physical_flux(h: f64, u_n: f64, u_t: f64) -> Flux {
    let hu = h * u_n;
    Flux {
        h: hu,
        mom_n: hu * u_n + 0.5 * GRAVITY * h * h,
        mom_t: hu * u_t,
    }
}

/// Estimates left and right signal speeds `(s_l, s_r)` at an interface.
///
/// Wet-dry interfaces use exact rarefaction speeds `u_L + 2 c_L` / `u_R - 2 c_R`.
/// Wet-wet interfaces use the two-rarefaction star-region bound (Toro 2001).
#[inline]
pub fn wave_speeds(h_l: f64, u_l: f64, h_r: f64, u_r: f64) -> (f64, f64) {
    let wet_l = h_l > H_DRY;
    let wet_r = h_r > H_DRY;
    if !wet_l && !wet_r {
        return (0.0, 0.0);
    }
    if !wet_l {
        let c_r = wave_celerity(h_r);
        return (u_r - 2.0 * c_r, u_r + c_r);
    }
    if !wet_r {
        let c_l = wave_celerity(h_l);
        return (u_l - c_l, u_l + 2.0 * c_l);
    }
    let c_l = wave_celerity(h_l);
    let c_r = wave_celerity(h_r);
    let u_star = 0.5 * (u_l + u_r) + c_l - c_r;
    let c_star = 0.5 * (c_l + c_r) + 0.25 * (u_l - u_r);
    let s_l = (u_l - c_l).min(u_star - c_star);
    let s_r = (u_r + c_r).max(u_star + c_star);
    (s_l, s_r)
}

/// Computes the HLL numerical flux using caller-supplied wave celerities `c_l`, `c_r`.
///
/// Uses clamped signal speeds `s_l_neg = min(s_l, 0)` and `s_r_pos = max(s_r, 0)`
/// so all three Riemann regimes (supersonic left, subsonic straddling, supersonic
/// right) evaluate through one branchless algebraic formula that auto-vectorizes.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn hll_flux_with_celerities(
    h_l: f64,
    c_l: f64,
    u_l: f64,
    v_l: f64,
    h_r: f64,
    c_r: f64,
    u_r: f64,
    v_r: f64,
) -> Flux {
    let wet_l = h_l > H_DRY;
    let wet_r = h_r > H_DRY;
    let u_star = 0.5 * (u_l + u_r) + c_l - c_r;
    let c_star = 0.5 * (c_l + c_r) + 0.25 * (u_l - u_r);
    let s_l_wet = (u_l - c_l).min(u_star - c_star);
    let s_r_wet = (u_r + c_r).max(u_star + c_star);

    let s_l = if wet_l {
        if wet_r {
            s_l_wet
        } else {
            u_l - c_l
        }
    } else if wet_r {
        u_r - 2.0 * c_r
    } else {
        0.0
    };
    let s_r = if wet_r {
        if wet_l {
            s_r_wet
        } else {
            u_r + c_r
        }
    } else if wet_l {
        u_l + 2.0 * c_l
    } else {
        0.0
    };

    let s_l_neg = s_l.min(0.0);
    let s_r_pos = s_r.max(0.0);
    let denom = s_r_pos - s_l_neg;
    let inv = if denom > 0.0 { 1.0 / denom } else { 0.0 };
    let sl_sr = s_l_neg * s_r_pos;

    let hu_l = h_l * u_l;
    let hu_r = h_r * u_r;
    let fl_mom_n = hu_l * u_l + 0.5 * GRAVITY * h_l * h_l;
    let fr_mom_n = hu_r * u_r + 0.5 * GRAVITY * h_r * h_r;
    let fl_mom_t = hu_l * v_l;
    let fr_mom_t = hu_r * v_r;

    Flux {
        h: (s_r_pos * hu_l - s_l_neg * hu_r + sl_sr * (h_r - h_l)) * inv,
        mom_n: (s_r_pos * fl_mom_n - s_l_neg * fr_mom_n + sl_sr * (hu_r - hu_l)) * inv,
        mom_t: (s_r_pos * fl_mom_t - s_l_neg * fr_mom_t + sl_sr * (h_r * v_r - h_l * v_l)) * inv,
    }
}

/// Computes the HLL numerical flux across an interface with reconstructed left
/// state `(h_l, u_l, v_l)` and right state `(h_r, u_r, v_r)`, where `u` is
/// normal to the interface and `v` is tangential.
#[inline]
pub fn hll_flux(h_l: f64, u_l: f64, v_l: f64, h_r: f64, u_r: f64, v_r: f64) -> Flux {
    if h_l <= H_DRY && h_r <= H_DRY {
        return Flux::ZERO;
    }
    let (s_l, s_r) = wave_speeds(h_l, u_l, h_r, u_r);
    if s_l >= 0.0 {
        return physical_flux(h_l, u_l, v_l);
    }
    if s_r <= 0.0 {
        return physical_flux(h_r, u_r, v_r);
    }
    let denom = s_r - s_l;
    if denom <= 0.0 {
        return Flux::ZERO;
    }
    let hu_l = h_l * u_l;
    let hu_r = h_r * u_r;
    let fl_mom_n = hu_l * u_l + 0.5 * GRAVITY * h_l * h_l;
    let fr_mom_n = hu_r * u_r + 0.5 * GRAVITY * h_r * h_r;
    let fl_mom_t = hu_l * v_l;
    let fr_mom_t = hu_r * v_r;
    let inv = 1.0 / denom;
    let sl_sr = s_l * s_r;
    Flux {
        h: (s_r * hu_l - s_l * hu_r + sl_sr * (h_r - h_l)) * inv,
        mom_n: (s_r * fl_mom_n - s_l * fr_mom_n + sl_sr * (hu_r - hu_l)) * inv,
        mom_t: (s_r * fl_mom_t - s_l * fr_mom_t + sl_sr * (h_r * v_r - h_l * v_l)) * inv,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Equal stationary states produce zero mass flux and exact hydrostatic momentum flux.
    #[test]
    fn hll_stationary_uniform_state_is_exact() {
        let h = 2.5;
        let c = wave_celerity(h);
        let f = hll_flux(h, 0.0, 0.0, h, 0.0, 0.0);
        let fc = hll_flux_with_celerities(h, c, 0.0, 0.0, h, c, 0.0, 0.0);
        assert!(f.h.abs() < 1e-15);
        assert!((f.mom_n - 0.5 * GRAVITY * h * h).abs() < 1e-14);
        assert!(f.mom_t.abs() < 1e-15);
        assert!((fc.h - f.h).abs() < 1e-15);
        assert!((fc.mom_n - f.mom_n).abs() < 1e-14);
        assert!((fc.mom_t - f.mom_t).abs() < 1e-15);
    }

    /// Supercritical rightward flow uses the pure upwind left physical flux.
    #[test]
    fn hll_supercritical_flow_is_pure_upwind() {
        let f = hll_flux(1.0, 10.0, 2.0, 0.5, 8.0, -1.0);
        let fl = physical_flux(1.0, 10.0, 2.0);
        assert_eq!(f, fl);
    }

    /// Wet-dry interface wave speed matches Ritter's exact 2*sqrt(g*h) front speed.
    #[test]
    fn wet_dry_wave_speed_matches_ritter_front() {
        let (s_l, s_r) = wave_speeds(1.0, 0.0, 0.0, 0.0);
        let c = wave_celerity(1.0);
        assert!((s_l + c).abs() < 1e-14);
        assert!((s_r - 2.0 * c).abs() < 1e-14);
        let f = hll_flux(1.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        assert!(f.h > 0.0);
        assert!(f.mom_n > 0.0);
    }

    /// Completely dry interface returns exact zero flux.
    #[test]
    fn dry_dry_interface_returns_zero_flux() {
        assert_eq!(hll_flux(0.0, 0.0, 0.0, 0.0, 0.0, 0.0), Flux::ZERO);
    }
}
