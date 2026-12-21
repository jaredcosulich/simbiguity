//! Status-page validation row adapter for the four rendering ground-truth
//! benchmarks (`cornell-box`, `cornell-box-rgbe`, `colorchecker-A`,
//! `colorchecker-D65`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::realism_demos::parse_floors;
use crate::realism_ground_truth::evaluate_ground_truth_target;
use crate::report::ValidationReport;
use repo_rules::validation_store::ValidationReference;

struct GroundTruthSpec {
    slug: &'static str,
    title: &'static str,
    quantity: &'static str,
    dataset: &'static str,
    default_floor: f64,
    ref_title: &'static str,
    ref_year: u16,
    ref_url: &'static str,
    proves: &'static str,
    note: &'static str,
}

const SPECS: &[GroundTruthSpec] = &[
    GroundTruthSpec {
        slug: "cornell-box",
        title: "Cornell Box (8-band vs 4 nm published spectra)",
        quantity: "mean CIEDE2000 colour error across primary walls",
        dataset: "crates/simbiguity-reference/src/ground_truth/cornell_data.rs",
        default_floor: 2.50,
        ref_title: "Cornell Program of Computer Graphics, Cornell Box Measurement Data",
        ref_year: 1998,
        ref_url: "https://www.graphics.cornell.edu/online/box/data.html",
        proves: "ground_truth::cornell_box::tests::cornell_box_8band_matches_4nm_reference",
        note: "8-band spectral path tracer compared against 4 nm Cornell reflectance and luminaire spectra.",
    },
    GroundTruthSpec {
        slug: "cornell-box-rgbe",
        title: "Cornell Box (direct vs published box.rgbe)",
        quantity: "mean CIEDE2000 colour error vs published HDR photograph",
        dataset: "crates/simbiguity-reference/src/ground_truth/cornell_data.rs",
        default_floor: 8.50,
        ref_title: "Cornell Program of Computer Graphics, Cornell Box box.rgbe Radiance Photograph",
        ref_year: 1998,
        ref_url: "https://www.graphics.cornell.edu/online/box/data.html",
        proves: "ground_truth::cornell_box::tests::cornell_box_matches_published_rgbe",
        note: "Direct perceptual comparison across all five walls against the calibrated Cornell HDR measurement.",
    },
    GroundTruthSpec {
        slug: "colorchecker-A",
        title: "Macbeth ColorChecker Classic (CIE Illuminant A)",
        quantity: "mean 24-patch CIEDE2000 colour error",
        dataset: "crates/simbiguity-reference/src/ground_truth/colorchecker_data.rs",
        default_floor: 1.50,
        ref_title: "Ohta, The basis of color reproduction engineering (ColorChecker 24-patch spectra / ISO 17321-1)",
        ref_year: 1997,
        ref_url: "https://doi.org/10.1002/(SICI)1520-6378(199702)22:1<47::AID-COL7>3.0.CO;2-1",
        proves: "ground_truth::colorchecker::tests::colorchecker_cie_a_spectral_beats_srgb",
        note: "8-band spectral path tracer evaluated under tungsten CIE Illuminant A against 24 published patch reflectances.",
    },
    GroundTruthSpec {
        slug: "colorchecker-D65",
        title: "Macbeth ColorChecker Classic (CIE Illuminant D65)",
        quantity: "mean 24-patch CIEDE2000 colour error",
        dataset: "crates/simbiguity-reference/src/ground_truth/colorchecker_data.rs",
        default_floor: 1.50,
        ref_title: "Ohta, The basis of color reproduction engineering (ColorChecker 24-patch spectra / ISO 17321-1)",
        ref_year: 1997,
        ref_url: "https://doi.org/10.1002/(SICI)1520-6378(199702)22:1<47::AID-COL7>3.0.CO;2-1",
        proves: "ground_truth::colorchecker::tests::colorchecker_d65_spectral_accuracy",
        note: "8-band spectral path tracer evaluated under daylight CIE Illuminant D65 against 24 published patch reflectances.",
    },
];

/// Builds a [`ValidationReport`] row from a ground-truth spec, measured ΔE₀₀,
/// and floor ceiling.
fn build_row(spec: &GroundTruthSpec, measured: f64, tolerance: f64) -> ValidationReport {
    let within_tolerance = measured <= tolerance;
    ValidationReport {
        id: spec.slug.to_string(),
        krate: "simbiguity-reference".to_string(),
        title: spec.title.to_string(),
        quantity: spec.quantity.to_string(),
        unit: "ΔE₀₀".to_string(),
        published: Some(0.0),
        dataset: Some(spec.dataset.to_string()),
        measured,
        error: measured,
        metric: "deltaE".to_string(),
        tolerance,
        level: "required".to_string(),
        kind: "observation".to_string(),
        status: if within_tolerance { "passed" } else { "failed" },
        within_tolerance,
        references: vec![ValidationReference {
            title: spec.ref_title.to_string(),
            year: spec.ref_year,
            url: spec.ref_url.to_string(),
        }],
        proves: spec.proves.to_string(),
        note: Some(spec.note.to_string()),
        curve: Vec::new(),
    }
}

/// Evaluates the four rendering ground-truth benchmarks against the `deltaE`
/// floors in `site/realism-floor.txt` and formats them as [`ValidationReport`]
/// rows for the status page's "Checked against the real world" section.
pub fn ground_truth_validation_reports(root: &Path) -> Result<Vec<ValidationReport>, String> {
    let floor_path = root.join("site/realism-floor.txt");
    let floors = match fs::read_to_string(&floor_path) {
        Ok(text) => parse_floors(&text)?,
        Err(_) => BTreeMap::new(),
    };

    let mut out = Vec::with_capacity(SPECS.len());
    for spec in SPECS {
        let measured = evaluate_ground_truth_target(spec.slug)
            .ok_or_else(|| format!("missing ground-truth evaluator for `{}`", spec.slug))?;
        let tolerance = floors
            .get(spec.slug)
            .and_then(|f| f.max_delta_e)
            .unwrap_or(spec.default_floor);
        out.push(build_row(spec, measured, tolerance));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `build_row` sets status to `"passed"` when measured ΔE₀₀ is within the
    /// floor ceiling and `"failed"` when it exceeds it, preserving reference
    /// metadata and published target `0.0`.
    #[test]
    fn build_row_maps_pass_and_fail_against_tolerance() {
        let pass = build_row(&SPECS[2], 0.9, 1.5);
        assert_eq!(pass.id, "colorchecker-A");
        assert_eq!(pass.krate, "simbiguity-reference");
        assert_eq!(pass.published, Some(0.0));
        assert_eq!(pass.status, "passed");
        assert!(pass.within_tolerance);

        let fail = build_row(&SPECS[2], 1.8, 1.5);
        assert_eq!(fail.status, "failed");
        assert!(!fail.within_tolerance);
    }

    /// `ground_truth_validation_reports` emits all four rendering ground-truth
    /// rows using the workspace `site/realism-floor.txt` tolerances.
    #[test]
    #[ignore = "xtask_perf"]
    fn ground_truth_validation_reports_returns_all_four_benchmarks() {
        let _heavy = crate::test_support::shared_heavy_cpu();
        let root = crate::paths::repo_root();
        let rows = ground_truth_validation_reports(&root).expect("ground truth rows");
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "cornell-box",
                "cornell-box-rgbe",
                "colorchecker-A",
                "colorchecker-D65"
            ]
        );
        for row in &rows {
            assert_eq!(row.metric, "deltaE");
            assert_eq!(row.published, Some(0.0));
            assert!(row.measured.is_finite() && row.measured >= 0.0);
            assert!(row.within_tolerance, "{} exceeded floor", row.id);
        }
    }

    /// `ground_truth_validation_reports` fails fast when `site/realism-floor.txt`
    /// contains malformed entries.
    #[test]
    fn ground_truth_validation_reports_rejects_malformed_floor_file() {
        let root =
            std::env::temp_dir().join(format!("simbiguity-gt-val-fast-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let site_dir = root.join("site");
        fs::create_dir_all(&site_dir).expect("create temp site dir");
        fs::write(
            site_dir.join("realism-floor.txt"),
            "cornell-box bogus_metric 0.1\n",
        )
        .expect("write bad floor");
        assert!(ground_truth_validation_reports(&root).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
