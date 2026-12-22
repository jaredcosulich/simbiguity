//! Correlated colour temperature (McCamy 1992) and Planckian-locus distance
//! `Duv` (Ohno 2014) from CIE 1931 `(x, y)` chromaticity coordinates.
//!
//! References:
//! - C. S. McCamy, *Correlated Color Temperature as an Explicit Function of
//!   Chromaticity Coordinates*, Color Research & Application 17(2), 142–144,
//!   1992.
//! - Y. Ohno, *Practical Use and Calculation of CCT and Duv*, LEUKOS 10(1),
//!   47–55, 2014.

use simbiguity_math::float;

use crate::cie::light_xyz;
use crate::spectrum::Spectrum;

/// Correlated colour temperature (CCT, in kelvin) from CIE 1931 chromaticity
/// `(x, y)` via McCamy's (1992) cubic approximation.
///
/// Uses the isotemperature epicentre `(x_e, y_e) = (0.3320, 0.1858)`:
///
/// ```text
/// n = (x − 0.3320) / (0.1858 − y)
/// CCT = 449·n³ + 3525·n² + 6823.3·n + 5520.33
/// ```
///
/// Accurate to within ~2 K over 2856–6500 K (e.g. CIE illuminant A at
/// `(0.44757, 0.40745)` gives `n = −0.52141`, `CCT = 2857 K`). Returns `0.0`
/// for non-finite inputs or when `y` coincides with the epicentre.
pub fn cct_mccamy(x: f64, y: f64) -> f64 {
    if !(x.is_finite() && y.is_finite()) {
        return 0.0;
    }
    let denom = 0.1858 - y;
    if float::abs(denom) < 1e-12 {
        return 0.0;
    }
    let n = (x - 0.3320) / denom;
    let cct = ((449.0 * n + 3525.0) * n + 6823.3) * n + 5520.33;
    if cct.is_finite() && cct > 0.0 {
        cct
    } else {
        0.0
    }
}

/// Converts CIE 1931 `(x, y)` chromaticity to CIE 1960 UCS `(u, v)`.
fn xy_to_uv1960(x: f64, y: f64) -> Option<(f64, f64)> {
    if !(x.is_finite() && y.is_finite()) {
        return None;
    }
    let denom = -2.0 * x + 12.0 * y + 3.0;
    if !denom.is_finite() || denom <= 1e-12 {
        return None;
    }
    Some((4.0 * x / denom, 6.0 * y / denom))
}

/// CIE 1960 UCS `(u, v)` coordinates of an ideal Planckian radiator at `kelvin`.
fn planckian_uv1960(kelvin: f64) -> (f64, f64) {
    match Spectrum::blackbody(kelvin) {
        Ok(spec) => {
            let (bx, by) = light_xyz(&spec).chromaticity();
            xy_to_uv1960(bx, by).unwrap_or((0.0, 0.0))
        }
        Err(_) => (0.0, 0.0),
    }
}

/// Signed distance `Duv` from CIE 1931 chromaticity `(x, y)` to the Planckian
/// locus in CIE 1960 UCS `(u, v)` space, following Ohno (2014).
///
/// Positive values lie above the Planckian locus (greenish tint); negative
/// values lie below it (pink/magenta tint). ANSI C78.377 nominal white LEDs
/// stay within `|Duv| ≤ 0.006`. Returns `0.0` for non-finite or degenerate
/// coordinates.
pub fn duv(x: f64, y: f64) -> f64 {
    let Some((u, v)) = xy_to_uv1960(x, y) else {
        return 0.0;
    };

    const STEPS: usize = 32;
    const T_MIN: f64 = 1_000.0;
    const T_MAX: f64 = 25_000.0;
    let ln_min = float::ln(T_MIN);
    let ln_step = (float::ln(T_MAX) - ln_min) / STEPS as f64;

    let dist_sq = |t: f64| -> f64 {
        let (ub, vb) = planckian_uv1960(t);
        let du = u - ub;
        let dv = v - vb;
        du * du + dv * dv
    };

    let mut best_idx = 0usize;
    let mut best_d2 = f64::INFINITY;
    for i in 0..=STEPS {
        let t = float::exp(ln_min + ln_step * i as f64);
        let d2 = dist_sq(t);
        if d2 < best_d2 {
            best_d2 = d2;
            best_idx = i;
        }
    }

    let mut a = ln_min + ln_step * best_idx.saturating_sub(1) as f64;
    let mut b = ln_min + ln_step * (best_idx + 1).min(STEPS) as f64;
    const INV_PHI: f64 = 0.618_033_988_749_894_9;
    let mut c = b - INV_PHI * (b - a);
    let mut d = a + INV_PHI * (b - a);
    let mut fc = dist_sq(float::exp(c));
    let mut fd = dist_sq(float::exp(d));
    for _ in 0..32 {
        if fc < fd {
            b = d;
            d = c;
            fd = fc;
            c = b - INV_PHI * (b - a);
            fc = dist_sq(float::exp(c));
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + INV_PHI * (b - a);
            fd = dist_sq(float::exp(d));
        }
    }

    let t_star = float::exp(0.5 * (a + b));
    let (ub, vb) = planckian_uv1960(t_star);
    let dist = float::sqrt((u - ub) * (u - ub) + (v - vb) * (v - vb));

    let dt = (t_star * 1e-3).max(0.5);
    let (u_hi, v_hi) = planckian_uv1960(t_star + dt);
    let (u_lo, v_lo) = planckian_uv1960((t_star - dt).max(500.0));
    let tu = u_hi - u_lo;
    let tv = v_hi - v_lo;
    let cross = tv * (u - ub) - tu * (v - vb);
    if cross >= 0.0 {
        dist
    } else {
        -dist
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Acceptance test (`required`, 2856 ± 5 K): McCamy 1992 cubic on CIE
    /// Illuminant A chromaticity `(0.44757, 0.40745)` reads 2857 K, and a
    /// 2856 K `Spectrum::incandescent` lamp agrees within 5 K.
    #[test]
    fn cct_mccamy_of_illuminant_a() {
        let cct = cct_mccamy(0.44757, 0.40745);
        assert!(
            (cct - 2856.0).abs() <= 5.0,
            "expected McCamy CCT 2856 ± 5 K for CIE A, got {cct:.2} K"
        );
        let (ix, iy) = light_xyz(&Spectrum::incandescent(2856.0).unwrap()).chromaticity();
        let lamp_cct = cct_mccamy(ix, iy);
        assert!(
            (lamp_cct - 2856.0).abs() <= 5.0,
            "expected McCamy CCT 2856 ± 5 K for 2856 K incandescent lamp, got {lamp_cct:.2} K"
        );
    }

    /// `cct_mccamy` and `duv` recover D65 and Planckian blackbody temperatures
    /// with near-zero `Duv`, give opposite signs above vs below the Planckian
    /// locus, and return `0.0` on non-finite or epicentre inputs.
    #[test]
    fn cct_mccamy_and_duv_handle_locus_sign_and_invalid_inputs() {
        let (dx, dy) = light_xyz(&Spectrum::d65()).chromaticity();
        let d65_cct = cct_mccamy(dx, dy);
        assert!((d65_cct - 6504.0).abs() < 20.0, "D65 CCT = {d65_cct}");
        assert!(
            duv(dx, dy) > 0.0 && duv(dx, dy) < 0.005,
            "D65 lies slightly above locus"
        );

        let (bx, by) = light_xyz(&Spectrum::blackbody(3000.0).unwrap()).chromaticity();
        assert!(duv(bx, by).abs() < 1e-4, "blackbody sits on locus");
        assert!(duv(bx, by + 0.01) > 0.0, "above locus is positive Duv");
        assert!(duv(bx, by - 0.01) < 0.0, "below locus is negative Duv");

        assert_eq!(cct_mccamy(f64::NAN, 0.4), 0.0);
        assert_eq!(cct_mccamy(0.3, 0.1858), 0.0);
        assert_eq!(duv(f64::NAN, 0.4), 0.0);
        assert_eq!(duv(1.0, -1.0), 0.0);
    }
}
