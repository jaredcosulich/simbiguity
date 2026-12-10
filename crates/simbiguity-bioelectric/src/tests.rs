//! Acceptance and unit tests for `simbiguity-bioelectric`.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;
use simbiguity_math::{float, DenseMatrix, Vec3};

use crate::{
    apply_reference, deg_to_rad, einthoven_residual, fibonacci_cap, infinite_medium_potential,
    montage_10_20, montage_10_20_with_ears, montage_32, rad_to_deg, sarvas_field,
    sarvas_radial_field, BioelectricError, ConcentricSpheres, CurrentDipole, EcgLeads,
    HomogeneousSphere, LeadField, LeadSwap, Reference, Shell, Torso, VolumeConductor,
    BRAIN_CONDUCTIVITY, DEFAULT_HEAD_RADIUS, TYPICAL_HEART_DIPOLE_MOMENT,
};

/// Verifies 10 nA·m current dipole in 0.33 S/m tissue gives 0.4921 µV (±0.1%) at 7 cm along axis.
#[test]
fn dipole_in_infinite_medium() {
    // 10 nA·m current dipole in 0.33 S/m tissue, observed 7 cm along its axis.
    // Expected: V = 10e-9 / (4π * 0.33 * 0.07²) ≈ 0.4921 µV (±0.1%).
    let dipole = CurrentDipole::new(Vec3::ZERO, Vec3::new(0.0, 10e-9, 0.0));
    let sensor = Vec3::new(0.0, 0.07, 0.0);
    let v_uv = infinite_medium_potential(&dipole, sensor, BRAIN_CONDUCTIVITY).unwrap() * 1e6;
    let expected = 0.4921;
    let rel_err = float::abs(v_uv - expected) / expected;
    assert!(
        rel_err < 1e-3,
        "expected {expected} µV (±0.1%), got {v_uv:.6} µV (rel_err={rel_err:.6})"
    );
}

/// Verifies a central dipole in an insulating sphere yields exactly 3× the infinite-medium surface potential.
#[test]
fn central_dipole_surface_is_three_times_infinite() {
    // Enclosing a central dipole in an insulating sphere multiplies surface
    // potential by exactly 3 relative to an infinite medium of the same σ.
    let sphere = HomogeneousSphere::default_head();
    let dipole = CurrentDipole::new(Vec3::ZERO, Vec3::new(10e-9, 0.0, 0.0));
    let sensor = Vec3::new(sphere.radius, 0.0, 0.0);

    let v_inf = infinite_medium_potential(&dipole, sensor, sphere.conductivity).unwrap();
    let v_sph = sphere.surface_potential(&dipole, sensor).unwrap();
    let ratio = v_sph / v_inf;
    assert!(
        float::abs(ratio - 3.0) < 1e-9,
        "expected sphere/infinite ratio 3.0 (±1e-9), got {ratio:.12}"
    );
}

/// Verifies four equal-conductivity concentric shells agree with the closed-form homogeneous sphere within 1e-6.
#[test]
fn equal_shells_match_one_sphere() {
    // Four concentric shells all sharing the same conductivity must agree with
    // the closed-form homogeneous sphere within ±1e-6 relative error.
    let sigma = BRAIN_CONDUCTIVITY;
    let sphere = HomogeneousSphere::new(DEFAULT_HEAD_RADIUS, sigma).unwrap();
    let uniform_shells = ConcentricSpheres::new(vec![
        Shell::new(0.079, sigma),
        Shell::new(0.081, sigma),
        Shell::new(0.086, sigma),
        Shell::new(DEFAULT_HEAD_RADIUS, sigma),
    ])
    .unwrap();

    let dipole = CurrentDipole::new(Vec3::new(0.025, 0.045, 0.015), Vec3::new(6e-9, -3e-9, 7e-9));
    let electrodes = montage_10_20(DEFAULT_HEAD_RADIUS).unwrap();
    let sensors: Vec<Vec3> = electrodes.iter().map(|e| e.position).collect();

    let v_shells = uniform_shells
        .surface_potentials(&dipole, &sensors)
        .unwrap();
    let v_sphere: Vec<f64> = sensors
        .iter()
        .map(|&s| sphere.surface_potential(&dipole, s).unwrap())
        .collect();

    let max_ref = v_sphere
        .iter()
        .map(|&v| float::abs(v))
        .fold(0.0_f64, f64::max);
    assert!(max_ref > 0.0);

    for (i, (&vs, &vh)) in v_shells.iter().zip(v_sphere.iter()).enumerate() {
        let rel = float::abs(vs - vh) / max_ref;
        assert!(
            rel < 1e-6,
            "electrode {i}: shell={vs:.9e}, sphere={vh:.9e}, rel_err={rel:.3e}"
        );
    }
}

/// Verifies Sarvas (1987) predicts zero external magnetic field for a purely radial dipole.
#[test]
fn radial_dipole_is_invisible_to_meg() {
    // Sarvas (1987): a purely radial dipole produces zero external magnetic field.
    let head_r = DEFAULT_HEAD_RADIUS;
    let pos = Vec3::new(0.03, 0.05, 0.02);
    let r_hat = pos.normalize().unwrap();
    let t_hat = r_hat.cross(Vec3::Y).normalize().unwrap();

    let radial = CurrentDipole::new(pos, r_hat * 10e-9);
    let tangential = CurrentDipole::new(pos, t_hat * 10e-9);
    let sensors = montage_32(head_r + 0.025).unwrap();

    let mut max_rad = 0.0_f64;
    let mut max_tan = 0.0_f64;
    for &s in &sensors {
        max_rad = max_rad.max(sarvas_field(&radial, s, head_r).unwrap().length());
        max_tan = max_tan.max(sarvas_field(&tangential, s, head_r).unwrap().length());
    }
    assert!(
        max_tan > 1e-14,
        "tangential MEG field should be non-trivial"
    );
    assert!(
        max_rad / max_tan <= 1e-12,
        "radial/tangential MEG ratio was {:.3e}",
        max_rad / max_tan
    );
}

/// Verifies Sarvas (1987) predicts zero external magnetic field for any dipole at the sphere centre.
#[test]
fn central_dipole_is_invisible_to_meg() {
    // Sarvas (1987): any dipole at the sphere centre produces zero external B(r).
    let head_r = DEFAULT_HEAD_RADIUS;
    let sensors = montage_32(head_r + 0.025).unwrap();
    let ref_dipole = CurrentDipole::new(Vec3::new(0.0, 0.06, 0.0), Vec3::new(10e-9, 0.0, 0.0));
    let ref_peak = sensors
        .iter()
        .map(|&s| sarvas_field(&ref_dipole, s, head_r).unwrap().length())
        .fold(0.0_f64, f64::max);

    for axis in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::new(1.0, 2.0, -3.0)] {
        let center = CurrentDipole::new(Vec3::ZERO, axis.normalize().unwrap() * 10e-9);
        for &s in &sensors {
            let b = sarvas_field(&center, s, head_r).unwrap().length();
            assert!(
                b / ref_peak <= 1e-12,
                "central dipole produced non-zero MEG field {b:.3e}"
            );
        }
    }
}

/// Verifies Einthoven's law (I + III - II = 0) and Goldberger zero-sum hold across all axes and limb swaps.
#[test]
fn einthoven_law() {
    // I + III - II = 0 (±1e-12) for every heart electrical axis and even under limb swaps.
    let torso = Torso::standard();
    for deg in (-180..=180).step_by(15) {
        let axis = deg_to_rad(deg as f64);
        for swap in [
            LeadSwap::None,
            LeadSwap::LaRa,
            LeadSwap::RaLl,
            LeadSwap::LaLl,
        ] {
            let leads = torso
                .leads_for_axis(axis, TYPICAL_HEART_DIPOLE_MOMENT, swap)
                .unwrap();
            let expected = 0.0;
            let res = leads.einthoven_residual();
            assert!(
                float::abs(res - expected) <= 1e-12,
                "axis={deg}°, swap={swap:?}: expected {expected}, got residual={res:.3e}"
            );
            // Goldberger augmented leads also sum to zero.
            assert!(float::abs((leads.avr + leads.avl + leads.avf) - expected) <= 1e-12);
        }
    }
}

/// Verifies swapping LA and RA electrodes inverts Lead I by exactly -1 and swaps Leads II and III.
#[test]
fn arm_swap_inverts_lead_one() {
    // Swapping LA and RA inverts Lead I by exactly -1 and swaps Leads II & III.
    let torso = Torso::standard();
    let axis = deg_to_rad(60.0);
    let normal = torso
        .leads_for_axis(axis, TYPICAL_HEART_DIPOLE_MOMENT, LeadSwap::None)
        .unwrap();
    let swapped = torso
        .leads_for_axis(axis, TYPICAL_HEART_DIPOLE_MOMENT, LeadSwap::LaRa)
        .unwrap();

    let ratio = swapped.lead_i / normal.lead_i;
    assert!(
        float::abs(ratio + 1.0) <= 1e-14,
        "expected Lead I ratio -1.0, got {ratio:.16}"
    );
    assert!(float::abs(swapped.lead_ii - normal.lead_iii) <= 1e-15);
    assert!(float::abs(swapped.lead_iii - normal.lead_ii) <= 1e-15);
    assert!(float::abs(rad_to_deg(normal.estimated_axis_radians()) - 60.0) < 1e-6);
}

/// Verifies a unit-norm Helmholtz null-space source produces sensor readings <= 1e-9 across 32 electrodes.
#[test]
fn null_space_source_is_silent() {
    // On a 32-electrode spherical cap with 18 interior sites (54 unknowns),
    // a unit-norm null-space source produces sensor readings <= 1e-9.
    let head_r = DEFAULT_HEAD_RADIUS;
    let sensors = montage_32(head_r).unwrap();
    let sources = fibonacci_cap(head_r * 0.80, 18, 100.0 * (PI / 180.0)).unwrap();
    let conductor = VolumeConductor::Sphere(HomogeneousSphere::default_head());
    let lf = LeadField::build_eeg(&conductor, &sensors, &sources, Reference::Average).unwrap();

    let q_null = lf.null_space_source(None).unwrap();
    let norm = float::sqrt(q_null.iter().map(|x| x * x).sum::<f64>());
    assert!(
        float::abs(norm - 1.0) < 1e-12,
        "null source must be unit norm"
    );

    let readings = lf.forward(&q_null).unwrap();
    let max_reading = readings
        .iter()
        .map(|&v| float::abs(v))
        .fold(0.0_f64, f64::max);
    assert!(
        max_reading <= 1e-9,
        "silent source produced max reading {max_reading:.3e}"
    );
}

/// Verifies minimum-norm inverse localises a shallow tangential dipole within 10 mm without noise.
#[test]
fn min_norm_finds_a_shallow_source() {
    // Minimum-norm estimation localises a single shallow tangential dipole
    // within 10 mm on a noise-free 32-electrode spherical cap.
    let head_r = DEFAULT_HEAD_RADIUS;
    let sensors = montage_32(head_r).unwrap();
    let sources = fibonacci_cap(head_r * 0.80, 18, 100.0 * (PI / 180.0)).unwrap();
    let conductor = VolumeConductor::Sphere(HomogeneousSphere::default_head());
    let lf = LeadField::build_eeg(&conductor, &sensors, &sources, Reference::Average).unwrap();

    let true_idx = 3;
    let true_pos = sources[true_idx];
    let r_hat = true_pos.normalize().unwrap();
    let tang = r_hat.cross(Vec3::Y).normalize().unwrap();
    let mut q_true = vec![0.0; 3 * sources.len()];
    q_true[3 * true_idx] = tang.x * 10e-9;
    q_true[3 * true_idx + 1] = tang.y * 10e-9;
    q_true[3 * true_idx + 2] = tang.z * 10e-9;

    let v = lf.forward(&q_true).unwrap();
    let mut trace = 0.0;
    for r in 0..lf.sensor_count() {
        for &val in lf.matrix().row(r) {
            trace += val * val;
        }
    }
    let lambda = 1e-6 * (trace / lf.sensor_count() as f64);
    let q_hat = lf.minimum_norm(&v, lambda).unwrap();
    let peak = lf.peak_source_position(&q_hat).unwrap();
    let err_mm = peak.distance(true_pos) * 1e3;
    assert!(
        err_mm <= 10.0,
        "expected MNE localisation error <= 10 mm, got {err_mm:.2} mm"
    );
}

/// Verifies the low-conductivity skull in the 4-shell head attenuates peak scalp potential versus a homogeneous sphere.
#[test]
fn four_shell_skull_attenuates_scalp_potential() {
    // The low-conductivity skull (~1/80 of brain) attenuates scalp potentials
    // compared to a homogeneous brain-conductivity sphere.
    let sphere = HomogeneousSphere::default_head();
    let shells = ConcentricSpheres::four_shell_head()
        .with_tolerance(1e-11)
        .unwrap()
        .with_max_terms(180);
    assert!(shells.inner_radius() < shells.outer_radius());
    assert!(float::abs(shells.outer_radius() - DEFAULT_HEAD_RADIUS) < 1e-12);
    let dipole = CurrentDipole::new(Vec3::new(0.0, 0.06, 0.0), Vec3::new(10e-9, 0.0, 0.0));
    let sensors = montage_32(DEFAULT_HEAD_RADIUS).unwrap();

    let v_sph = VolumeConductor::Sphere(sphere)
        .potentials(&dipole, &sensors)
        .unwrap();
    let v_sh = shells.surface_potentials(&dipole, &sensors).unwrap();
    let peak_sph = v_sph.iter().map(|&v| float::abs(v)).fold(0.0_f64, f64::max);
    let peak_sh = v_sh.iter().map(|&v| float::abs(v)).fold(0.0_f64, f64::max);
    assert!(
        peak_sh < peak_sph * 0.85,
        "expected skull attenuation: 4-shell peak {peak_sh:.3e} vs sphere {peak_sph:.3e}"
    );
}

/// Verifies mislabelling Leads II and III breaks Einthoven's law while synthesized P-QRS-T cycles obey it at every sample.
#[test]
fn mislabeled_ecg_breaks_einthoven_law_and_pqrst_cycle_holds() {
    let torso = Torso::standard();
    let axis = deg_to_rad(60.0);
    let normal = torso
        .leads_for_axis(axis, TYPICAL_HEART_DIPOLE_MOMENT, LeadSwap::None)
        .unwrap();
    let mislabeled = normal.with_mislabeled_ii_iii();
    assert!(
        float::abs(einthoven_residual(
            mislabeled.lead_i,
            mislabeled.lead_ii,
            mislabeled.lead_iii
        )) > 1e-4,
        "swapping printed II and III labels at 60 deg must violate Einthoven's law"
    );

    let cycle = torso
        .synth_pqrst_cycle(axis, TYPICAL_HEART_DIPOLE_MOMENT, LeadSwap::None, 64)
        .unwrap();
    assert_eq!(cycle.len(), 64);
    for sample in &cycle {
        assert!(float::abs(sample.einthoven_residual()) < 1e-12);
    }

    let custom = EcgLeads::from_limb_potentials(-0.1, 0.3, 0.7);
    assert!(float::abs(custom.einthoven_residual()) < 1e-15);
}

/// Verifies EEG reference transforms, depth-weighted MNE, and MEG radial lead-field consistency with Sarvas.
#[test]
fn eeg_references_and_weighted_mne_and_meg_leadfield() {
    let raw = [1.0, 3.0, 5.0, 7.0];
    assert_eq!(apply_reference(&raw, Reference::Infinity).unwrap(), raw);
    assert_eq!(
        apply_reference(&raw, Reference::Single(1)).unwrap(),
        [-2.0, 0.0, 2.0, 4.0]
    );
    assert_eq!(
        apply_reference(&raw, Reference::LinkedEars(0, 3)).unwrap(),
        [-3.0, -1.0, 1.0, 3.0]
    );
    let avg = apply_reference(&raw, Reference::Average).unwrap();
    assert!(float::abs(avg.iter().sum::<f64>()) < 1e-12);
    assert!(matches!(
        apply_reference(&raw, Reference::Single(9)),
        Err(BioelectricError::InvalidReference { .. })
    ));

    // Depth-weighted MNE and MEG radial lead field consistency.
    let head_r = DEFAULT_HEAD_RADIUS;
    let sensors = montage_32(head_r + 0.025).unwrap();
    let sources = vec![Vec3::new(0.0, 0.06, 0.0), Vec3::new(0.03, 0.03, 0.0)];
    let meg_lf = LeadField::build_meg_radial(head_r, &sensors, &sources).unwrap();
    assert_eq!(meg_lf.sensor_count(), 32);
    assert_eq!(meg_lf.source_count(), 2);
    assert_eq!(meg_lf.source_positions(), sources.as_slice());

    // Purely radial dipole at source 0 produces zero MEG forward reading.
    let q_rad = [0.0, 10e-9, 0.0, 0.0, 0.0, 0.0];
    let b_rad = meg_lf.forward(&q_rad).unwrap();
    assert!(b_rad.iter().all(|&b| float::abs(b) < 1e-25));

    // Tangential dipole at source 0 matches direct sarvas_radial_field.
    let q_tan = [10e-9, 0.0, 0.0, 0.0, 0.0, 0.0];
    let b_tan = meg_lf.forward(&q_tan).unwrap();
    let direct = sarvas_radial_field(
        &CurrentDipole::new(sources[0], Vec3::new(10e-9, 0.0, 0.0)),
        sensors[0],
        head_r,
    )
    .unwrap();
    assert!(float::abs(b_tan[0] - direct) < 1e-25);

    let q_wmne = meg_lf.weighted_minimum_norm(&b_tan, 1e-20, 0.6).unwrap();
    assert_eq!(q_wmne.len(), 6);
}

/// Verifies 10-20 electrode montages and BioelectricError rejection of invalid radii, conductivities, and full-rank null spaces.
#[test]
fn montages_and_error_validation() {
    let m19 = montage_10_20(DEFAULT_HEAD_RADIUS).unwrap();
    assert_eq!(m19.len(), 19);
    let m21 = montage_10_20_with_ears(DEFAULT_HEAD_RADIUS).unwrap();
    assert_eq!(m21.len(), 21);
    assert_eq!(m21[19].name, "A1");
    assert_eq!(m21[20].name, "A2");

    // Error paths
    assert!(matches!(
        HomogeneousSphere::new(-0.1, 0.33),
        Err(BioelectricError::InvalidShellRadii)
    ));
    assert!(matches!(
        HomogeneousSphere::new(0.09, 0.0),
        Err(BioelectricError::NonPositiveConductivity { .. })
    ));
    assert!(matches!(
        ConcentricSpheres::new(vec![Shell::new(0.08, 0.33), Shell::new(0.07, 0.33)]),
        Err(BioelectricError::InvalidShellRadii)
    ));
    let sphere = HomogeneousSphere::default_head();
    let outside = CurrentDipole::new(Vec3::new(0.2, 0.0, 0.0), Vec3::X);
    assert!(matches!(
        sphere.surface_potential(&outside, Vec3::new(DEFAULT_HEAD_RADIUS, 0.0, 0.0)),
        Err(BioelectricError::SourceOutsideConductor { .. })
    ));
    let inside_dipole = CurrentDipole::new(Vec3::ZERO, Vec3::X);
    assert!(matches!(
        sphere.surface_potential(&inside_dipole, Vec3::new(0.01, 0.0, 0.0)),
        Err(BioelectricError::SensorInsideConductor { .. })
    ));
    assert!(matches!(
        infinite_medium_potential(&inside_dipole, Vec3::ZERO, BRAIN_CONDUCTIVITY),
        Err(BioelectricError::SingularObservation)
    ));
    assert!(matches!(
        infinite_medium_potential(
            &CurrentDipole::new(Vec3::new(f64::NAN, 0.0, 0.0), Vec3::X),
            Vec3::Y,
            0.33
        ),
        Err(BioelectricError::NonFiniteInput)
    ));

    // Full-rank square lead field has no null space.
    let mut id = DenseMatrix::zeros(3, 3);
    id[(0, 0)] = 1.0;
    id[(1, 1)] = 1.0;
    id[(2, 2)] = 1.0;
    let full = LeadField::from_matrix(id, vec![Vec3::ZERO], Reference::Infinity).unwrap();
    assert!(matches!(
        full.null_space_source(None),
        Err(BioelectricError::NoNullSpace)
    ));
}

/// Verifies CurrentDipole radial/tangential decomposition and Torso geometry helpers.
#[test]
fn dipole_decomposition_and_torso_geometry_helpers() {
    let pos = Vec3::new(0.0, 0.05, 0.0);
    let dipole = CurrentDipole::new(pos, Vec3::new(6e-9, 8e-9, 0.0));
    assert!(float::abs(dipole.moment_magnitude() - 10e-9) < 1e-18);
    assert!(float::abs(dipole.radial_component() - 8e-9) < 1e-18);
    let tang = dipole.tangential_component();
    assert!(float::abs(tang.x - 6e-9) < 1e-18);
    assert!(float::abs(tang.y) < 1e-18);

    let shifted = Torso::standard()
        .with_heart_position(Vec3::new(0.01, 0.01, 0.0))
        .unwrap();
    let [ra, la, ll] = shifted.limb_electrodes();
    assert!(float::abs(ra.distance(la) - la.distance(ll)) < 1e-12);
    let hd = shifted.dipole_from_axis(deg_to_rad(60.0), TYPICAL_HEART_DIPOLE_MOMENT);
    assert_eq!(hd.position, Vec3::new(0.01, 0.01, 0.0));
    assert!(float::abs(hd.moment_magnitude() - TYPICAL_HEART_DIPOLE_MOMENT) < 1e-18);
    assert!(matches!(
        Torso::standard().with_heart_position(Vec3::new(1.0, 0.0, 0.0)),
        Err(BioelectricError::SourceOutsideConductor { .. })
    ));
}
