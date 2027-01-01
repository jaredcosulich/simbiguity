//! Closed-form continuum reference formulas for a symmetric 1D
//! migration-selection cline across an environmental step (Haldane 1948,
//! *J. Genet.* 48:277; Nagylaki 1975, *Genetics* 80:595).

use simbiguity_math::float::{abs, exp, sqrt};

use crate::error::EvolutionError;

/// Validates nearest-neighbour migration `m ∈ [0, 0.5]` and positive finite
/// genic selection `s > 0` shared by the closed-form step-cline formulas.
fn validate_step_cline_params(migration: f64, s: f64) -> Result<(), EvolutionError> {
    if !migration.is_finite() || !(0.0..=0.5).contains(&migration) {
        return Err(EvolutionError::InvalidParameter {
            name: "migration",
            value: migration,
        });
    }
    if !s.is_finite() || s <= 0.0 {
        return Err(EvolutionError::InvalidParameter {
            name: "s",
            value: s,
        });
    }
    Ok(())
}

/// Theoretical steady-state width `w = √(3m / s)` (in demes) of a symmetric
/// migration-selection cline across an environmental step (Haldane 1948,
/// *J. Genet.* 48:277; Nagylaki 1975, *Genetics* 80:595).
///
/// # Derivation
///
/// For allele frequency `p(x)` with dispersal variance `σ² = m` per generation
/// and genic selection `+s` for `x < 0` and `−s` for `x > 0`:
///
/// ```text
/// ∂p/∂t = (σ²/2)·p'' + s(x)·p(1 − p)
/// ```
///
/// Integrating once on `x > 0` with `p → 0` as `x → ∞` gives
/// `(σ²/4)·p'² = s·(p²/2 − p³/3)`. At the step `x = 0`, `p = 1/2` by symmetry,
/// so `|p'(0)| = √(s / (3σ²))` and the inverse maximum slope width is
/// `w = 1 / |p'(0)| = σ·√(3/s) = √(3m/s)`.
///
/// Refuses non-finite inputs, `migration` outside `[0, 0.5]`, or `s <= 0`.
pub fn step_cline_width(migration: f64, s: f64) -> Result<f64, EvolutionError> {
    validate_step_cline_params(migration, s)?;
    Ok(sqrt(3.0 * migration / s))
}

/// Closed-form continuum allele frequency `p(x)` at signed distance `x` (in
/// demes) from a symmetric environmental step with nearest-neighbour migration
/// `m` (`σ = √m`) and genic selection `±s` (Haldane 1948; Nagylaki 1975).
///
/// `x < 0` lies on the side favouring allele `A` (`+s`, `p > 1/2`), `x = 0` is
/// the environmental boundary (`p = 1/2`), and `x > 0` lies on the side
/// favouring allele `a` (`−s`, `p < 1/2`).
///
/// # Derivation
///
/// Integrating the first integral `(σ²/4)·p'² = s·p²·(a − b·p)` (with `a = 1/2`,
/// `b = 1/3`) on `x ≥ 0` gives
///
/// ```text
/// x(p) = (σ / (2·√s·√a)) · [L(1/2) − L(p)],
/// L(p) = ln|(√(a − b·p) − √a) / (√(a − b·p) + √a)|.
/// ```
///
/// Inverting `L(p)` analytically yields `z(x) = z₀ · exp(−|x| · √(2s) / σ)`
/// with `z₀ = (√3 − √2) / (√3 + √2) = 5 − 2√6`, and
/// `p(x) = 6·z / (1 + z)²` for `x > 0`, extended oddly about `1/2` via
/// `p(−x) = 1 − p(x)`.
///
/// In the zero-dispersal limit `m = 0`, returns the exact step (`1` for
/// `x < 0`, `1/2` at `x = 0`, `0` for `x > 0`).
///
/// Refuses non-finite inputs, `migration` outside `[0, 0.5]`, or `s <= 0`.
pub fn step_cline_frequency(migration: f64, s: f64, x: f64) -> Result<f64, EvolutionError> {
    validate_step_cline_params(migration, s)?;
    if !x.is_finite() {
        return Err(EvolutionError::InvalidParameter {
            name: "x",
            value: x,
        });
    }
    if x == 0.0 {
        return Ok(0.5);
    }
    if migration == 0.0 {
        return Ok(if x > 0.0 { 0.0 } else { 1.0 });
    }
    let sigma = sqrt(migration);
    let decay = sqrt(2.0 * s) / sigma;
    let z0 = (sqrt(3.0) - sqrt(2.0)) / (sqrt(3.0) + sqrt(2.0));
    let z = z0 * exp(-abs(x) * decay);
    let denom = 1.0 + z;
    let p_right = (6.0 * z) / (denom * denom);
    if x > 0.0 {
        Ok(p_right)
    } else {
        Ok(1.0 - p_right)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `step_cline_width` matches Nagylaki's exact `sqrt(3m/s)` at the
    /// benchmark regimes and returns zero width in the no-migration limit.
    #[test]
    fn step_cline_width_exact_and_zero_migration() {
        let w1 = step_cline_width(0.32, 0.005).expect("valid benchmark params");
        assert!((w1 - 192.0_f64.sqrt()).abs() <= 1e-12);
        assert!((w1 - 13.856406).abs() <= 1e-6);

        let w2 = step_cline_width(0.5, 0.002).expect("valid wide benchmark params");
        assert!((w2 - 750.0_f64.sqrt()).abs() <= 1e-12);

        let w_zero = step_cline_width(0.0, 0.01).expect("m = 0 is valid");
        assert_eq!(w_zero, 0.0);
    }

    /// Verifies `step_cline_frequency` is exactly `0.5` at the step `x = 0`,
    /// satisfies odd symmetry `p(-x) + p(x) == 1`, and matches Haldane-Nagylaki
    /// analytical values across centre and tail positions.
    #[test]
    fn step_cline_frequency_midpoint_and_odd_symmetry() {
        let p0 = step_cline_frequency(0.32, 0.005, 0.0).expect("midpoint");
        assert_eq!(p0, 0.5);

        let p_centre = step_cline_frequency(0.32, 0.005, 0.5).expect("centre deme");
        assert!((p_centre - 0.464891).abs() <= 1e-6);

        let p_tail = step_cline_frequency(0.32, 0.005, 10.5).expect("tail deme");
        assert!((p_tail - 0.091799).abs() <= 1e-6);

        for x in [0.5_f64, 2.5, 10.5, 25.0] {
            let pr = step_cline_frequency(0.32, 0.005, x).expect("right side");
            let pl = step_cline_frequency(0.32, 0.005, -x).expect("left side");
            assert!(
                (pl + pr - 1.0).abs() <= 1e-15,
                "expected odd symmetry at x={x}: p(-x)={pl}, p(x)={pr}"
            );
            assert!(pr < 0.5 && pr > 0.0);
        }
    }

    /// Verifies the zero-dispersal limit `m = 0` collapses to an exact step
    /// function (`1` for `x < 0`, `0.5` at `x = 0`, `0` for `x > 0`).
    #[test]
    fn step_cline_frequency_zero_migration_step_limit() {
        assert_eq!(step_cline_frequency(0.0, 0.01, -3.0).expect("left"), 1.0);
        assert_eq!(step_cline_frequency(0.0, 0.01, 0.0).expect("step"), 0.5);
        assert_eq!(step_cline_frequency(0.0, 0.01, 3.0).expect("right"), 0.0);
    }

    /// Verifies invalid migration rates, non-positive selection, and non-finite
    /// coordinates are rejected with typed `InvalidParameter` errors.
    #[test]
    fn step_cline_formulas_reject_invalid_parameters() {
        assert!(matches!(
            step_cline_width(-0.01, 0.01),
            Err(EvolutionError::InvalidParameter {
                name: "migration",
                ..
            })
        ));
        assert!(matches!(
            step_cline_width(0.51, 0.01),
            Err(EvolutionError::InvalidParameter {
                name: "migration",
                ..
            })
        ));
        assert!(matches!(
            step_cline_width(f64::NAN, 0.01),
            Err(EvolutionError::InvalidParameter {
                name: "migration",
                ..
            })
        ));
        assert!(matches!(
            step_cline_width(0.2, 0.0),
            Err(EvolutionError::InvalidParameter { name: "s", .. })
        ));
        assert!(matches!(
            step_cline_width(0.2, -0.005),
            Err(EvolutionError::InvalidParameter { name: "s", .. })
        ));
        assert!(matches!(
            step_cline_width(0.2, f64::INFINITY),
            Err(EvolutionError::InvalidParameter { name: "s", .. })
        ));
        assert!(matches!(
            step_cline_frequency(0.2, 0.01, f64::NAN),
            Err(EvolutionError::InvalidParameter { name: "x", .. })
        ));
        assert!(matches!(
            step_cline_frequency(0.2, 0.01, f64::NEG_INFINITY),
            Err(EvolutionError::InvalidParameter { name: "x", .. })
        ));
        assert!(matches!(
            step_cline_frequency(0.6, 0.01, 1.0),
            Err(EvolutionError::InvalidParameter {
                name: "migration",
                ..
            })
        ));
        assert!(matches!(
            step_cline_frequency(0.2, 0.0, 1.0),
            Err(EvolutionError::InvalidParameter { name: "s", .. })
        ));
    }
}
