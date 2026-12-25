//! Status-page validation row adapter for the rendering ground-truth
//! benchmarks:
//! - Cornell box (`cornell-box`, `cornell-box-rgbe`),
//! - Macbeth ColorChecker Classic under CIE A, D65 (Ohta 1997), and D50
//!   against X-Rite's post-November 2014 second-instrument specification
//!   (`colorchecker-D50-xrite2014` + `ohta-vs-xrite-2014-spread` context),
//! - Four EPFL RGL measured-gloss isotropic BRDF benchmarks
//!   (`measured-brdf-*`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use simbiguity_reference::ohta_vs_xrite_2014_spread;

use crate::realism_demos::parse_floors;
use crate::realism_ground_truth::{evaluate_ground_truth_target, evaluate_measured_brdf_target};
use crate::report::ValidationReport;
use repo_rules::validation_store::ValidationReference;

/// Archived Internet Archive snapshot `20240128054929` of Cornell's box page
/// (the original `graphics.cornell.edu/online/box/*` now 302-redirects away).
pub const CORNELL_ARCHIVE_URL: &str =
    "https://web.archive.org/web/20240128054929/https://www.graphics.cornell.edu/online/box/data.html";

/// X-Rite post-November 2014 ColorChecker Classic specification page.
pub const XRITE_2014_URL: &str =
    "https://www.xrite.com/service-support/new_color_specifications_for_colorchecker_sg_and_classic_charts";

/// EPFL Realistic Graphics Lab (RGL) Material Database (CC0-1.0).
pub const RGL_MATERIALS_URL: &str = "https://rgl.epfl.ch/materials";

pub(crate) struct GroundTruthSpec {
    pub slug: &'static str,
    pub title: &'static str,
    pub quantity: &'static str,
    pub unit: &'static str,
    pub metric: &'static str,
    pub level: &'static str,
    pub dataset: &'static str,
    pub default_floor: f64,
    pub default_delta_e_floor: Option<f64>,
    pub ref_title: &'static str,
    pub ref_year: u16,
    pub ref_url: &'static str,
    pub proves: &'static str,
    pub note: &'static str,
}

pub(crate) const SPECS: &[GroundTruthSpec] = &[
    GroundTruthSpec {
        slug: "cornell-box",
        title: "Cornell Box (8-band vs 4 nm published spectra)",
        quantity: "mean CIEDE2000 colour error across primary walls",
        unit: "ΔE₀₀",
        metric: "deltaE",
        level: "required",
        dataset: "crates/simbiguity-reference/src/cornell_data.rs",
        default_floor: 2.50,
        default_delta_e_floor: None,
        ref_title: "Cornell Program of Computer Graphics, Cornell Box Data (archived 20240128054929; historical graphics.cornell.edu/online/box/data.html)",
        ref_year: 1998,
        ref_url: CORNELL_ARCHIVE_URL,
        proves: "ground_truth::cornell::tests::cornell_box_matches_measurement",
        note: "8-band spectral path tracer compared against 4 nm Cornell reflectance and luminaire spectra.",
    },
    GroundTruthSpec {
        slug: "cornell-box-rgbe",
        title: "Cornell Box (vs Cornell's published synthetic box.rgbe render)",
        quantity: "mean CIEDE2000 colour error across all five walls",
        unit: "ΔE₀₀",
        metric: "deltaE",
        level: "required",
        dataset: "crates/simbiguity-reference/src/cornell_data.rs",
        default_floor: 8.50,
        default_delta_e_floor: None,
        ref_title: "Cornell Program of Computer Graphics, Cornell Box synthetic box.rgbe render (archived 20240128054929)",
        ref_year: 1998,
        ref_url: CORNELL_ARCHIVE_URL,
        proves: "ground_truth::cornell::tests::cornell_box_matches_measurement",
        note: "Direct perceptual comparison across all five walls against Cornell's published synthetic box.rgbe render (not a camera image).",
    },
    GroundTruthSpec {
        slug: "colorchecker-A",
        title: "Macbeth ColorChecker Classic (CIE Illuminant A)",
        quantity: "mean 24-patch CIEDE2000 colour error",
        unit: "ΔE₀₀",
        metric: "deltaE",
        level: "required",
        dataset: "crates/simbiguity-reference/src/colorchecker_data.rs",
        default_floor: 1.50,
        default_delta_e_floor: None,
        ref_title: "Ohta, The basis of color reproduction engineering (ColorChecker 24-patch spectra / ISO 17321-1)",
        ref_year: 1997,
        ref_url: "https://doi.org/10.1002/(SICI)1520-6378(199702)22:1<47::AID-COL7>3.0.CO;2-1",
        proves: "ground_truth::colorchecker::tests::colorchecker_under_a_delta_e",
        note: "8-band spectral path tracer evaluated under tungsten CIE Illuminant A against 24 published patch reflectances.",
    },
    GroundTruthSpec {
        slug: "colorchecker-D65",
        title: "Macbeth ColorChecker Classic (CIE Illuminant D65)",
        quantity: "mean 24-patch CIEDE2000 colour error",
        unit: "ΔE₀₀",
        metric: "deltaE",
        level: "required",
        dataset: "crates/simbiguity-reference/src/colorchecker_data.rs",
        default_floor: 1.50,
        default_delta_e_floor: None,
        ref_title: "Ohta, The basis of color reproduction engineering (ColorChecker 24-patch spectra / ISO 17321-1)",
        ref_year: 1997,
        ref_url: "https://doi.org/10.1002/(SICI)1520-6378(199702)22:1<47::AID-COL7>3.0.CO;2-1",
        proves: "ground_truth::colorchecker::tests::colorchecker_under_d65_delta_e",
        note: "8-band spectral path tracer evaluated under daylight CIE Illuminant D65 against 24 published patch reflectances.",
    },
    GroundTruthSpec {
        slug: "colorchecker-D50-xrite2014",
        title: "Macbeth ColorChecker Classic (CIE D50 vs X-Rite 2014)",
        quantity: "mean 24-patch CIEDE2000 colour error vs second instrument (D50)",
        unit: "ΔE₀₀",
        metric: "deltaE",
        level: "target",
        dataset: "crates/simbiguity-reference/src/colorchecker_data.rs",
        default_floor: 2.00,
        default_delta_e_floor: None,
        ref_title: "X-Rite, Post-Nov 2014 ColorChecker Classic CIELAB D50 (via colour-science BSD-3-Clause)",
        ref_year: 2016,
        ref_url: XRITE_2014_URL,
        proves: "ground_truth::colorchecker::tests::colorchecker_d50_vs_xrite_2014",
        note: "8-band spectral path tracer under CIE D50 scored against X-Rite's independent post-November 2014 CIELAB specification.",
    },
    GroundTruthSpec {
        slug: "ohta-vs-xrite-2014-spread",
        title: "ColorChecker inter-instrument spread (Ohta 1997 vs X-Rite 2014, D50)",
        quantity: "mean 24-patch CIEDE2000 spread between the two published instruments",
        unit: "ΔE₀₀",
        metric: "deltaE",
        level: "advisory",
        dataset: "crates/simbiguity-reference/src/colorchecker_data.rs",
        default_floor: 4.00,
        default_delta_e_floor: None,
        ref_title: "X-Rite (2016) vs Ohta (1997) / ISO 17321-1 (colour-science BSD-3-Clause)",
        ref_year: 2016,
        ref_url: XRITE_2014_URL,
        proves: "ground_truth::colorchecker::tests::ohta_vs_xrite_2014_spread",
        note: "Context row: documents the physical pigment change X-Rite introduced in November 2014 between Ohta 1997 and X-Rite 2014 under D50.",
    },
    GroundTruthSpec {
        slug: "measured-brdf-ilm-l3-37-dark-green",
        title: "Measured gloss: ILM L3-37 dark green paint (glossy dielectric)",
        quantity: "in-plane GGX log-RMSE + 45°/0° ΔE₀₀ vs EPFL gonioreflectometer",
        unit: "log-RMSE",
        metric: "log_rmse",
        level: "target",
        dataset: "crates/simbiguity-reference/src/measured_brdf_data.rs",
        default_floor: 0.15,
        default_delta_e_floor: Some(2.50),
        ref_title: "Dupuy & Jakob, EPFL RGL Material Database — ilm_l3_37_dark_green (CC0-1.0)",
        ref_year: 2018,
        ref_url: RGL_MATERIALS_URL,
        proves: "ground_truth::measured_brdf::tests::measured_brdf_log_rmse",
        note: "Isotropic GGX + Lambert fit against EPFL RGL gonioreflectometer slice (6×17 in-plane angles, CC0-1.0).",
    },
    GroundTruthSpec {
        slug: "measured-brdf-laika-ceiling-paint",
        title: "Measured gloss: LAIKA 18% gray ceiling paint (matte paint)",
        quantity: "in-plane GGX log-RMSE + 45°/0° ΔE₀₀ vs EPFL gonioreflectometer",
        unit: "log-RMSE",
        metric: "log_rmse",
        level: "target",
        dataset: "crates/simbiguity-reference/src/measured_brdf_data.rs",
        default_floor: 0.14,
        default_delta_e_floor: Some(0.30),
        ref_title: "Dupuy & Jakob, EPFL RGL Material Database — laika_ceiling_paint_18_gray (CC0-1.0)",
        ref_year: 2018,
        ref_url: RGL_MATERIALS_URL,
        proves: "ground_truth::measured_brdf::tests::measured_brdf_log_rmse",
        note: "Isotropic GGX + Lambert fit against EPFL RGL gonioreflectometer slice (6×17 in-plane angles, CC0-1.0).",
    },
    GroundTruthSpec {
        slug: "measured-brdf-cc-ibiza-sunset",
        title: "Measured gloss: TeckWrap Ibiza Sunset (isotropic metallic)",
        quantity: "in-plane GGX log-RMSE + 45°/0° ΔE₀₀ vs EPFL gonioreflectometer",
        unit: "log-RMSE",
        metric: "log_rmse",
        level: "target",
        dataset: "crates/simbiguity-reference/src/measured_brdf_data.rs",
        default_floor: 0.38,
        default_delta_e_floor: Some(3.20),
        ref_title: "Dupuy & Jakob, EPFL RGL Material Database — cc_ibiza_sunset (CC0-1.0)",
        ref_year: 2018,
        ref_url: RGL_MATERIALS_URL,
        proves: "ground_truth::measured_brdf::tests::measured_brdf_log_rmse",
        note: "Isotropic GGX + Lambert fit against EPFL RGL gonioreflectometer slice (6×17 in-plane angles, CC0-1.0).",
    },
    GroundTruthSpec {
        slug: "measured-brdf-satin-white",
        title: "Measured gloss: TeckWrap White Satin (satin vinyl)",
        quantity: "in-plane GGX log-RMSE + 45°/0° ΔE₀₀ vs EPFL gonioreflectometer",
        unit: "log-RMSE",
        metric: "log_rmse",
        level: "target",
        dataset: "crates/simbiguity-reference/src/measured_brdf_data.rs",
        default_floor: 0.34,
        default_delta_e_floor: Some(1.40),
        ref_title: "Dupuy & Jakob, EPFL RGL Material Database — satin_white (CC0-1.0)",
        ref_year: 2018,
        ref_url: RGL_MATERIALS_URL,
        proves: "ground_truth::measured_brdf::tests::measured_brdf_log_rmse",
        note: "Isotropic GGX + Lambert fit against EPFL RGL gonioreflectometer slice (6×17 in-plane angles, CC0-1.0).",
    },
];

/// Builds a [`ValidationReport`] row from a ground-truth spec, measured value,
/// floor ceiling, and optional note override.
fn build_row(
    spec: &GroundTruthSpec,
    measured: f64,
    tolerance: f64,
    within_tolerance: bool,
    note_override: Option<String>,
) -> ValidationReport {
    ValidationReport {
        id: spec.slug.to_string(),
        krate: "simbiguity-reference".to_string(),
        title: spec.title.to_string(),
        quantity: spec.quantity.to_string(),
        unit: spec.unit.to_string(),
        published: Some(0.0),
        dataset: Some(spec.dataset.to_string()),
        measured,
        error: measured,
        metric: spec.metric.to_string(),
        tolerance,
        level: spec.level.to_string(),
        kind: "observation".to_string(),
        status: if within_tolerance { "passed" } else { "failed" },
        within_tolerance,
        references: vec![ValidationReference {
            title: spec.ref_title.to_string(),
            year: spec.ref_year,
            url: spec.ref_url.to_string(),
        }],
        proves: spec.proves.to_string(),
        note: Some(note_override.unwrap_or_else(|| spec.note.to_string())),
        curve: Vec::new(),
    }
}

/// Evaluates all rendering ground-truth benchmarks against the floors in
/// `site/realism-floor.txt` and formats them as [`ValidationReport`] rows for
/// the status page's "Checked against the real world" section.
pub fn ground_truth_validation_reports(root: &Path) -> Result<Vec<ValidationReport>, String> {
    let floor_path = root.join("site/realism-floor.txt");
    let floors = match fs::read_to_string(&floor_path) {
        Ok(text) => parse_floors(&text)?,
        Err(_) => BTreeMap::new(),
    };

    let mut out = Vec::with_capacity(SPECS.len());
    for spec in SPECS {
        if spec.slug == "ohta-vs-xrite-2014-spread" {
            let spread = ohta_vs_xrite_2014_spread();
            out.push(build_row(spec, spread, spec.default_floor, true, None));
            continue;
        }
        if let Some(brdf_rep) = evaluate_measured_brdf_target(spec.slug) {
            let log_floor = floors
                .get(spec.slug)
                .and_then(|f| f.max_log_rmse)
                .unwrap_or(spec.default_floor);
            let de_floor = floors
                .get(spec.slug)
                .and_then(|f| f.max_delta_e)
                .or(spec.default_delta_e_floor)
                .unwrap_or(3.0);
            let ok = brdf_rep.log_rmse <= log_floor && brdf_rep.delta_e_45_0 <= de_floor;
            let note = format!(
                "{} Fitted GGX: roughness={:.3}, metallic={:.2}, 45°/0° ΔE₀₀={:.2} (floor ≤ {:.2}), peak angle err={:.1}°. Source: {} ({}).",
                spec.note,
                brdf_rep.fitted_roughness,
                brdf_rep.fitted_metallic,
                brdf_rep.delta_e_45_0,
                de_floor,
                brdf_rep.peak_angle_error_deg,
                brdf_rep.source_url,
                brdf_rep.licence,
            );
            out.push(build_row(
                spec,
                brdf_rep.log_rmse,
                log_floor,
                ok,
                Some(note),
            ));
            continue;
        }
        let measured = evaluate_ground_truth_target(spec.slug)
            .ok_or_else(|| format!("missing ground-truth evaluator for `{}`", spec.slug))?;
        let tolerance = floors
            .get(spec.slug)
            .and_then(|f| f.max_delta_e)
            .unwrap_or(spec.default_floor);
        let note = if spec.slug == "colorchecker-D50-xrite2014" {
            let spread = ohta_vs_xrite_2014_spread();
            Some(format!(
                "{} Inter-instrument spread (Ohta 1997 vs X-Rite 2014 under D50): {:.2} ΔE₀₀.",
                spec.note, spread
            ))
        } else {
            None
        };
        out.push(build_row(
            spec,
            measured,
            tolerance,
            measured <= tolerance,
            note,
        ));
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
        let pass = build_row(&SPECS[2], 0.9, 1.5, true, None);
        assert_eq!(pass.id, "colorchecker-A");
        assert_eq!(pass.krate, "simbiguity-reference");
        assert_eq!(pass.published, Some(0.0));
        assert_eq!(pass.status, "passed");
        assert!(pass.within_tolerance);

        let fail = build_row(&SPECS[2], 1.8, 1.5, false, None);
        assert_eq!(fail.status, "failed");
        assert!(!fail.within_tolerance);
    }

    /// `ground_truth_validation_reports` emits all rendering ground-truth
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
                "colorchecker-D65",
                "colorchecker-D50-xrite2014",
                "ohta-vs-xrite-2014-spread",
                "measured-brdf-ilm-l3-37-dark-green",
                "measured-brdf-laika-ceiling-paint",
                "measured-brdf-cc-ibiza-sunset",
                "measured-brdf-satin-white",
            ]
        );
        for row in &rows {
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

    /// Required acceptance test: every row in `SPECS` points to an existing
    /// `dataset` file and a real `fn` under `crates/simbiguity-reference/src`
    /// matching its `proves` module path, with zero unresolved paths, and the
    /// `cornell-box-rgbe` row never claims to be a photograph or measurement.
    #[test]
    fn ground_truth_rows_cite_real_tests_and_files() {
        let root = crate::paths::repo_root();
        let ref_src = root.join("crates/simbiguity-reference/src");

        let mut unresolved = Vec::new();
        for spec in SPECS {
            let dataset_path = root.join(spec.dataset);
            if !dataset_path.is_file() {
                unresolved.push(format!("{}: missing dataset `{}`", spec.slug, spec.dataset));
            }

            let segments: Vec<&str> = spec.proves.split("::").collect();
            let Some(&fn_name) = segments.last() else {
                unresolved.push(format!("{}: empty proves path", spec.slug));
                continue;
            };
            let mod_segments: Vec<&str> = segments[..segments.len() - 1]
                .iter()
                .copied()
                .filter(|s| *s != "tests")
                .collect();
            let candidate_file = ref_src.join(format!("{}.rs", mod_segments.join("/")));
            let candidate_mod = ref_src.join(format!("{}/mod.rs", mod_segments.join("/")));
            let source_path = if candidate_file.is_file() {
                Some(candidate_file)
            } else if candidate_mod.is_file() {
                Some(candidate_mod)
            } else {
                None
            };
            match source_path {
                None => unresolved.push(format!(
                    "{}: proves `{}` has no matching module under {}",
                    spec.slug,
                    spec.proves,
                    ref_src.display()
                )),
                Some(path) => {
                    let body = fs::read_to_string(&path).unwrap_or_default();
                    let needle = format!("fn {fn_name}(");
                    if !body.contains(&needle) {
                        unresolved.push(format!(
                            "{}: proves `{}` not found in {}",
                            spec.slug,
                            spec.proves,
                            path.display()
                        ));
                    }
                }
            }

            if spec.slug == "cornell-box-rgbe" {
                let lower_title = spec.title.to_lowercase();
                let lower_note = spec.note.to_lowercase();
                assert!(
                    !lower_title.contains("photograph") && !lower_title.contains("measurement"),
                    "cornell-box-rgbe title must not claim photograph/measurement: {}",
                    spec.title
                );
                assert!(
                    !lower_note.contains("photograph") && !lower_note.contains("measurement"),
                    "cornell-box-rgbe note must not claim photograph/measurement: {}",
                    spec.note
                );
                assert!(spec.ref_url.contains("web.archive.org/web/20240128054929"));
            }
        }

        assert_eq!(
            unresolved.len(),
            0,
            "unresolved ground-truth proves/dataset paths: {unresolved:?}"
        );
    }
}
