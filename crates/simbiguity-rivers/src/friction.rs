//! Manning bed friction and cited roughness constants (Chow 1959).

use simbiguity_math::float::{powf, sqrt};

use crate::wetdry::{GRAVITY, H_DRY};

/// Cited Manning roughness presets from Chow (1959), *Open-Channel Hydraulics*, Table 5-6.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManningSurface {
    /// Finished troweled concrete channel (`n = 0.013`).
    Concrete,
    /// Clean gravel-bed river channel (`n = 0.030`).
    GravelBed,
    /// Pasture and high-grass floodplain (`n = 0.045`).
    FloodplainGrass,
    /// Medium-to-dense forested floodplain (`n = 0.100`).
    Forest,
}

impl ManningSurface {
    /// Returns the cited Manning roughness coefficient `n` (s / m^(1/3)).
    pub const fn manning_n(self) -> f64 {
        match self {
            ManningSurface::Concrete => 0.013,
            ManningSurface::GravelBed => 0.030,
            ManningSurface::FloodplainGrass => 0.045,
            ManningSurface::Forest => 0.100,
        }
    }
}

/// Computes deterministic inverse cube root `x^(-1/3)` of a strictly positive
/// `f64` using division-free Newton iteration (`y <- y * (4/3 - (1/3) x y^3)`),
/// bit-identical across native and WASM builds.
#[inline]
pub fn inv_cbrt_positive(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let bits = x.to_bits();
    let mut y = f64::from_bits(0x5540_0000_0000_0000u64.saturating_sub(bits / 3));
    let third_x = (1.0 / 3.0) * x;
    // Five division-free Newton steps reach full 53-bit precision from ~5-bit guess.
    for _ in 0..5 {
        let y3 = y * y * y;
        y *= 4.0 / 3.0 - third_x * y3;
    }
    y
}

/// Computes deterministic cube root `x^(1/3)` of a strictly positive `f64`
/// without floating-point division (`x * (x^(-1/3))^2`).
#[inline]
pub fn cbrt_positive(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let inv = inv_cbrt_positive(x);
    x * inv * inv
}

/// Analytic uniform-flow velocity from Manning's equation:
/// `u = (1 / n) * R^(2/3) * S^(1/2)`.
///
/// Returns `0.0` if any parameter is non-positive.
pub fn manning_uniform_velocity(manning_n: f64, hydraulic_radius: f64, slope: f64) -> f64 {
    if manning_n <= 0.0 || hydraulic_radius <= 0.0 || slope <= 0.0 {
        return 0.0;
    }
    (1.0 / manning_n) * powf(hydraulic_radius, 2.0 / 3.0) * sqrt(slope)
}

/// Applies semi-implicit Manning bed friction over substep `dt` to discharges
/// `(hu, hv)` at water depth `h`.
///
/// The update `hu^{n+1} = hu / (1 + dt * g * n^2 * |u| / h^(4/3))` is
/// unconditionally stable, never reverses velocity direction, and matches the
/// exact Manning steady-state balance `S_f = S_0`.
#[inline]
pub fn apply_manning_friction(h: f64, hu: f64, hv: f64, manning_n: f64, dt: f64) -> (f64, f64) {
    if h <= H_DRY || manning_n <= 0.0 || dt <= 0.0 {
        return (hu, hv);
    }
    if hu == 0.0 && hv == 0.0 {
        return (0.0, 0.0);
    }
    let q = sqrt(hu * hu + hv * hv);
    let inv_h13 = inv_cbrt_positive(h);
    let inv_h = 1.0 / h;
    let inv_h73 = inv_h * inv_h * inv_h13;
    let factor = 1.0 / (1.0 + dt * GRAVITY * manning_n * manning_n * q * inv_h73);
    (hu * factor, hv * factor)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cited Manning roughness constants increase monotonically from concrete to forest.
    #[test]
    fn manning_surface_constants_are_ordered_and_cited() {
        assert_eq!(ManningSurface::Concrete.manning_n(), 0.013);
        assert_eq!(ManningSurface::GravelBed.manning_n(), 0.030);
        assert_eq!(ManningSurface::FloodplainGrass.manning_n(), 0.045);
        assert_eq!(ManningSurface::Forest.manning_n(), 0.100);
        assert!(ManningSurface::Concrete.manning_n() < ManningSurface::GravelBed.manning_n());
        assert!(
            ManningSurface::GravelBed.manning_n() < ManningSurface::FloodplainGrass.manning_n()
        );
        assert!(ManningSurface::FloodplainGrass.manning_n() < ManningSurface::Forest.manning_n());
    }

    /// Deterministic cube root and reciprocal cube root match analytic powers across 12 orders of magnitude.
    #[test]
    fn cbrt_positive_is_accurate_across_scales() {
        for x in [1e-6, 0.001, 0.125, 1.0, 8.0, 27.0, 1000.0] {
            let c = cbrt_positive(x);
            let inv_c = inv_cbrt_positive(x);
            assert!(((c * c * c - x) / x).abs() < 1e-13, "cbrt({x}) = {c}");
            assert!(
                (inv_c * c - 1.0).abs() < 1e-13,
                "inv_cbrt({x}) * cbrt({x}) = {}",
                inv_c * c
            );
        }
        assert_eq!(cbrt_positive(0.0), 0.0);
        assert_eq!(inv_cbrt_positive(0.0), 0.0);
    }

    /// Analytic Manning uniform velocity gives 1.054 m/s for n=0.03, R=1 m, S=0.001.
    #[test]
    fn analytic_manning_formula_matches_benchmark() {
        let u = manning_uniform_velocity(0.03, 1.0, 0.001);
        assert!((u - 1.054_092_553_389_459_8).abs() < 1e-12);
        assert_eq!(manning_uniform_velocity(0.0, 1.0, 0.001), 0.0);
        assert_eq!(manning_uniform_velocity(0.03, 0.0, 0.001), 0.0);
    }

    /// Semi-implicit friction damps momentum without ever reversing sign, even at tiny depths.
    #[test]
    fn semi_implicit_friction_never_reverses_flow() {
        let (hu, hv) = apply_manning_friction(1e-4, 5e-4, -2e-4, 0.1, 1.0);
        assert!(hu > 0.0 && hu < 5e-4);
        assert!(hv < 0.0 && hv > -2e-4);
        assert_eq!(apply_manning_friction(1.0, 2.0, 0.0, 0.0, 0.1), (2.0, 0.0));
        assert_eq!(apply_manning_friction(0.0, 2.0, 0.0, 0.03, 0.1), (2.0, 0.0));
    }
}
