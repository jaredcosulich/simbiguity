//! Acceptance and unit tests for the geometric [`Luminaire`] model and
//! checked-in CC0 LM-63 photometry files.

use std::fs;
use std::path::PathBuf;

use simbiguity_math::float;

use super::{cc0_sample_profiles, Bulb, BulbSpectrum, Fabric, Luminaire, Shade};
use crate::brdf::PI;
use crate::photometry::IesProfile;

fn photometry_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("photometry")
}

/// Acceptance test (`required`, 62.35 ± 0.5°): the house linen drum's direct
/// beam cutoff matches `atan(r / (h/2)) = atan(0.21 / 0.11) = 62.35°`, with a
/// sharp intensity drop across the rim angle.
#[test]
fn drum_cutoff_angle_matches_shade_geometry() {
    let drum = Luminaire::house_linen_drum();
    let cutoff = drum.cutoff_angle_deg();
    assert!(
        (cutoff - 62.35).abs() <= 0.5,
        "expected cutoff 62.35 ± 0.5°, got {cutoff:.3}°"
    );

    let profile = drum.profile();
    let mut best_deg = 0.0;
    let mut best_drop = f64::NEG_INFINITY;
    for deg in 40..=80 {
        let a = f64::from(deg);
        let b = f64::from(deg + 1);
        let drop =
            profile.candela_at(a.to_radians(), 0.0) - profile.candela_at(b.to_radians(), 0.0);
        if drop > best_drop {
            best_drop = drop;
            best_deg = a + 0.5;
        }
    }
    assert!(
        (best_deg - 62.35).abs() <= 0.5,
        "expected steepest IES drop at 62.35 ± 0.5°, got {best_deg:.2}°"
    );
}

/// Acceptance test (`required`, ≤ 1%): integrated spherical flux of every
/// derived luminaire matches `Luminaire::output_lumens` within 1%.
#[test]
fn luminaire_conserves_lumens() {
    let fixtures = [
        Luminaire::house_linen_drum(),
        Luminaire::tapered_linen_pendant(),
        Luminaire::bankers_lamp(),
        Luminaire::bare_a19(),
    ];
    for lum in fixtures {
        let expected = lum.output_lumens();
        let integrated = lum.profile().total_lumens();
        let rel_err = (integrated - expected).abs() / expected.max(1e-9);
        assert!(
            (rel_err - 0.0).abs() <= 0.01,
            "flux mismatch: integrated={integrated:.2} vs expected={expected:.2} (rel={:.3}%)",
            rel_err * 100.0
        );
    }
}

/// Acceptance test (`required`, 122.1 ± 2 cd/m²): the 800 lm house drum shade
/// (`r = 0.21 m`, `h = 0.22 m`, `τ = 0.30`) glows at 122.1 cd/m².
#[test]
fn drum_shade_luminance_matches_hand_value() {
    let drum = Luminaire::house_linen_drum();
    let lum = drum.shade_luminance_cd_m2();
    assert!(
        (lum - 122.1).abs() <= 2.0,
        "expected shade luminance 122.1 ± 2 cd/m², got {lum:.2} cd/m²"
    );
}

/// Acceptance test (`required`, ≤ 0.02): the green cased-glass banker's lamp
/// sends at most 2% of its total luminous flux above horizontal (`θ > 90°`).
#[test]
fn bankers_hood_has_no_uplight() {
    let profile = Luminaire::bankers_lamp().profile();
    let total = profile.total_lumens();
    let n = 180usize;
    let d_theta = (0.5 * PI) / n as f64;
    let mut uplight = 0.0;
    for i in 0..n {
        let theta = 0.5 * PI + (i as f64 + 0.5) * d_theta;
        uplight += profile.candela_at(theta, 0.0) * 2.0 * PI * float::sin(theta) * d_theta;
    }
    let ratio = uplight / total.max(1e-9);
    assert!(
        ratio <= 0.02,
        "banker's hood uplight ratio {ratio:.4} exceeds 0.02"
    );
}

/// Acceptance test (`required`, ≤ 1e-3): exporting every derived luminaire via
/// `IesProfile::to_lm63` and re-parsing via `IesProfile::parse_lm63` agrees to
/// within 1e-3 relative candela error.
#[test]
fn derived_profiles_round_trip_through_lm63() {
    for (filename, orig) in cc0_sample_profiles() {
        let text = orig.to_lm63();
        assert!(text.contains("IESNA:LM-63-2002"));
        assert!(text.contains("[_LICENSE] CC0-1.0"));
        assert!(text.contains("TILT=NONE"));
        let parsed = IesProfile::parse_lm63(&text).expect("round-trip parse_lm63");
        assert_eq!(
            parsed.vertical_angles_deg.len(),
            orig.vertical_angles_deg.len()
        );
        let mut max_rel = 0.0f64;
        for (&a, &b) in orig.candela.iter().zip(parsed.candela.iter()) {
            let denom = a.abs().max(1e-6);
            let rel = (a - b).abs() / denom;
            if rel > max_rel {
                max_rel = rel;
            }
        }
        assert!(
            max_rel <= 1e-3,
            "{filename}: LM-63 round-trip max rel diff {max_rel:.5} > 1e-3"
        );
    }
}

/// Acceptance test (`required`, 0 bytes): every committed CC0 `.ies` file in
/// `crates/simbiguity-render/photometry/` equals the freshly generated
/// `IesProfile::to_lm63()` output byte-for-byte.
#[test]
fn committed_ies_files_match_generator() {
    let dir = photometry_dir();
    for (filename, profile) in cc0_sample_profiles() {
        let expected = profile.to_lm63();
        let path = dir.join(filename);
        let actual = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("missing committed IES file {}: {e}", path.display()));
        let len_diff = actual.len().abs_diff(expected.len());
        let byte_diffs = actual
            .as_bytes()
            .iter()
            .zip(expected.as_bytes().iter())
            .filter(|(a, b)| a != b)
            .count()
            + len_diff;
        assert_eq!(
            byte_diffs, 0,
            "committed {filename} drifted from Luminaire generator by {byte_diffs} byte(s)"
        );
    }
}

/// Regenerates the four CC0 `.ies` files under `crates/simbiguity-render/photometry/`
/// from [`cc0_sample_profiles`]. Run manually with `-- --ignored` whenever the
/// geometric luminaire model changes.
#[test]
#[ignore]
fn regenerate_cc0_ies_files() {
    let dir = photometry_dir();
    fs::create_dir_all(&dir).expect("create photometry dir");
    for (filename, profile) in cc0_sample_profiles() {
        let text = profile.to_lm63();
        fs::write(dir.join(filename), text).expect("write CC0 .ies file");
    }
}

/// `Luminaire` handles LED/candle spectra, opal glass fabric, zero-lumen
/// bulbs, bare-bulb emissive pairs, and clamped non-finite optics cleanly.
#[test]
fn luminaire_emissive_pairs_spectra_and_edge_cases() {
    let led_opal = Luminaire {
        bulb: Bulb {
            lumens: 900.0,
            spectrum: BulbSpectrum::WhiteLed(4000.0),
        },
        shade: Shade::Drum {
            r_top: 0.15,
            r_bottom: 0.15,
            height: 0.20,
            bulb_y: 0.0,
            fabric: Fabric::opal_glass(),
        },
    };
    assert!(led_opal.shade_luminance_cd_m2() > 100.0);
    let (tint, strength) = led_opal.shade_emissive_pair(4.0);
    assert!(tint.iter().all(|&c| (0.0..=1.0).contains(&c)));
    assert!((strength - led_opal.shade_emissive_strength(4.0)).abs() < 1e-6);
    assert!(strength > 0.0);

    let bare = Luminaire::bare_a19();
    assert_eq!(bare.cutoff_angle_deg(), 180.0);
    assert_eq!(bare.shade_luminance_cd_m2(), 0.0);
    assert_eq!(bare.shade_emissive_strength(4.0), 0.0);
    let (btint, bstr) = bare.bulb_emissive_pair(0.03, 4.0);
    assert!(btint[0] >= btint[2]);
    assert!(bstr > 0.0 && bstr <= 64.0);
    assert!((bstr - bare.bulb_emissive_strength(0.03, 4.0)).abs() < 1e-6);
    assert!(bare.bulb_luminance_cd_m2(0.03) > 10_000.0);

    let candle = Luminaire {
        bulb: Bulb {
            lumens: 12.0,
            spectrum: BulbSpectrum::Candle,
        },
        shade: Shade::Bare,
    };
    let ctint = candle.bulb_emissive_tint();
    assert!(ctint[0] > ctint[2]);

    let zero = Luminaire {
        bulb: Bulb {
            lumens: 0.0,
            spectrum: BulbSpectrum::Incandescent(2700.0),
        },
        shade: Shade::Drum {
            r_top: 0.2,
            r_bottom: 0.2,
            height: 0.2,
            bulb_y: 0.0,
            fabric: Fabric {
                transmittance: f64::NAN,
                reflectance: f64::INFINITY,
                tint_bands: simbiguity_colour::Bands([1.0; 8]),
            },
        },
    };
    assert_eq!(zero.output_lumens(), 0.0);
    assert_eq!(zero.shade_luminance_cd_m2(), 0.0);
    assert_eq!(zero.profile().total_lumens(), 0.0);
}
