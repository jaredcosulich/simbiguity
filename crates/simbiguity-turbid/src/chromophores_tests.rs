use super::*;

/// Prahl's oxy- and deoxyhaemoglobin extinction curves cross at the near-infrared
/// isosbestic point near 800 nm (±15 nm), so pairing 760 nm (where HbR dominates)
/// with 850 nm (where HbO₂ dominates) separates oxygenation from blood volume.
#[test]
fn haemoglobin_isosbestic_point() {
    let iso = haemoglobin_isosbestic_nm();
    assert!(
        (iso - 800.0).abs() <= 15.0,
        "expected isosbestic point near 800 ± 15 nm, got {iso}"
    );
    let o2_760 = hbo2_extinction(760.0).unwrap();
    let r_760 = hbr_extinction(760.0).unwrap();
    let o2_850 = hbo2_extinction(850.0).unwrap();
    let r_850 = hbr_extinction(850.0).unwrap();
    assert!(r_760 > o2_760, "HbR must exceed HbO₂ at 760 nm");
    assert!(o2_850 > r_850, "HbO₂ must exceed HbR at 850 nm");
}

/// Water absorption rises sharply toward its 970 nm overtone band while
/// Jacques' melanin power law falls monotonically across 450–950 nm; composite
/// tissue absorption sums all four chromophores linearly in SI m⁻¹.
#[test]
fn water_melanin_and_composite_tissue_absorption() {
    let w650 = water_absorption(650.0).unwrap();
    let w950 = water_absorption(950.0).unwrap();
    assert!(
        w950 > 50.0 * w650,
        "water absorbs far more at 950 nm than 650 nm"
    );

    let m450 = melanin_absorption(450.0).unwrap();
    let m650 = melanin_absorption(650.0).unwrap();
    let m950 = melanin_absorption(950.0).unwrap();
    assert!(m450 > m650 && m650 > m950);

    let mu_650 = tissue_absorption(650.0, 50e-6, 20e-6, 0.70, 0.01).unwrap();
    let expected = molar_to_mu_a(hbo2_extinction(650.0).unwrap(), 50e-6)
        + molar_to_mu_a(hbr_extinction(650.0).unwrap(), 20e-6)
        + 0.70 * w650
        + 0.01 * m650;
    assert!((mu_650 - expected).abs() < 1e-12);

    // Endpoint 950 nm evaluates cleanly too.
    assert!(hbo2_extinction(950.0).unwrap() > 1000.0);
    assert!(water_absorption(950.0).unwrap() > 30.0);
}

/// The 650–780 nm overlap helper returns 27 samples at 5 nm spacing matching
/// `simbiguity-colour`'s spectral grid so skin renderers can consume it directly.
#[test]
fn skin_overlap_650_to_780_has_27_five_nm_samples() {
    let samples = skin_overlap_650_780_nm(45e-6, 20e-6, 0.70, 0.02).unwrap();
    assert_eq!(samples.len(), SKIN_OVERLAP_SAMPLES);
    assert_eq!(samples[0].0, 650.0);
    assert_eq!(samples[1].0, 655.0);
    assert_eq!(samples[26].0, 780.0);
    for &(_, mu_a) in &samples {
        assert!(mu_a > 0.0 && mu_a.is_finite());
    }
}

/// Out-of-range wavelengths and negative or non-finite chromophore fractions
/// return structured `TurbidError` variants instead of panicking.
#[test]
fn chromophore_functions_reject_invalid_inputs() {
    assert!(matches!(
        hbo2_extinction(300.0),
        Err(TurbidError::WavelengthOutOfRange { .. })
    ));
    assert!(matches!(
        hbr_extinction(1200.0),
        Err(TurbidError::WavelengthOutOfRange { .. })
    ));
    assert!(matches!(
        water_absorption(f64::NAN),
        Err(TurbidError::WavelengthOutOfRange { .. })
    ));
    assert!(matches!(
        melanin_absorption(400.0),
        Err(TurbidError::WavelengthOutOfRange { .. })
    ));
    assert!(matches!(
        tissue_absorption(760.0, -1e-6, 0.0, 0.7, 0.0),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
    assert!(matches!(
        tissue_absorption(760.0, 0.0, 0.0, f64::INFINITY, 0.0),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
}
