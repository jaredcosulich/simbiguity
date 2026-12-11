use super::*;

/// Encoding known ΔHbO₂ and ΔHbR changes into 760 nm and 850 nm optical
/// densities via `forward_optical_density` and inverting with `solve_mbll`
/// recovers both concentrations to within ±1e-9 mol/L (exact LU round-trip).
#[test]
fn beer_lambert_round_trip() {
    let wls = [760.0, 850.0];
    let paths = [0.18, 0.165]; // 30 mm * DPF ~6.0 and ~5.5
    let true_hbo2 = 6.5e-6; // +6.5 µM
    let true_hbr = -2.8e-6; // -2.8 µM

    let dod = forward_optical_density(&wls, &paths, true_hbo2, true_hbr).unwrap();
    // 760 nm absorption falls (intensity rises) while 850 nm absorption rises (intensity falls).
    assert!(dod[0] < 0.0 && dod[1] > 0.0);

    let recovered = solve_mbll(&wls, &paths, &dod).unwrap();
    assert!((recovered.delta_hbo2_molar - true_hbo2).abs() <= 1.0e-9);
    assert!((recovered.delta_hbr_molar - true_hbr).abs() <= 1.0e-9);
    assert!((recovered.delta_total_molar() - (true_hbo2 + true_hbr)).abs() <= 1.0e-9);
    assert!((recovered.delta_hbo2_um() - 6.5).abs() <= 1.0e-3);
    assert!((recovered.delta_hbr_um() + 2.8).abs() <= 1.0e-3);
}

/// Overdetermined multi-wavelength MBLL (3+ wavelengths) solves the normal
/// equations `Aᵀ A x = Aᵀ b` and recovers known ΔHbO₂ and ΔHbR exactly.
#[test]
fn three_wavelength_mbll_recovers_concentrations() {
    let wls = [730.0, 800.0, 850.0];
    let paths = [0.18, 0.175, 0.165];
    let true_hbo2 = 8.0e-6;
    let true_hbr = -3.0e-6;

    let dod = forward_optical_density(&wls, &paths, true_hbo2, true_hbr).unwrap();
    let rec = solve_mbll(&wls, &paths, &dod).unwrap();
    assert!((rec.delta_hbo2_molar - true_hbo2).abs() <= 1.0e-12);
    assert!((rec.delta_hbr_molar - true_hbr).abs() <= 1.0e-12);
}

/// Optical density change `-ln(I / I₀)` converts intensity ratios into ΔOD,
/// and short-separation regression strips a scaled scalp nuisance signal from
/// a long-separation fNIRS time series.
#[test]
fn optical_density_and_short_channel_subtraction() {
    let dod = optical_density_change(0.5, 1.0).unwrap();
    assert!((dod - core::f64::consts::LN_2).abs() < 1e-12);
    assert!(matches!(
        optical_density_change(0.0, 1.0),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
    assert!(matches!(
        optical_density_change(1.0, -1.0),
        Err(TurbidError::InvalidCoefficient { .. })
    ));

    // Short channel carries pure scalp oscillation; long channel = 2.5 * scalp + orthogonal brain bump.
    let short = [1.0, -1.0, 1.0, -1.0, 1.0, -1.0];
    let brain = [0.0, 0.0, 1.0, 1.0, 0.0, 0.0];
    let long: Vec<f64> = short
        .iter()
        .zip(brain.iter())
        .map(|(&s, &b)| 2.5 * s + b)
        .collect();

    let res = subtract_short_channel(&long, &short).unwrap();
    assert!((res.scale_factor - 2.5).abs() < 1e-12);
    for (got, expected) in res.cleaned.iter().zip(brain.iter()) {
        assert!((got - expected).abs() < 1e-12);
    }

    // Zero short channel leaves long signal untouched with scale factor 0.
    let zero_res = subtract_short_channel(&long, &[0.0; 6]).unwrap();
    assert_eq!(zero_res.scale_factor, 0.0);
    assert_eq!(zero_res.cleaned, long);

    assert!((subtract_superficial_od(1.5, 0.4, 2.0) - 0.7).abs() < 1e-12);
}

/// Duplicate wavelengths, too few wavelengths, mismatched array lengths, and
/// non-positive pathlengths return descriptive `TurbidError` variants.
#[test]
fn spectroscopy_rejects_singular_and_mismatched_inputs() {
    assert!(matches!(
        solve_mbll(&[760.0, 760.0], &[0.18, 0.18], &[0.1, 0.1]),
        Err(TurbidError::SingularWavelengths)
    ));
    assert!(matches!(
        solve_mbll(
            &[760.0, 760.0, 760.0],
            &[0.18, 0.18, 0.18],
            &[0.1, 0.1, 0.1]
        ),
        Err(TurbidError::SingularWavelengths)
    ));
    assert!(matches!(
        solve_mbll(&[760.0], &[0.18], &[0.1]),
        Err(TurbidError::DimensionMismatch { .. })
    ));
    assert!(matches!(
        solve_mbll(&[760.0, 850.0], &[0.18], &[0.1, 0.2]),
        Err(TurbidError::DimensionMismatch { .. })
    ));
    assert!(matches!(
        solve_mbll(&[760.0, 850.0], &[0.18, 0.18], &[0.1]),
        Err(TurbidError::DimensionMismatch { .. })
    ));
    assert!(matches!(
        solve_mbll(&[760.0, 850.0], &[0.0, 0.18], &[0.1, 0.2]),
        Err(TurbidError::InvalidDistance { .. })
    ));
    assert!(matches!(
        solve_mbll(&[760.0, 850.0], &[0.18, 0.18], &[f64::NAN, 0.2]),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
    assert!(matches!(
        forward_optical_density(&[760.0], &[0.18, 0.18], 1e-6, 0.0),
        Err(TurbidError::DimensionMismatch { .. })
    ));
    assert!(matches!(
        forward_optical_density(&[760.0], &[0.0], 1e-6, 0.0),
        Err(TurbidError::InvalidDistance { .. })
    ));
    assert!(matches!(
        forward_optical_density(&[760.0], &[0.18], f64::NAN, 0.0),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
    assert!(matches!(
        forward_optical_density(&[760.0], &[0.18], 0.0, f64::INFINITY),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
    assert!(matches!(
        subtract_short_channel(&[], &[]),
        Err(TurbidError::DimensionMismatch { .. })
    ));
    assert!(matches!(
        subtract_short_channel(&[1.0, 2.0], &[1.0]),
        Err(TurbidError::DimensionMismatch { .. })
    ));
    assert!(matches!(
        subtract_short_channel(&[f64::NAN], &[1.0]),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
}
