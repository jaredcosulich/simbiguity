//! # Morphogenesis quickstart: Turing dispersion and stepped Schnakenberg pattern
//!
//! Evaluates exact linear-stability Turing thresholds for the Schnakenberg
//! leopard kinetics (`a = 0.1, b = 0.9, γ = 1.0, D_u = 1.0, D_v = 20.0`,
//! critical diffusion ratio `d_c = (7 + 3*sqrt(5)) / 1.6 ≈ 8.5676` and fastest
//! growing wavelength `λ* ≈ 12.911`, citing `stable_parameters_decay_to_uniform`
//! and `pattern_wavelength_matches_linear_theory` in `tests/acceptance.rs`).
//! Then steps a tiny `16x16` `Pattern` via `Simulation::step` to verify
//! exact zero drift at the homogeneous steady state (citing
//! `uniform_state_stays_uniform_without_noise` in `tests/acceptance.rs`),
//! seeds noise, and verifies bit-exact `Snapshot` restore.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-morphogenesis --example morphogenesis_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_morphogenesis::{
    critical_diffusion_ratio, fastest_wavelength, presets, turing_unstable, Domain,
    MorphogenesisError, Pattern, PatternInput,
};

struct Quickstart {
    is_turing_unstable: bool,
    critical_ratio: f64,
    fastest_wavelength: f64,
    uniform_contrast: f64,
    contrast_at_snapshot: f64,
    contrast_after_restore: f64,
}

fn run() -> Result<Quickstart, MorphogenesisError> {
    let model = presets::leopard_model();
    let is_turing_unstable = turing_unstable(&model);
    let critical_ratio =
        critical_diffusion_ratio(&model).ok_or(MorphogenesisError::InvalidParameter {
            name: "critical_diffusion_ratio",
            value: f64::NAN,
        })?;
    let fastest_wavelength =
        fastest_wavelength(&model).ok_or(MorphogenesisError::InvalidParameter {
            name: "fastest_wavelength",
            value: f64::NAN,
        })?;

    let domain = Domain::plane(16, 16, 1.0)?;
    let mut pat = Pattern::new(model, domain, 42)?;
    for _ in 0..20 {
        pat.step(Seconds(0.05));
    }
    let uniform_contrast = pat.state().contrast;

    pat.apply(PatternInput::AddNoise { amplitude: 0.05 });
    for _ in 0..20 {
        pat.step(Seconds(0.05));
    }
    let snap = pat.snapshot();
    let contrast_at_snapshot = pat.state().contrast;

    for _ in 0..5 {
        pat.step(Seconds(0.05));
    }
    pat.restore(&snap);
    let contrast_after_restore = pat.state().contrast;

    Ok(Quickstart {
        is_turing_unstable,
        critical_ratio,
        fastest_wavelength,
        uniform_contrast,
        contrast_at_snapshot,
        contrast_after_restore,
    })
}

fn main() -> Result<(), MorphogenesisError> {
    let q = run()?;
    println!("Schnakenberg leopard kinetics (a = 0.1, b = 0.9, D_v / D_u = 20)");
    println!(
        "  Turing-unstable:        {} (textbook true, since 20 > d_c)",
        q.is_turing_unstable
    );
    println!(
        "  critical ratio d_c:     {:.4} (textbook (7 + 3*sqrt(5)) / 1.6 = 8.5676)",
        q.critical_ratio
    );
    println!(
        "  fastest wavelength λ*:  {:.4} (textbook 2π / k_peak = 12.9107)",
        q.fastest_wavelength
    );
    println!(
        "Stepped 16x16 Pattern: uniform contrast = {:.1e}, seeded contrast = {:.5} (restored = {:.5})",
        q.uniform_contrast, q.contrast_at_snapshot, q.contrast_after_restore
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Schnakenberg leopard preset is Turing-unstable with exact critical
    /// diffusion ratio `d_c ≈ 8.5676` and fastest wavelength `λ* ≈ 12.911`,
    /// its unperturbed steady state stays strictly uniform, and a seeded
    /// `16x16` pattern restores its snapshot bit-identically.
    #[test]
    fn schnakenberg_turing_threshold_and_pattern_snapshot() {
        let q = run().expect("morphogenesis quickstart parameters are valid");
        assert!(q.is_turing_unstable);
        let exact_dc = (7.0 + 3.0 * 5.0_f64.sqrt()) / 1.6;
        assert!(
            (q.critical_ratio - exact_dc).abs() < 1e-12,
            "critical_ratio = {} (expected {})",
            q.critical_ratio,
            exact_dc
        );
        assert!(
            (q.fastest_wavelength - 12.9107).abs() < 1e-3,
            "fastest_wavelength = {}",
            q.fastest_wavelength
        );
        assert_eq!(q.uniform_contrast, 0.0);
        assert!(q.contrast_at_snapshot > 0.0);
        assert_eq!(
            q.contrast_after_restore.to_bits(),
            q.contrast_at_snapshot.to_bits()
        );
    }
}
