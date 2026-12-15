//! # Turbid quickstart: diffusion penetration depth and fNIRS Beer–Lambert
//!
//! Evaluates diffusion theory for tissue-like optical properties
//! (`mu_a = 0.01 mm^-1`, `mu_s' = 1.0 mm^-1`, `g = 0.85`, `n = 1.40`, matching
//! `diffusion::tests::effective_attenuation` and
//! `diffusion::tests::penetration_depth`):
//!
//! - effective attenuation: `mu_eff = sqrt(3 * mu_a * (mu_a + mu_s')) = 0.17407 mm^-1`
//! - optical penetration depth: `delta = 1 / mu_eff = 5.745 mm`
//!
//! Also encodes a known haemoglobin change (`+6.5 µM HbO2`, `-2.8 µM HbR`) at
//! 760 nm and 850 nm with `forward_optical_density` and recovers it cleanly
//! with `solve_mbll` (matching `spectroscopy::tests::beer_lambert_round_trip`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-turbid --example turbid_quickstart
//! ```

use simbiguity_turbid::{
    forward_optical_density, solve_mbll, HaemoglobinChange, OpticalMedium, TurbidError,
};

struct Quickstart {
    mu_eff_per_mm: f64,
    penetration_depth_mm: f64,
    recovered: HaemoglobinChange,
}

fn run() -> Result<Quickstart, TurbidError> {
    let med = OpticalMedium::from_reduced_per_mm(0.01, 1.0, 0.85, 1.40)?;
    let mu_eff_per_mm = med.effective_attenuation() * 1.0e-3;
    let penetration_depth_mm = med.penetration_depth() * 1.0e3;

    let wavelengths_nm = [760.0, 850.0];
    let pathlengths_m = [0.18, 0.165];
    let dod = forward_optical_density(&wavelengths_nm, &pathlengths_m, 6.5e-6, -2.8e-6)?;
    let recovered = solve_mbll(&wavelengths_nm, &pathlengths_m, &dod)?;

    Ok(Quickstart {
        mu_eff_per_mm,
        penetration_depth_mm,
        recovered,
    })
}

fn main() -> Result<(), TurbidError> {
    let q = run()?;
    println!("Turbid tissue diffusion (mu_a = 0.01 mm^-1, mu_s' = 1.0 mm^-1)");
    println!(
        "  effective attenuation: {:.5} mm^-1 (textbook 0.17407 mm^-1)",
        q.mu_eff_per_mm
    );
    println!(
        "  penetration depth:     {:.3} mm    (textbook 5.745 mm)",
        q.penetration_depth_mm
    );
    println!(
        "  MBLL recovered dHbO2:  {:+.3} uM   (textbook +6.500 uM)",
        q.recovered.delta_hbo2_um()
    );
    println!(
        "  MBLL recovered dHbR:   {:+.3} uM   (textbook -2.800 uM)",
        q.recovered.delta_hbr_um()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Diffusion theory yields mu_eff = 0.17407 mm^-1 and delta = 5.745 mm for
    /// tissue-like scattering, and 760/850 nm MBLL recovers +6.5 uM HbO2 and
    /// -2.8 uM HbR to within 1e-9 mol/L.
    #[test]
    fn diffusion_depth_and_fnirs_mbll_match_textbook() {
        let q = run().expect("turbid quickstart parameters are valid");
        assert!(
            (q.mu_eff_per_mm - 0.17407).abs() / 0.17407 <= 0.001,
            "mu_eff = {} mm^-1",
            q.mu_eff_per_mm
        );
        assert!(
            (q.penetration_depth_mm - 5.745).abs() / 5.745 <= 0.001,
            "penetration depth = {} mm",
            q.penetration_depth_mm
        );
        assert!(
            (q.recovered.delta_hbo2_molar - 6.5e-6).abs() <= 1.0e-9,
            "dHbO2 = {} M",
            q.recovered.delta_hbo2_molar
        );
        assert!(
            (q.recovered.delta_hbr_molar + 2.8e-6).abs() <= 1.0e-9,
            "dHbR = {} M",
            q.recovered.delta_hbr_molar
        );
    }
}
