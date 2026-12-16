//! Determinism probes and golden-fingerprint tests for `simbiguity-turbid-wasm`.

use simbiguity_core::Fingerprint;
use simbiguity_turbid::{
    differential_pathlength_factor, diffuse_reflectance, mean_photon_pathlength, run_monte_carlo,
    specular_reflectance, LayeredSlab, MonteCarloConfig, OpticalMedium,
};

/// Evaluates analytical diffusion reflectance and a compact seeded MCML photon
/// batch on a semi-infinite turbid slab and hashes the resulting reflectance
/// and transport statistics.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let (mu_a, mu_s_prime, g, n_in) = if scenario % 2 == 0 {
        (0.01, 1.0, 0.85, 1.40)
    } else {
        (0.025, 1.4, 0.80, 1.38)
    };
    let n_photons = (steps.clamp(1, 32) as usize) * 16;

    let mut fp = Fingerprint::new();
    fp.f64(specular_reflectance(n_in, 1.0));

    if let Ok(medium) = OpticalMedium::from_reduced_per_mm(mu_a, mu_s_prime, g, n_in) {
        fp.f64(medium.effective_attenuation())
            .f64(medium.penetration_depth());

        for rho_m in [0.010, 0.020, 0.030] {
            if let Ok(r) = diffuse_reflectance(&medium, rho_m, 1.0) {
                fp.f64(r);
            }
            if let Ok(dpf) = differential_pathlength_factor(&medium, rho_m, 1.0) {
                fp.f64(dpf);
            }
            if let Ok(mpl) = mean_photon_pathlength(&medium, rho_m, 1.0) {
                fp.f64(mpl);
            }
        }

        let slab = LayeredSlab::semi_infinite(medium);
        let cfg = MonteCarloConfig::new(n_photons, u64::from(seed))
            .with_radial_grid(16, 0.016)
            .with_max_steps(500)
            .with_record_paths(0);
        if let Ok(mc) = run_monte_carlo(&slab, cfg) {
            fp.f64(mc.total_diffuse_reflectance)
                .f64(mc.total_absorption)
                .f64(mc.total_transmittance)
                .f64(mc.specular_reflectance);
            fp.f64s(&mc.reflectance_bins);
        }
    }

    let out = fp.finish();
    if out == 0 {
        1
    } else {
        out
    }
}

/// Runs `probe` twice at `steps + k` and returns the digest when both runs
/// match bit-for-bit, or `0` on mismatch.
pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let total = steps.saturating_add(k);
    let a = probe(scenario, seed, total);
    let b = probe(scenario, seed, total);
    if a == b {
        b
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    /// Verifies that the turbid bridge's probe and replay exports match every
    /// golden case recorded in `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            super::probe,
            super::replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
}
