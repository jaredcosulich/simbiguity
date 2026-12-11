use super::*;
use crate::presets::wax_candle;
use alloc::format;

/// `OpticalMedium` validates coefficients, anisotropy strictly in (-1, 1), and
/// refractive index >= 1, and computes derived transport quantities accurately.
#[test]
fn optical_medium_validation_and_derived_properties() {
    let med = OpticalMedium::from_per_mm(0.01, 10.0, 0.9, 1.4).unwrap();
    assert!((med.mu_s_prime() - 1000.0).abs() < 1e-9);
    assert!((med.mu_t() - 10_010.0).abs() < 1e-9);
    assert!((med.mu_t_prime() - 1010.0).abs() < 1e-9);
    assert!((med.albedo() - 10_000.0 / 10_010.0).abs() < 1e-12);
    assert!((med.reduced_albedo() - 1000.0 / 1010.0).abs() < 1e-12);
    assert!((med.transport_mean_free_path() - 1.0 / 1010.0).abs() < 1e-12);
    assert!((med.diffusion_coefficient() - 1.0 / (3.0 * 1010.0)).abs() < 1e-12);

    let vac = OpticalMedium::new(0.0, 0.0, 0.0, 1.0).unwrap();
    assert_eq!(vac.albedo(), 0.0);
    assert_eq!(vac.reduced_albedo(), 0.0);
    assert!(vac.penetration_depth().is_infinite());
    assert!(vac.transport_mean_free_path().is_infinite());
    assert!(vac.diffusion_coefficient().is_infinite());

    assert!(matches!(
        OpticalMedium::new(-1.0, 10.0, 0.0, 1.0),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
    assert!(matches!(
        OpticalMedium::new(1.0, -10.0, 0.0, 1.0),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
    assert!(matches!(
        OpticalMedium::from_reduced(1.0, -5.0, 0.0, 1.0),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
    assert!(matches!(
        OpticalMedium::new(1.0, 10.0, 1.0, 1.0),
        Err(TurbidError::InvalidAnisotropy { .. })
    ));
    assert!(matches!(
        OpticalMedium::from_reduced(1.0, 10.0, -1.0, 1.0),
        Err(TurbidError::InvalidAnisotropy { .. })
    ));
    assert!(matches!(
        OpticalMedium::new(1.0, 10.0, 0.5, 0.9),
        Err(TurbidError::InvalidRefractiveIndex { .. })
    ));
}

/// `LayeredSlab` validates layer thicknesses and ambient indices, computes
/// cumulative depth bounds, and builds the four-layer adult head model.
#[test]
fn layered_slab_validation_bounds_and_presets() {
    let med = OpticalMedium::from_reduced_per_mm(0.01, 1.0, 0.85, 1.4).unwrap();
    assert!(matches!(
        Layer::new("bad", 0.0, med),
        Err(TurbidError::InvalidDistance { .. })
    ));
    assert!(matches!(
        LayeredSlab::new(0.5, 1.0, vec![Layer::new("a", 0.01, med).unwrap()]),
        Err(TurbidError::InvalidRefractiveIndex { .. })
    ));
    assert!(matches!(
        LayeredSlab::new(1.0, 0.5, vec![Layer::new("a", 0.01, med).unwrap()]),
        Err(TurbidError::InvalidRefractiveIndex { .. })
    ));
    assert!(matches!(
        LayeredSlab::new(1.0, 1.0, vec![]),
        Err(TurbidError::EmptyLayers)
    ));
    assert!(matches!(
        LayeredSlab::new(
            1.0,
            1.0,
            vec![
                Layer::new("inf_top", f64::INFINITY, med).unwrap(),
                Layer::new("bottom", 0.01, med).unwrap(),
            ]
        ),
        Err(TurbidError::InvalidDistance { .. })
    ));
    assert!(matches!(
        LayeredSlab::finite_slab("bad", f64::INFINITY, med),
        Err(TurbidError::InvalidDistance { .. })
    ));

    let head = LayeredSlab::adult_head_fnirs(800.0, 6.0, -3.0, 0.0, 0.0).unwrap();
    assert_eq!(head.layers.len(), 4);
    let bounds = head.layer_bounds();
    assert!((bounds[0].0 - 0.0).abs() < 1e-12 && (bounds[0].1 - 0.005).abs() < 1e-12);
    assert!((bounds[1].1 - 0.012).abs() < 1e-12);
    assert!((bounds[2].1 - 0.014).abs() < 1e-12);
    assert!(bounds[3].1.is_infinite());

    let wax = wax_candle();
    let mfp = wax.diffuse_mean_free_paths();
    assert!(
        mfp[0] > mfp[1] && mfp[1] > mfp[2],
        "wax penetrates deepest in red"
    );

    assert!(matches!(
        finger_tissue_at(660.0, 1.5, 0.03),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
    assert!(matches!(
        finger_tissue_at(660.0, 0.95, -0.01),
        Err(TurbidError::InvalidCoefficient { .. })
    ));
}

/// Every `TurbidError` variant formats a clear, learner-readable diagnostic message.
#[test]
fn turbid_error_display_covers_all_variants() {
    let variants = [
        TurbidError::InvalidCoefficient {
            name: "mu_a",
            value: -1.0,
        },
        TurbidError::InvalidAnisotropy { g: 1.0 },
        TurbidError::InvalidRefractiveIndex { n: 0.5 },
        TurbidError::InvalidDistance {
            name: "rho_m",
            value: 0.0,
        },
        TurbidError::EmptyLayers,
        TurbidError::WavelengthOutOfRange {
            wavelength_nm: 300.0,
            min_nm: 450.0,
            max_nm: 950.0,
        },
        TurbidError::DimensionMismatch {
            expected: 2,
            got: 1,
        },
        TurbidError::SingularWavelengths,
        TurbidError::InvalidSimulationConfig {
            reason: "photons must be > 0",
        },
    ];
    for err in &variants {
        let s = format!("{err}");
        assert!(!s.is_empty());
    }
}
