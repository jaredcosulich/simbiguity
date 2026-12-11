//! Pure evaluation kernels for the `simbiguity-turbid-wasm` browser bridge.
//!
//! Each function populates a flat `Vec<f64>` matching the decoding layout in
//! `site/js/engines/turbid.js` so native unit tests and WebAssembly share the
//! exact same numerical code.

use alloc::vec::Vec;

use simbiguity_math::float;
use simbiguity_turbid::{
    banana_sensitivity, differential_pathlength_factor, diffuse_reflectance,
    forward_optical_density, haemoglobin_isosbestic_nm, hbo2_extinction, hbr_extinction,
    marble_jensen, mean_photon_pathlength, milk_jensen, run_monte_carlo, skin_jensen, solve_mbll,
    specular_reflectance, subtract_superficial_od, wax_candle, LayeredSlab, MonteCarloConfig,
    OpticalMedium, PhotonOutcome, PhotonPath, TurbidError,
};

fn outcome_code(o: PhotonOutcome) -> f64 {
    match o {
        PhotonOutcome::Reflected => 0.0,
        PhotonOutcome::Transmitted => 1.0,
        PhotonOutcome::Absorbed => 2.0,
    }
}

/// Packs a list of photon traces into `out`:
/// `[count, (outcome_code, exit_weight, n_pts, x0_mm, z0_mm, ...), ...]`.
fn push_traces(out: &mut Vec<f64>, traces: &[PhotonPath]) {
    out.push(traces.len() as f64);
    for tr in traces {
        out.push(outcome_code(tr.outcome));
        out.push(tr.exit_weight);
        out.push(tr.points_xz.len() as f64);
        for &(px_m, pz_m) in &tr.points_xz {
            out.push(px_m * 1000.0);
            out.push(pz_m * 1000.0);
        }
    }
}

/// Evaluates the homogeneous slab panel: Farrell diffusion vs MCML radial
/// reflectance, 2D PMDF banana sensitivity field, and seeded wandering photon
/// traces.
///
/// `mu_a_per_mm` and `mu_s_prime_per_mm` are in `mm⁻¹`; `rho_mm` is in `mm`.
#[allow(clippy::too_many_arguments)]
pub fn eval_slab(
    mu_a_per_mm: f64,
    mu_s_prime_per_mm: f64,
    g: f64,
    n_in: f64,
    rho_mm: f64,
    photons: u32,
    seed: u32,
    out: &mut Vec<f64>,
) -> Result<(), TurbidError> {
    out.clear();
    let medium = OpticalMedium::from_reduced_per_mm(mu_a_per_mm, mu_s_prime_per_mm, g, n_in)?;
    let rho_mm = rho_mm.clamp(4.0, 45.0);
    let rho_m = rho_mm * 0.001;
    let n_photons = (photons as usize).clamp(200, 12_000);
    let radial_bins = 40usize;
    let max_radius_m = 0.040; // 40 bins × 1 mm

    let slab = LayeredSlab::semi_infinite(medium);
    let mc = run_monte_carlo(
        &slab,
        MonteCarloConfig::new(n_photons, u64::from(seed))
            .with_radial_grid(radial_bins, max_radius_m)
            .with_max_steps(4_000)
            .with_record_paths(140.min(n_photons)),
    )?;

    let t_entry = 1.0 - specular_reflectance(medium.n, 1.0);
    let mu_eff_per_mm = medium.effective_attenuation() * 0.001;
    let pen_depth_mm = medium.penetration_depth() * 1000.0;
    let dpf = differential_pathlength_factor(&medium, rho_m, 1.0)?;
    let mean_path_mm = mean_photon_pathlength(&medium, rho_m, 1.0)? * 1000.0;
    let r_at_rho_mm2 = diffuse_reflectance(&medium, rho_m, 1.0)? * t_entry * 1.0e-6;

    // 2D banana sensitivity field on x ∈ [-4, 48] mm, z ∈ [0, 26] mm.
    let nx = 36usize;
    let nz = 22usize;
    let x_min = -4.0;
    let x_max = 48.0;
    let z_max = 26.0;
    let mut banana = Vec::with_capacity(nx * nz);
    let mut max_b = 0.0_f64;
    for iz in 0..nz {
        let z_m = ((iz as f64 + 0.5) / nz as f64) * z_max * 0.001;
        for ix in 0..nx {
            let x_m = (x_min + ((ix as f64 + 0.5) / nx as f64) * (x_max - x_min)) * 0.001;
            let val = banana_sensitivity(&medium, rho_m, x_m, 0.0, z_m, 1.0).unwrap_or(0.0);
            if val > max_b {
                max_b = val;
            }
            banana.push(val);
        }
    }
    if max_b > 0.0 {
        for v in &mut banana {
            *v /= max_b;
        }
    }

    // Header (11 values).
    out.push(mu_eff_per_mm);
    out.push(pen_depth_mm);
    out.push(dpf);
    out.push(mean_path_mm);
    out.push(r_at_rho_mm2);
    out.push(mc.total_diffuse_reflectance);
    out.push(mc.total_absorption);
    out.push(mc.specular_reflectance);
    out.push(radial_bins as f64);
    out.push(nx as f64);
    out.push(nz as f64);

    // Radial reflectance curves (incident-weighted, mm⁻²).
    for b in 0..radial_bins {
        let r_m = mc.bin_centre_m(b);
        let r_diff_mm2 = diffuse_reflectance(&medium, r_m, 1.0).unwrap_or(0.0) * t_entry * 1.0e-6;
        let r_mc_mm2 = mc.reflectance_bins[b] * t_entry * 1.0e-6;
        out.push(r_m * 1000.0);
        out.push(r_diff_mm2);
        out.push(r_mc_mm2);
    }

    out.extend_from_slice(&banana);
    push_traces(out, &mc.sample_paths);
    Ok(())
}

/// Evaluates the 4-layer adult head fNIRS panel: 760 nm and 850 nm detector
/// intensity changes, short-separation scalp subtraction, MBLL recovery, and
/// Prahl haemoglobin spectra (650–950 nm).
#[allow(clippy::too_many_arguments)]
pub fn eval_head(
    brain_delta_hbo2_um: f64,
    brain_delta_hbr_um: f64,
    scalp_delta_hbt_um: f64,
    long_rho_mm: f64,
    short_rho_mm: f64,
    seed: u32,
    out: &mut Vec<f64>,
) -> Result<(), TurbidError> {
    out.clear();
    let short_rho_mm = short_rho_mm.clamp(5.0, 14.0);
    let long_rho_mm = long_rho_mm.clamp(20.0, 40.0);

    let head_base = LayeredSlab::adult_head_fnirs(800.0, 0.0, 0.0, 0.0, 0.0)?;
    let mc = run_monte_carlo(
        &head_base,
        MonteCarloConfig::new(5_000, u64::from(seed))
            .with_radial_grid(42, 0.042)
            .with_max_steps(4_000)
            .with_record_paths(0),
    )?;

    // Weighted partial pathlengths (in mm) across a narrow band around rho_mm.
    let band_paths_mm = |rho_mm: f64, half_w_mm: f64| -> [f64; 4] {
        let mut accum = [0.0; 4];
        let mut total_w = 0.0;
        for b in 0..mc.reflectance_bins.len() {
            let r_mm = mc.bin_centre_m(b) * 1000.0;
            let refl = mc.reflectance_bins[b];
            if r_mm >= rho_mm - half_w_mm && r_mm <= rho_mm + half_w_mm && refl > 0.0 {
                let w = refl * r_mm;
                total_w += w;
                for (k, slot) in accum.iter_mut().enumerate() {
                    *slot += w * mc.layer_mean_path_bins[b][k] * 1000.0;
                }
            }
        }
        if total_w > 0.0 {
            for v in &mut accum {
                *v /= total_w;
            }
        }
        accum
    };

    let short_paths = band_paths_mm(short_rho_mm, 1.5);
    let long_paths = band_paths_mm(long_rho_mm, 2.5);
    let short_sum: f64 = short_paths.iter().sum();
    let long_sum: f64 = long_paths.iter().sum();

    let short_sens = if short_sum > 0.0 {
        [
            short_paths[0] / short_sum,
            short_paths[1] / short_sum,
            short_paths[2] / short_sum,
            short_paths[3] / short_sum,
        ]
    } else {
        [0.85, 0.14, 0.008, 0.002]
    };
    let long_sens = if long_sum > 0.0 {
        [
            long_paths[0] / long_sum,
            long_paths[1] / long_sum,
            long_paths[2] / long_sum,
            long_paths[3] / long_sum,
        ]
    } else {
        [0.42, 0.34, 0.06, 0.18]
    };

    // Effective partial pathlengths in mm (floored so MBLL remains well-posed).
    let l_scalp_short_mm = short_paths[0].max(18.0);
    let l_brain_short_mm = short_paths[3];
    let l_scalp_long_mm = long_paths[0].max(42.0);
    let l_brain_long_mm = long_paths[3].max(18.0);

    let wls = [760.0, 850.0];
    let brain_o2_m = brain_delta_hbo2_um * 1.0e-6;
    let brain_r_m = brain_delta_hbr_um * 1.0e-6;
    let scalp_o2_m = 0.70 * scalp_delta_hbt_um * 1.0e-6;
    let scalp_r_m = 0.30 * scalp_delta_hbt_um * 1.0e-6;

    let dod_scalp_short = forward_optical_density(
        &wls,
        &[l_scalp_short_mm * 0.001, l_scalp_short_mm * 0.001],
        scalp_o2_m,
        scalp_r_m,
    )?;
    let dod_brain_short = if l_brain_short_mm > 0.0 {
        forward_optical_density(
            &wls,
            &[l_brain_short_mm * 0.001, l_brain_short_mm * 0.001],
            brain_o2_m,
            brain_r_m,
        )?
    } else {
        alloc::vec![0.0, 0.0]
    };
    let dod_scalp_long = forward_optical_density(
        &wls,
        &[l_scalp_long_mm * 0.001, l_scalp_long_mm * 0.001],
        scalp_o2_m,
        scalp_r_m,
    )?;
    let dod_brain_long = forward_optical_density(
        &wls,
        &[l_brain_long_mm * 0.001, l_brain_long_mm * 0.001],
        brain_o2_m,
        brain_r_m,
    )?;

    let da_short_760 = dod_scalp_short[0] + dod_brain_short[0];
    let da_short_850 = dod_scalp_short[1] + dod_brain_short[1];
    let da_long_760 = dod_scalp_long[0] + dod_brain_long[0];
    let da_long_850 = dod_scalp_long[1] + dod_brain_long[1];

    let ratio = l_scalp_long_mm / l_scalp_short_mm;
    let da_clean_760 = subtract_superficial_od(da_long_760, da_short_760, ratio);
    let da_clean_850 = subtract_superficial_od(da_long_850, da_short_850, ratio);

    let eff_brain_path_m = (l_brain_long_mm - ratio * l_brain_short_mm).max(1.0) * 0.001;
    let brain_paths_m = [eff_brain_path_m, eff_brain_path_m];
    let raw_rec = solve_mbll(&wls, &brain_paths_m, &[da_long_760, da_long_850])?;
    let clean_rec = solve_mbll(&wls, &brain_paths_m, &[da_clean_760, da_clean_850])?;

    let di_pct = |da: f64| (float::exp(-da) - 1.0) * 100.0;

    // Header (20 values).
    out.push(haemoglobin_isosbestic_nm());
    out.push(di_pct(da_long_760));
    out.push(di_pct(da_long_850));
    out.push(di_pct(da_short_760));
    out.push(di_pct(da_short_850));
    out.push(raw_rec.delta_hbo2_um());
    out.push(raw_rec.delta_hbr_um());
    out.push(clean_rec.delta_hbo2_um());
    out.push(clean_rec.delta_hbr_um());
    out.push(short_sens[0] + short_sens[1]);
    out.push(long_sens[3]);
    out.push(l_scalp_short_mm);
    out.push(l_brain_short_mm);
    out.push(l_scalp_long_mm);
    out.push(l_brain_long_mm);
    out.push(short_rho_mm);
    out.push(long_rho_mm);
    out.push(31.0);
    out.push(4.0);
    out.push(da_long_760);

    out.extend_from_slice(&short_sens);
    out.extend_from_slice(&long_sens);

    for i in 0..31 {
        let wl = 650.0 + i as f64 * 10.0;
        out.push(wl);
        out.push(hbo2_extinction(wl).unwrap_or(0.0));
        out.push(hbr_extinction(wl).unwrap_or(0.0));
    }
    Ok(())
}

/// Evaluates the candlelight-through-a-finger panel and the Milk / Marble /
/// Skin / Candle Wax side-by-side subsurface scattering comparison.
pub fn eval_hand(
    thickness_mm: f64,
    oxygenation: f64,
    melanin: f64,
    seed: u32,
    out: &mut Vec<f64>,
) -> Result<(), TurbidError> {
    out.clear();
    let thick_mm = thickness_mm.clamp(4.0, 22.0);
    let thick_m = thick_mm * 0.001;
    let oxy = oxygenation.clamp(0.4, 1.0);
    let mel = melanin.clamp(0.0, 0.35);

    // Modulate Jensen Skin1 RGB with blood oxygenation (deoxy blood absorbs
    // 650 nm red strongly) and melanin (λ^-3.33 hits blue ~3.4x harder than red).
    let base = skin_jensen();
    let deoxy_boost = 1.0 + 1.8 * (1.0 - oxy);
    let mel_scale = mel * 600.0; // m⁻¹
    let finger_rgb = [
        OpticalMedium::from_reduced(
            base.red.mu_a * deoxy_boost + mel_scale * 0.25,
            base.red.mu_s_prime(),
            base.red.g,
            base.red.n,
        )?,
        OpticalMedium::from_reduced(
            base.green.mu_a * (1.0 + 0.4 * (1.0 - oxy)) + mel_scale * 0.55,
            base.green.mu_s_prime(),
            base.green.g,
            base.green.n,
        )?,
        OpticalMedium::from_reduced(
            base.blue.mu_a + mel_scale * 1.10,
            base.blue.mu_s_prime(),
            base.blue.g,
            base.blue.n,
        )?,
    ];

    let mut trans = [0.0; 3];
    let mut refl = [0.0; 3];
    let mut finger_traces: Vec<Vec<PhotonPath>> = Vec::with_capacity(3);
    for (ch, med) in finger_rgb.iter().enumerate() {
        let slab = LayeredSlab::finite_slab("finger", thick_m, *med)?;
        let mc = run_monte_carlo(
            &slab,
            MonteCarloConfig::new(1_200, u64::from(seed) + ch as u64 * 17)
                .with_radial_grid(16, 0.016)
                .with_max_steps(2_000)
                .with_record_paths(45),
        )?;
        trans[ch] = mc.total_transmittance;
        refl[ch] = mc.total_diffuse_reflectance;
        finger_traces.push(mc.sample_paths);
    }

    // Candlelight (~2000 K) RGB weights multiplied by finger transmission.
    let candle = [1.0, 0.44, 0.11];
    let glow = [
        candle[0] * trans[0],
        candle[1] * trans[1],
        candle[2] * trans[2],
    ];

    let mats = [milk_jensen(), marble_jensen(), skin_jensen(), wax_candle()];
    let mat_bins = 24usize;
    let mat_dr_mm = 0.5;

    // Header (13 values).
    out.push(thick_mm);
    out.push(trans[0]);
    out.push(trans[1]);
    out.push(trans[2]);
    out.push(refl[0]);
    out.push(refl[1]);
    out.push(refl[2]);
    out.push(glow[0]);
    out.push(glow[1]);
    out.push(glow[2]);
    out.push(mats.len() as f64);
    out.push(mat_bins as f64);
    out.push(mat_dr_mm);

    for mat in &mats {
        let mfp_m = mat.diffuse_mean_free_paths();
        out.push(mfp_m[0] * 1000.0);
        out.push(mfp_m[1] * 1000.0);
        out.push(mfp_m[2] * 1000.0);
        let channels = [mat.red, mat.green, mat.blue];
        for b in 0..mat_bins {
            let rho_m = (b as f64 + 0.5) * mat_dr_mm * 0.001;
            for ch in &channels {
                let t_entry = 1.0 - specular_reflectance(ch.n, 1.0);
                let rd_mm2 = diffuse_reflectance(ch, rho_m, 1.0).unwrap_or(0.0) * t_entry * 1.0e-6;
                out.push(rd_mm2);
            }
        }
    }

    for ch_traces in &finger_traces {
        push_traces(out, ch_traces);
    }
    Ok(())
}

#[cfg(test)]
#[path = "eval_tests.rs"]
mod tests;
