use std::fs;
use std::path::{Path, PathBuf};

use crate::repo_root;
use crate::validation_store::{
    check_dataset_provenance, check_workspace, load_all, load_crate, parse, ValidationCurvePoint,
    ValidationKind, ValidationLevel, ValidationManifest, ValidationMetric, ValidationReference,
    MAX_DATASET_BYTES,
};

fn valid_manifest_toml() -> &'static str {
    r#"
id = "sample-check"
title = "Sample real-world check"
quantity = "dimensionless ratio"
unit = "ratio"
published = 1.0
dataset = "data/sample.csv"
measured = 1.05
metric = "ratio"
tolerance = 2.0
level = "target"
kind = "observation"
references = [
  { title = "Author, Paper Title, Journal 1:1-10", year = 1998, url = "https://doi.org/10.1000/sample" },
]
proves = "tests/validation::sample_test"
note = "Short explanatory note."
curve = [
  { x = 0.5, published = 1.0, simulated = 1.05 },
  { x = 1.0, published = 2.0, simulated = 2.10 },
]
"#
}

fn valid_csv() -> &'static str {
    "\
# source: Author, Paper Title, Journal 1:1-10
# year: 1998
# url: https://doi.org/10.1000/sample
# table: Table 1
# method: transcribed (from PDF, 2026-12-15)
# licence: facts/data
# units: x (m), y (m)
x,y
1.0,2.0
"
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("simbiguity-val-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// Every validation manifest and CSV dataset in the workspace has complete
/// provenance headers, stays within 16 KiB, has unique IDs, non-empty data
/// rows, and points `proves` at a real Rust test in its owning crate.
#[test]
fn validation_manifests_have_provenance() {
    let root = repo_root();
    let violations = check_workspace(&root).expect("check_workspace");
    assert_eq!(
        violations.len(),
        0,
        "validation provenance violations:\n{}",
        violations.join("\n")
    );
    let all: Vec<ValidationManifest> = load_all(&root).expect("load_all");
    assert!(
        all.len() >= 9,
        "expected at least 9 validation manifests, found {}",
        all.len()
    );
    for manifest in &all {
        assert!(manifest.error_value().is_finite());
        assert!(
            manifest.within_tolerance(),
            "{}: measured={} outside tolerance={}",
            manifest.id,
            manifest.measured,
            manifest.tolerance
        );
    }
}

/// Every validation manifest across the workspace pins a finite `measured`
/// value within its declared tolerance, and its crate's `tests/validation.rs`
/// embeds the manifest and enforces the `1e-12` relative pin tolerance so a
/// stale pin fails `cargo test`.
#[test]
fn validation_measured_values_are_pinned() {
    const PIN_REL_TOL: f64 = 1e-12;
    let root = repo_root();
    let manifests = load_all(&root).expect("load_all");
    assert!(!manifests.is_empty());
    let mut violations = Vec::new();
    for m in &manifests {
        if !m.measured.is_finite() {
            violations.push(format!("{} › {}: measured is not finite", m.krate, m.id));
        }
        if !m.within_tolerance() {
            violations.push(format!(
                "{} › {}: measured={} is outside tolerance={} (metric={})",
                m.krate,
                m.id,
                m.measured,
                m.tolerance,
                m.metric.as_str()
            ));
        }
        let manifest_path = root
            .join("crates")
            .join(&m.krate)
            .join("validation")
            .join(format!("{}.toml", m.id));
        let raw = fs::read_to_string(&manifest_path).expect("manifest readable");
        let reparsed = parse(&raw).expect("manifest reparses");
        let pin_drift = (reparsed.measured - m.measured).abs() / m.measured.abs().max(1e-15);
        assert!(
            pin_drift <= PIN_REL_TOL,
            "{} › {}: reparsed pin drifted by {pin_drift} (> {PIN_REL_TOL})",
            m.krate,
            m.id
        );
        let test_path = root
            .join("crates")
            .join(&m.krate)
            .join("tests/validation.rs");
        let needle = format!("../validation/{}.toml", m.id);
        match fs::read_to_string(&test_path) {
            Ok(mut src) => {
                let sub_dir = root.join("crates").join(&m.krate).join("tests/validation");
                if let Ok(entries) = fs::read_dir(&sub_dir) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                            if let Ok(extra) = fs::read_to_string(&p) {
                                src.push('\n');
                                src.push_str(&extra);
                            }
                        }
                    }
                }
                if !src.contains(&needle) {
                    violations.push(format!(
                        "{} › {}: {} does not embed `{needle}` to verify the pinned measured value",
                        m.krate,
                        m.id,
                        test_path.display()
                    ));
                }
                if !src.contains("1e-12") {
                    violations.push(format!(
                        "{} › {}: {} does not assert 1e-12 relative pin tolerance",
                        m.krate,
                        m.id,
                        test_path.display()
                    ));
                }
            }
            Err(e) => {
                violations.push(format!(
                    "{} › {}: missing {}: {e}",
                    m.krate,
                    m.id,
                    test_path.display()
                ));
            }
        }
    }
    assert_eq!(
        violations.len(),
        0,
        "unpinned validation manifests:\n{}",
        violations.join("\n")
    );
}

/// `parse` decodes a full validation manifest including multiline references,
/// optional `published` and `dataset`, note, and curve points.
#[test]
fn parse_decodes_complete_manifest() {
    let m = parse(valid_manifest_toml()).expect("valid manifest");
    assert_eq!(m.id, "sample-check");
    assert_eq!(m.title, "Sample real-world check");
    assert_eq!(m.quantity, "dimensionless ratio");
    assert_eq!(m.unit, "ratio");
    assert_eq!(m.published, Some(1.0));
    assert_eq!(m.dataset.as_deref(), Some("data/sample.csv"));
    assert_eq!(m.measured, 1.05);
    assert_eq!(m.metric, ValidationMetric::Ratio);
    assert_eq!(m.tolerance, 2.0);
    assert_eq!(m.level, ValidationLevel::Target);
    assert_eq!(m.kind, ValidationKind::Observation);
    assert_eq!(m.proves, "tests/validation::sample_test");
    assert_eq!(m.note.as_deref(), Some("Short explanatory note."));
    assert_eq!(
        m.references,
        vec![ValidationReference {
            title: "Author, Paper Title, Journal 1:1-10".into(),
            year: 1998,
            url: "https://doi.org/10.1000/sample".into(),
        }]
    );
    assert_eq!(
        m.curve,
        vec![
            ValidationCurvePoint {
                x: 0.5,
                published: 1.0,
                simulated: 1.05,
            },
            ValidationCurvePoint {
                x: 1.0,
                published: 2.0,
                simulated: 2.10,
            },
        ]
    );
}

/// `parse` rejects manifests missing required keys, invalid enum values,
/// non-positive tolerances, invalid reference years/URLs, and unknown keys.
#[test]
fn parse_rejects_malformed_manifests() {
    let bad_metric = valid_manifest_toml().replace("metric = \"ratio\"", "metric = \"bogus\"");
    assert!(parse(&bad_metric).unwrap_err().message.contains("metric"));

    let bad_level = valid_manifest_toml().replace("level = \"target\"", "level = \"strict\"");
    assert!(parse(&bad_level).unwrap_err().message.contains("level"));

    let bad_kind = valid_manifest_toml().replace("kind = \"observation\"", "kind = \"guess\"");
    assert!(parse(&bad_kind).unwrap_err().message.contains("kind"));

    let zero_tol = valid_manifest_toml().replace("tolerance = 2.0", "tolerance = 0.0");
    assert!(parse(&zero_tol).unwrap_err().message.contains("positive"));

    let no_pub_or_ds = valid_manifest_toml()
        .replace("published = 1.0\n", "")
        .replace("dataset = \"data/sample.csv\"\n", "");
    assert!(parse(&no_pub_or_ds)
        .unwrap_err()
        .message
        .contains("published"));

    let bad_year = valid_manifest_toml().replace("year = 1998", "year = 98");
    assert!(parse(&bad_year).unwrap_err().message.contains("4-digit"));

    let bad_url =
        valid_manifest_toml().replace("https://doi.org/10.1000/sample", "ftp://example.com");
    assert!(parse(&bad_url).unwrap_err().message.contains("http(s)"));

    let unknown_key = format!("{}\nextra = \"nope\"\n", valid_manifest_toml());
    assert!(parse(&unknown_key)
        .unwrap_err()
        .message
        .contains("unknown key"));
}

/// `error_value` and `within_tolerance` handle all five metrics, ratio factor
/// vs symmetric bands, and invalid non-finite inputs.
#[test]
fn manifest_error_and_tolerance_cover_all_metrics() {
    let mut m = parse(valid_manifest_toml()).expect("base");
    // Ratio with factor tolerance >= 1.0 allows [1/tol, tol].
    m.metric = ValidationMetric::Ratio;
    m.tolerance = 2.0;
    m.measured = 0.5;
    assert!(m.within_tolerance());
    assert!((m.error_value() - 0.5).abs() < 1e-12);
    m.measured = 2.01;
    assert!(!m.within_tolerance());

    // Ratio with tolerance < 1.0 is symmetric |measured - 1.0| <= tol.
    m.tolerance = 0.05;
    m.measured = 1.04;
    assert!(m.within_tolerance());
    m.measured = 1.06;
    assert!(!m.within_tolerance());

    // AbsError with published scalar compares |measured - published|.
    m.metric = ValidationMetric::AbsError;
    m.published = Some(1.0);
    m.measured = 0.92;
    m.tolerance = 0.15;
    assert!((m.error_value() - 0.08).abs() < 1e-12);
    assert!(m.within_tolerance());

    // AbsError without published scalar uses measured directly.
    m.published = None;
    m.measured = 0.04;
    m.tolerance = 0.05;
    assert_eq!(m.error_value(), 0.04);
    assert!(m.within_tolerance());

    // RelError, Rms, DeltaE compare measured <= tolerance directly.
    for metric in [
        ValidationMetric::RelError,
        ValidationMetric::Rms,
        ValidationMetric::DeltaE,
    ] {
        m.metric = metric;
        m.measured = 0.04;
        m.tolerance = 0.05;
        assert!(m.within_tolerance());
        assert_eq!(m.error_value(), 0.04);
        m.measured = 0.06;
        assert!(!m.within_tolerance());
    }

    // Non-finite measured value never passes tolerance.
    m.measured = f64::NAN;
    assert!(!m.within_tolerance());
}

/// `check_dataset_provenance` accepts valid datasets and flags missing headers,
/// bad field formats, header-only CSVs, oversized files, and missing files.
#[test]
fn check_dataset_provenance_enforces_headers_rows_and_size() {
    let dir = temp_dir("prov");

    let ok_path = dir.join("ok.csv");
    fs::write(&ok_path, valid_csv()).expect("write ok");
    assert!(check_dataset_provenance(&ok_path).is_empty());

    let missing_path = dir.join("does-not-exist.csv");
    assert!(!check_dataset_provenance(&missing_path).is_empty());

    let header_only = dir.join("empty-rows.csv");
    fs::write(&header_only, valid_csv().replace("1.0,2.0\n", "")).expect("write");
    let errs = check_dataset_provenance(&header_only);
    assert!(errs.iter().any(|e| e.contains("column header plus")));

    let bad_fields = dir.join("bad-fields.csv");
    fs::write(
        &bad_fields,
        "# source: X\n# year: 98\n# url: not-a-url\n# method: guessed\nx,y\n1,2\n",
    )
    .expect("write");
    let errs = check_dataset_provenance(&bad_fields);
    assert!(errs.iter().any(|e| e.contains("# year:")));
    assert!(errs.iter().any(|e| e.contains("# url:")));
    assert!(errs.iter().any(|e| e.contains("# method:")));
    assert!(errs.iter().any(|e| e.contains("# table: or # figure:")));
    assert!(errs.iter().any(|e| e.contains("# licence:")));
    assert!(errs.iter().any(|e| e.contains("# units:")));

    let too_big = dir.join("big.csv");
    let mut big = valid_csv().to_string();
    while big.len() <= MAX_DATASET_BYTES {
        big.push_str("1.0,2.0\n");
    }
    fs::write(&too_big, &big).expect("write big");
    let errs = check_dataset_provenance(&too_big);
    assert!(errs.iter().any(|e| e.contains("exceeds")));

    let _ = fs::remove_dir_all(&dir);
}

/// `load_crate` and `check_workspace` report duplicate IDs, dangling `proves`,
/// and missing dataset files on a synthetic workspace.
#[test]
fn check_workspace_catches_duplicates_dangling_proves_and_missing_data() {
    let root = temp_dir("ws");
    let crate_dir = root.join("crates/simbiguity-fake");
    let val_dir = crate_dir.join("validation");
    fs::create_dir_all(val_dir.join("data")).expect("mkdir validation");
    fs::create_dir_all(crate_dir.join("tests")).expect("mkdir tests");
    fs::write(
        crate_dir.join("Cargo.toml"),
        "[package]\nname = \"simbiguity-fake\"\n",
    )
    .expect("cargo toml");
    fs::write(
        crate_dir.join("tests/validation.rs"),
        "#[test]\nfn sample_test() {}\n",
    )
    .expect("test file");
    fs::write(val_dir.join("data/sample.csv"), valid_csv()).expect("csv");
    fs::write(val_dir.join("a.toml"), valid_manifest_toml()).expect("toml a");

    let loaded = load_crate(&crate_dir).expect("load_crate");
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].krate, "simbiguity-fake");
    assert!(check_workspace(&root).expect("clean").is_empty());

    // Duplicate ID + dangling proves + missing dataset.
    let bad = valid_manifest_toml()
        .replace(
            "tests/validation::sample_test",
            "tests/validation::missing_fn",
        )
        .replace("data/sample.csv", "data/missing.csv");
    fs::write(val_dir.join("b.toml"), bad).expect("toml b");
    let violations = check_workspace(&root).expect("violations");
    assert!(violations
        .iter()
        .any(|v| v.contains("duplicate validation id")));
    assert!(violations.iter().any(|v| v.contains("matched no test")));
    assert!(violations.iter().any(|v| v.contains("does not exist")));

    // Non-validation crate returns empty vec cleanly.
    assert!(load_crate(Path::new(&root)).expect("no val dir").is_empty());
    let _ = fs::remove_dir_all(&root);
}
