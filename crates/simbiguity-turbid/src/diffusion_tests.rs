use super::*;
use crate::presets::{finger_tissue_at, marble_jensen, milk_jensen, skin_jensen};

/// For μ_a = 0.01 mm⁻¹ and μ_s′ = 1.0 mm⁻¹, effective attenuation
/// μ_eff = √(3 μ_a (μ_a + μ_s′)) = √0.0303 = 0.17407 mm⁻¹ within ±0.1%.
#[test]
fn effective_attenuation() {
    let med = OpticalMedium::from_reduced_per_mm(0.01, 1.0, 0.85, 1.40).unwrap();
    let mu_eff_per_mm = med.effective_attenuation() * 1.0e-3;
    let rel_err = (mu_eff_per_mm - 0.17407).abs() / 0.17407;
    assert!(
        rel_err <= 0.001,
        "expected 0.17407 mm⁻¹ ±0.1%, got {mu_eff_per_mm} (rel_err={rel_err})"
    );
}

/// Optical penetration depth δ = 1 / μ_eff for μ_a = 0.01 mm⁻¹, μ_s′ = 1.0 mm⁻¹
/// is 5.745 mm within ±0.1%.
#[test]
fn penetration_depth() {
    let med = OpticalMedium::from_reduced_per_mm(0.01, 1.0, 0.85, 1.40).unwrap();
    let depth_mm = med.penetration_depth() * 1.0e3;
    let rel_err = (depth_mm - 5.745).abs() / 5.745;
    assert!(
        rel_err <= 0.001,
        "expected 5.745 mm ±0.1%, got {depth_mm} (rel_err={rel_err})"
    );
}

/// Diffuse mean free path ℓ_d = 1 / σ_tr from Jensen et al. (2001) Skin1 red
/// (μ_a = 0.032, μ_s′ = 0.74 mm⁻¹) matches 3.67 mm (±0.5%) and reproduces the
/// catalogued RGB `mean_free_path` values for skin, marble and milk in
/// `simbiguity-materials`.
#[test]
fn skin_mean_free_path_matches_catalog() {
    let skin_red = OpticalMedium::from_reduced_per_mm(0.032, 0.74, 0.80, 1.40).unwrap();
    let ld_mm = skin_red.diffuse_mean_free_path() * 1.0e3;
    let rel_err = (ld_mm - 3.67).abs() / 3.67;
    assert!(
        rel_err <= 0.005,
        "expected 3.67 mm ±0.5%, got {ld_mm} (rel_err={rel_err})"
    );

    for (id, rgb) in [
        ("skin", skin_jensen()),
        ("marble", marble_jensen()),
        ("milk", milk_jensen()),
    ] {
        let catalog_mat = simbiguity_materials::find(id).expect("catalog entry exists");
        let cat_mfp = catalog_mat
            .look
            .expect("look exists")
            .subsurface
            .expect("subsurface block exists")
            .mean_free_path
            .value;
        let calc_mfp = rgb.diffuse_mean_free_paths();
        for ch in 0..3 {
            let err = (calc_mfp[ch] - cat_mfp[ch]).abs() / cat_mfp[ch];
            assert!(
                err <= 0.005,
                "{id} channel {ch}: expected {} m, got {} m (rel_err={err})",
                cat_mfp[ch],
                calc_mfp[ch]
            );
        }
    }
}

/// Fresnel reflectance vanishes at matched index, matches normal incidence
/// ((n−1)/(n+1))², hits 1.0 past the critical angle, and yields Haskell
/// boundary factor A = 1.0 for matched boundaries and A ≈ 2.95 for n = 1.4.
#[test]
fn fresnel_and_boundary_factor_match_textbook_values() {
    assert_eq!(fresnel_reflectance(0.7, 1.4, 1.4), 0.0);
    let r0 = specular_reflectance(1.4, 1.0);
    assert!((fresnel_reflectance(1.0, 1.4, 1.0) - r0).abs() < 1e-12);
    // Critical angle for n=1.4 -> 1.0 has sin θ_c = 1/1.4 => cos θ_c ≈ 0.700; cos_i = 0.5 is TIR.
    assert_eq!(fresnel_reflectance(0.5, 1.4, 1.0), 1.0);
    assert_eq!(boundary_factor_a(1.0, 1.0), 1.0);
    assert_eq!(effective_internal_reflectance(1.0, 1.0), 0.0);

    let a_14 = boundary_factor_a(1.4, 1.0);
    assert!((a_14 - 2.95).abs() < 0.05, "expected A ≈ 2.95, got {a_14}");
    let reff_14 = effective_internal_reflectance(1.4, 1.0);
    assert!(
        (reff_14 - 0.494).abs() < 0.02,
        "expected R_eff ≈ 0.494, got {reff_14}"
    );
}

/// Farrell dipole reflectance decays monotonically with separation ρ, mean
/// photon pathlength grows faster than straight-line ρ (giving DPF ≈ 6–8 in
/// tissue), and the sensitivity banana dives deeper as source and detector
/// move apart.
#[test]
fn dipole_reflectance_dpf_and_banana_depth_behave_physically() {
    let med = OpticalMedium::from_reduced_per_mm(0.01, 1.0, 0.85, 1.40).unwrap();
    let r10 = diffuse_reflectance(&med, 0.010, 1.0).unwrap();
    let r20 = diffuse_reflectance(&med, 0.020, 1.0).unwrap();
    let r30 = diffuse_reflectance(&med, 0.030, 1.0).unwrap();
    assert!(r10 > r20 && r20 > r30 && r30 > 0.0);

    let dpf30 = differential_pathlength_factor(&med, 0.030, 1.0).unwrap();
    assert!(
        (5.0..=9.0).contains(&dpf30),
        "unexpected DPF at 30 mm: {dpf30}"
    );

    // Find peak sensitivity depth midway between source and detector at 10 mm vs 30 mm.
    let peak_depth = |rho_m: f64| -> f64 {
        let mut best_z = 0.0;
        let mut best_v = -1.0;
        for iz in 1..80 {
            let z = iz as f64 * 0.0005;
            let v = banana_sensitivity(&med, rho_m, 0.5 * rho_m, 0.0, z, 1.0).unwrap();
            if v > best_v {
                best_v = v;
                best_z = z;
            }
        }
        best_z
    };
    let z10 = peak_depth(0.010);
    let z30 = peak_depth(0.030);
    assert!(
        z30 > 2.0 * z10,
        "30 mm banana ({z30}) must dive deeper than 10 mm ({z10})"
    );
}

/// Through a 10 mm finger, deep red light (660 nm) transmits orders of
/// magnitude better than blue light (470 nm) because haemoglobin absorbs blue
/// strongly.
#[test]
fn slab_transmittance_passes_red_and_blocks_blue_in_finger() {
    let blue = finger_tissue_at(470.0, 0.96, 0.04).unwrap();
    let red = finger_tissue_at(660.0, 0.96, 0.04).unwrap();
    let t_blue = slab_transmittance(&blue, 0.010, 1.0).unwrap();
    let t_red = slab_transmittance(&red, 0.010, 1.0).unwrap();
    assert!(
        t_red > 100.0 * t_blue,
        "red ({t_red}) must dominate blue ({t_blue})"
    );
    assert!(t_red > 1e-4 && t_red < 1.0);
}

/// Diffusion helpers reject non-positive distances, invalid ambient refractive
/// indices, and zero-absorption mean pathlength queries with `TurbidError`.
#[test]
fn diffusion_rejects_invalid_inputs() {
    let med = OpticalMedium::from_reduced_per_mm(0.01, 1.0, 0.85, 1.40).unwrap();
    assert!(matches!(
        diffuse_reflectance(&med, 0.0, 1.0),
        Err(TurbidError::InvalidDistance { .. })
    ));
    assert!(matches!(
        diffuse_reflectance(&med, 0.01, 0.8),
        Err(TurbidError::InvalidRefractiveIndex { .. })
    ));
    assert!(matches!(
        banana_sensitivity(&med, 0.02, 0.01, 0.0, -0.001, 1.0),
        Err(TurbidError::InvalidDistance { .. })
    ));
    assert!(matches!(
        slab_transmittance(&med, 0.0, 1.0),
        Err(TurbidError::InvalidDistance { .. })
    ));
    assert!(matches!(
        slab_transmittance(&med, 0.01, 0.5),
        Err(TurbidError::InvalidRefractiveIndex { .. })
    ));

    let pure_abs = OpticalMedium::new(10.0, 0.0, 0.0, 1.0).unwrap();
    assert_eq!(diffuse_reflectance(&pure_abs, 0.01, 1.0).unwrap(), 0.0);
    assert!(slab_transmittance(&pure_abs, 0.01, 1.0).unwrap() > 0.0);

    let zero_abs = OpticalMedium::new(0.0, 1000.0, 0.0, 1.0).unwrap();
    assert!(matches!(
        mean_photon_pathlength(&zero_abs, 0.01, 1.0),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
    let vacuum = OpticalMedium::new(0.0, 0.0, 0.0, 1.0).unwrap();
    assert!(matches!(
        diffuse_reflectance(&vacuum, 0.01, 1.0),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
    assert_eq!(slab_transmittance(&vacuum, 0.01, 1.0).unwrap(), 1.0);
}
