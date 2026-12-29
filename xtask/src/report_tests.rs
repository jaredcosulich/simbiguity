use repo_rules::test_descriptions::TestSource;

use super::*;
use crate::libtest_output::{Status, TestResult};

fn result(target: &str, path: &str, status: Status) -> TestResult {
    TestResult {
        target: target.into(),
        path: path.into(),
        status,
    }
}

fn capability(name: &str, proves: &[&str]) -> Capability {
    Capability {
        name: name.into(),
        description: format!("{name} works."),
        demo: None,
        proves: proves.iter().map(|s| s.to_string()).collect(),
        ..Capability::default()
    }
}

fn input(results: Vec<TestResult>, capabilities: Vec<Capability>) -> CrateInput {
    CrateInput {
        name: "simbiguity-circuits".into(),
        description: "Circuits.".into(),
        workspace_dependencies: vec!["simbiguity-math".into()],
        external_dependencies: vec![],
        results,
        sources: vec![
            (
                "src/lib.rs".into(),
                vec![TestSource {
                    path: "mna::tests::solves".into(),
                    file: "src/mna_tests.rs".into(),
                    line: 12,
                    description: Some("It solves.".into()),
                }],
            ),
            (
                "tests/analysis.rs".into(),
                vec![TestSource {
                    path: "bridge".into(),
                    file: "tests/analysis.rs".into(),
                    line: 3,
                    description: Some("Bridges balance.".into()),
                }],
            ),
        ],
        capabilities,
        validations: Vec::new(),
        build_failed: false,
    }
}

/// Joining test output with source metadata keeps unit-test module paths,
/// namespaces integration tests under `tests/<file>`, and attaches file,
/// line, and `///` description.
#[test]
fn join_namespaces_tests_and_attaches_sources() {
    let report = join(&[input(
        vec![
            result("src/lib.rs", "mna::tests::solves", Status::Passed),
            result("tests/analysis.rs", "bridge", Status::Failed),
        ],
        vec![],
    )]);
    let t = &report.tests;
    assert_eq!(t[0].id, "simbiguity-circuits::mna::tests::solves");
    assert_eq!(t[0].module, "mna::tests");
    assert_eq!(t[0].description.as_deref(), Some("It solves."));
    assert_eq!(
        t[0].file.as_deref(),
        Some("crates/simbiguity-circuits/src/mna_tests.rs")
    );
    assert_eq!(t[0].line, Some(12));
    assert_eq!(t[1].id, "simbiguity-circuits::tests/analysis::bridge");
    assert_eq!(t[1].module, "tests/analysis");
    assert_eq!(t[1].description.as_deref(), Some("Bridges balance."));
}

/// A test result with no matching source entry still appears in the report
/// with `None` for its description, file, and line.
#[test]
fn join_leaves_unknown_sources_empty() {
    let report = join(&[input(
        vec![result("src/lib.rs", "lonely", Status::Passed)],
        vec![],
    )]);
    let t = &report.tests[0];
    assert_eq!(t.module, "");
    assert_eq!(t.id, "simbiguity-circuits::lonely");
    assert_eq!(
        (t.description.clone(), t.file.clone(), t.line),
        (None, None, None)
    );
}

/// A capability's status is derived from its matched tests: any failure
/// marks it `"failing"`, all passing marks it `"passing"`, and ignored or
/// unmatched proofs mark it `"untested"`.
#[test]
fn join_derives_capability_status_from_its_tests() {
    let report = join(&[input(
        vec![
            result("src/lib.rs", "mna::tests::solves", Status::Passed),
            result("tests/analysis.rs", "bridge", Status::Failed),
            result("src/lib.rs", "slow::tests::x", Status::Ignored),
        ],
        vec![
            capability("Solving", &["mna"]),
            capability("Bridges", &["mna::tests", "tests/analysis::bridge"]),
            capability("Slow", &["slow"]),
            capability("Capacitors", &["capacitor::tests"]),
        ],
    )]);
    let status: Vec<&str> = report.capabilities.iter().map(|c| c.status).collect();
    assert_eq!(status, vec!["passing", "failing", "untested", "untested"]);
    assert_eq!(report.capabilities[3].unmatched, vec!["capacitor::tests"]);
    assert!(report.capabilities[3].tests.is_empty());
}

/// site-report must name every broken `proves` entry before it refuses to
/// publish, so a maintainer can fix them all in one pass. Two capabilities,
/// one fully matched and one with two dangling entries, give exactly two
/// lines, each naming the crate, the capability and the entry.
#[test]
fn unmatched_proves_names_crate_capability_and_entry() {
    let report = join(&[input(
        vec![result("src/lib.rs", "mna::tests::solves", Status::Passed)],
        vec![
            capability("Solving", &["mna::tests::solves"]),
            capability("Probes", &["site/test/ac.test.js", "invariants_tests::kcl"]),
        ],
    )]);
    assert_eq!(
        unmatched_proves(&report),
        vec![
            "simbiguity-circuits capability `Probes` proves `site/test/ac.test.js`, which matched no test",
            "simbiguity-circuits capability `Probes` proves `invariants_tests::kcl`, which matched no test",
        ]
    );
}

/// When every `proves` entry matches a test there is nothing to report, so
/// site-report goes on to publish.
#[test]
fn unmatched_proves_is_empty_when_every_entry_matches() {
    let report = join(&[input(
        vec![result("src/lib.rs", "mna::tests::solves", Status::Passed)],
        vec![capability("Solving", &["mna"])],
    )]);
    assert_eq!(unmatched_proves(&report), Vec::<String>::new());
}

/// Overlapping `proves` patterns include each matching test only once per
/// capability and report redundant patterns that matched nothing new.
#[test]
fn join_does_not_duplicate_overlapping_matches() {
    let report = join(&[input(
        vec![result("src/lib.rs", "mna::tests::solves", Status::Passed)],
        vec![capability(
            "Solving",
            &["mna", "mna::tests", "mna::tests::solves"],
        )],
    )]);
    assert_eq!(report.capabilities[0].tests.len(), 1);
    assert_eq!(
        report.capabilities[0].unmatched,
        vec!["mna::tests", "mna::tests::solves"]
    );
}

/// Each crate summary row tallies its own passed, failed, and ignored test
/// counts along with its build-failure flag and workspace dependencies.
#[test]
fn join_counts_results_per_crate() {
    let mut i = input(
        vec![
            result("src/lib.rs", "a", Status::Passed),
            result("src/lib.rs", "b", Status::Failed),
            result("src/lib.rs", "c", Status::Ignored),
            result("src/lib.rs", "d", Status::Passed),
        ],
        vec![],
    );
    i.build_failed = true;
    let c = &join(&[i]).crates[0];
    assert_eq!(
        (c.passed, c.failed, c.ignored, c.build_failed),
        (2, 1, 1, true)
    );
    assert_eq!(c.workspace_dependencies, vec!["simbiguity-math"]);
}

/// Doc-tests are placed in the `doc` module, named by item and `file:line`,
/// and given a generated description referencing the documented item or crate.
#[test]
fn join_names_doc_tests() {
    let report = join(&[input(
        vec![
            result(
                "doc",
                "crates/x/src/float.rs - float::clamp (line 16)",
                Status::Passed,
            ),
            result("doc", "crates/x/src/lib.rs - (line 3)", Status::Passed),
        ],
        vec![],
    )]);
    let item = &report.tests[0];
    assert_eq!(item.module, "doc");
    assert_eq!(item.name, "float::clamp (float.rs:16)");
    assert_eq!(
        item.id,
        "simbiguity-circuits::doc::float::clamp (float.rs:16)"
    );
    assert_eq!(item.file.as_deref(), Some("crates/x/src/float.rs"));
    assert_eq!(item.line, Some(16));
    assert!(item
        .description
        .as_deref()
        .unwrap()
        .contains("`float::clamp`"));
    let krate = &report.tests[1];
    assert_eq!(krate.name, "crate docs (lib.rs:3)");
    assert!(krate
        .description
        .as_deref()
        .unwrap()
        .starts_with("The crate-level"));
}

/// A doc-test output line without a `(line N)` suffix still gets a readable
/// name, `None` line number, and its original status.
#[test]
fn doc_test_without_a_line_number() {
    let t = doc_test("k", &result("doc", "src/lib.rs - thing", Status::Ignored));
    assert_eq!(t.name, "thing (lib.rs)");
    assert_eq!(t.line, None);
    assert_eq!(t.status, Status::Ignored);
}

fn build() -> Build {
    Build {
        commit: "abc123".into(),
        committed_at: "2026-11-26T18:49:08+00:00".into(),
        generated_at: "2026-11-26T19:00:00Z".into(),
        repository: "https://github.com/example/simbiguity".into(),
    }
}

/// `to_json` emits the exact top-level schema—build identity, totals, crate
/// rows, capabilities, and test entries—that the engine status page reads.
#[test]
fn to_json_writes_the_shape_the_page_reads() {
    let report = join(&[input(
        vec![
            result("src/lib.rs", "mna::tests::solves", Status::Passed),
            result("src/lib.rs", "lonely", Status::Failed),
        ],
        vec![capability("Solving", &["mna"])],
    )]);
    let json = to_json(&report, &build());
    for needle in [
        "\"commit\": \"abc123\"",
        "\"repository\": \"https://github.com/example/simbiguity\"",
        "\"passed\": 1",
        "\"failed\": 1",
        "\"tests\": 2",
        "\"externalDependencies\": 0",
        "\"workspaceDependencies\": [\"simbiguity-math\"]",
        "\"buildFailed\": false",
        "\"demo\": null",
        "\"status\": \"passing\"",
        "\"tests\": [\"simbiguity-circuits::mna::tests::solves\"]",
        "\"unmatched\": []",
        "\"line\": 12",
        "\"line\": null",
        "\"description\": null",
    ] {
        assert!(json.contains(needle), "missing {needle} in\n{json}");
    }
    assert!(json.starts_with("{\n  \"commit\""));
    assert!(json.ends_with("}\n"));
}

/// The model card travels from the manifest to the page: its model,
/// assumptions, valid range and each reference as `{ title, url }`, with
/// `null` and `[]` standing in when a capability has no card.
#[test]
fn to_json_carries_the_model_card() {
    let mut carded = capability("Pendulum", &[]);
    carded.model = Some("A point mass on a rigid rod.".into());
    carded.assumptions = vec![
        repo_rules::capabilities::Assumption::plain("No air resistance."),
        repo_rules::capabilities::Assumption {
            text: "Small swings only.".into(),
            breaks: Some("world_tests::pendulum_large_angle".into()),
            watch: Some("demos/physics/#preset=pendulum&angle=90".into()),
        },
    ];
    carded.valid_range = Some("Any amplitude.".into());
    carded.references = vec![Reference {
        title: "OpenStax 15.4".into(),
        url: "https://openstax.org/x".into(),
    }];
    let report = join(&[input(vec![], vec![carded, capability("Bare", &[])])]);
    assert_eq!(
        report.capabilities[0].references[0].url,
        "https://openstax.org/x"
    );
    let json = to_json(&report, &build());
    for needle in [
        "\"model\": \"A point mass on a rigid rod.\"",
        "\"text\": \"No air resistance.\"",
        "\"breaks\": null",
        "\"watch\": null",
        "\"text\": \"Small swings only.\"",
        "\"breaks\": \"world_tests::pendulum_large_angle\"",
        "\"watch\": \"demos/physics/#preset=pendulum&angle=90\"",
        "\"assumptionsTotal\": 2",
        "\"assumptionsWithBreaks\": 1",
        "\"validRange\": \"Any amplitude.\"",
        "\"title\": \"OpenStax 15.4\"",
        "\"url\": \"https://openstax.org/x\"",
        "\"model\": null",
        "\"validRange\": null",
        "\"references\": []",
    ] {
        assert!(json.contains(needle), "missing {needle} in\n{json}");
    }
}

/// `check_manifest_links` succeeds against the real workspace root once all
/// `proves`, `breaks`, and `watch` links resolve cleanly.
#[test]
fn site_report_check_manifest_links_passes_on_workspace() {
    let root = crate::paths::repo_root();
    assert_eq!(crate::site_report_cmd::check_manifest_links(&root), Ok(()));
}

/// An empty report serializes its empty arrays (`"crates": []`,
/// `"capabilities": []`) inline without trailing whitespace errors.
#[test]
fn to_json_of_an_empty_report() {
    let json = to_json(&join(&[]), &build());
    assert!(json.contains("\"crates\": []"));
    assert!(json.contains("\"capabilities\": []"));
}

/// JSON string escaping quotes plain text, escapes quotes, backslashes, and
/// control characters, and preserves non-ASCII UTF-8 characters verbatim.
#[test]
fn escape_quotes_and_escapes() {
    assert_eq!(escape("plain"), "\"plain\"");
    assert_eq!(escape("a\"b\\c"), "\"a\\\"b\\\\c\"");
    assert_eq!(escape("\n\r\t"), "\"\\n\\r\\t\"");
    assert_eq!(escape("\u{1}"), "\"\\u0001\"");
    assert_eq!(escape("Ohm’s"), "\"Ohm’s\"");
}

/// Realism demo entries serialize into the report JSON's `realism` array with
/// FLIP score, optional floor threshold, plausibility metrics, and image paths.
#[test]
fn to_json_carries_realism_scores_and_images() {
    let mut report = join(&[]);
    report.realism = vec![
        RealismDemoReport {
            slug: "house".into(),
            title: "Walk Through a House".into(),
            flip: 0.5187,
            floor_flip: Some(0.56),
            detail_energy: Some(0.0421),
            floor_detail_energy: Some(0.15),
            temporal_stability: Some(0.0012),
            floor_temporal_stability: Some(0.01),
            clipped: 0.0,
            crushed: 0.025,
            untextured: 0.75,
            unlit: 0.0,
            constant_ambient: 0.0,
            texture_repetition: 0.12,
            cg_flags: Vec::new(),
            lights_without_shadow: 0,
            floating_objects: 0,
            luminance_median: 0.34,
            luminance_in_range: true,
            reference_width: 1280,
            reference_height: 720,
            reference_samples: 1024,
            capture_mode: "gpu".into(),
            passed: true,
            live_image: Some("realism/house-live.png".into()),
            reference_image: Some("realism/house-ref.png".into()),
            heatmap_image: Some("realism/house-flip.png".into()),
        },
        RealismDemoReport {
            slug: "walk".into(),
            title: "Walkable worlds".into(),
            flip: 0.1104,
            floor_flip: None,
            detail_energy: Some(0.0310),
            floor_detail_energy: None,
            temporal_stability: None,
            floor_temporal_stability: None,
            clipped: 0.0,
            crushed: 0.0,
            untextured: 1.0,
            unlit: 0.0,
            constant_ambient: 0.0,
            texture_repetition: 0.05,
            cg_flags: vec!["tiling(0.70)".into()],
            lights_without_shadow: 1,
            floating_objects: 2,
            luminance_median: 0.42,
            luminance_in_range: false,
            reference_width: 128,
            reference_height: 80,
            reference_samples: 16,
            capture_mode: "cpu".into(),
            passed: false,
            live_image: None,
            reference_image: None,
            heatmap_image: None,
        },
    ];
    let json = to_json(&report, &build());
    for needle in [
        "\"realism\": [",
        "\"slug\": \"house\"",
        "\"flip\": 0.5187",
        "\"floorFlip\": 0.5600",
        "\"floorFlip\": null",
        "\"detailEnergy\": 0.0421",
        "\"floorDetailEnergy\": 0.1500",
        "\"temporalStability\": 0.0012",
        "\"temporalStability\": null",
        "\"cgFlags\": []",
        "\"cgFlags\": [\"tiling(0.70)\"]",
        "\"referenceWidth\": 1280",
        "\"referenceSamples\": 1024",
        "\"captureMode\": \"gpu\"",
        "\"lightsWithoutShadow\": 1",
        "\"floatingObjects\": 2",
        "\"luminanceInRange\": false",
        "\"passed\": false",
        "\"liveImage\": \"realism/house-live.png\"",
        "\"heatmapImage\": \"realism/house-flip.png\"",
        "\"liveImage\": null",
    ] {
        assert!(json.contains(needle), "missing {needle} in\n{json}");
    }
}

/// Validation manifests join with matching test results to set `status`
/// (`passed`, `failed`, `ignored`), resolve crate-relative dataset paths,
/// and serialize cleanly into the report JSON `validation` array.
#[test]
fn join_and_to_json_carry_validation_rows_and_curves() {
    use repo_rules::validation_store::{
        ValidationCurvePoint, ValidationKind, ValidationLevel, ValidationManifest,
        ValidationMetric, ValidationReference,
    };

    let make_manifest =
        |id: &str, proves: &str, published: Option<f64>, curve: Vec<ValidationCurvePoint>| {
            ValidationManifest {
                id: id.into(),
                krate: "simbiguity-circuits".into(),
                title: format!("Title {id}"),
                quantity: "ratio".into(),
                unit: "dimensionless".into(),
                published,
                dataset: Some("data/check.csv".into()),
                measured: 0.12,
                metric: ValidationMetric::RelError,
                tolerance: 0.25,
                level: ValidationLevel::Target,
                kind: ValidationKind::Observation,
                references: vec![ValidationReference {
                    title: "Martin & Moyce".into(),
                    year: 1952,
                    url: "https://doi.org/10.1098/rsta.1952.0006".into(),
                }],
                proves: proves.into(),
                note: Some("Model note.".into()),
                curve,
            }
        };

    let mut inp = input(
        vec![
            result("src/lib.rs", "mna::tests::solves", Status::Passed),
            result("tests/analysis.rs", "bridge", Status::Failed),
        ],
        vec![],
    );
    inp.validations = vec![
        make_manifest(
            "pass-check",
            "mna::tests::solves",
            None,
            vec![ValidationCurvePoint {
                x: 2.0,
                published: 2.33,
                simulated: 2.75,
            }],
        ),
        make_manifest("fail-check", "tests/analysis::bridge", Some(1.0), vec![]),
        make_manifest("ign-check", "tests/validation::missing", Some(0.0), vec![]),
    ];

    let report = join(&[inp]);
    assert_eq!(report.validation.len(), 3);
    assert_eq!(report.validation[0].status, "passed");
    assert_eq!(
        report.validation[0].dataset.as_deref(),
        Some("crates/simbiguity-circuits/validation/data/check.csv")
    );
    assert!(report.validation[0].within_tolerance);
    assert_eq!(report.validation[1].status, "failed");
    assert_eq!(report.validation[2].status, "ignored");

    let json = to_json(&report, &build());
    for needle in [
        "\"validation\": [",
        "\"id\": \"pass-check\"",
        "\"published\": null",
        "\"published\": 1",
        "\"dataset\": \"crates/simbiguity-circuits/validation/data/check.csv\"",
        "\"measured\": 0.12",
        "\"metric\": \"rel_error\"",
        "\"level\": \"target\"",
        "\"kind\": \"observation\"",
        "\"withinTolerance\": true",
        "\"year\": 1952",
        "\"simulated\": 2.75",
    ] {
        assert!(json.contains(needle), "missing {needle} in\n{json}");
    }
}
