//! Join test results, test sources and capability manifests into the
//! engine status report, and serialize it as JSON for `site/status/`.

use repo_rules::capabilities::{self, Assumption, Capability, Reference};
use repo_rules::test_descriptions::TestSource;
use repo_rules::validation_store::{ValidationCurvePoint, ValidationManifest, ValidationReference};

use crate::libtest_output::{Status, TestResult};

#[cfg(test)]
pub use crate::report_json::escape;
pub use crate::report_json::to_json;

/// Everything known about one crate before joining.
#[derive(Default)]
pub struct CrateInput {
    pub name: String,
    pub description: String,
    /// Dependencies that are other crates in this workspace.
    pub workspace_dependencies: Vec<String>,
    /// Dependencies fetched from a registry or git: the zero-dependency claim.
    pub external_dependencies: Vec<String>,
    pub results: Vec<TestResult>,
    /// Test sources per binary target (`src/lib.rs`, `tests/analysis.rs`).
    pub sources: Vec<(String, Vec<TestSource>)>,
    pub capabilities: Vec<Capability>,
    /// Real-world validation manifests declared under `validation/*.toml`.
    pub validations: Vec<ValidationManifest>,
    /// `cargo test` produced no results because the crate failed to build.
    pub build_failed: bool,
}

/// Build identity stamped at the top of the page.
pub struct Build {
    pub commit: String,
    pub committed_at: String,
    pub generated_at: String,
    pub repository: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Test {
    pub id: String,
    pub krate: String,
    /// `float::tests`, or `tests/analysis` for an integration test.
    pub module: String,
    pub name: String,
    pub description: Option<String>,
    pub status: Status,
    /// Path from the repository root, when the source was found.
    pub file: Option<String>,
    pub line: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CapabilityReport {
    pub krate: String,
    pub name: String,
    pub description: String,
    pub demo: Option<String>,
    /// `passing`, `failing` or `untested`.
    pub status: &'static str,
    pub tests: Vec<String>,
    /// `proves` entries that matched no test at all.
    pub unmatched: Vec<String>,
    /// The model card, copied from the manifest.
    pub model: Option<String>,
    pub assumptions: Vec<Assumption>,
    pub valid_range: Option<String>,
    pub references: Vec<Reference>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CrateReport {
    pub name: String,
    pub description: String,
    pub workspace_dependencies: Vec<String>,
    pub external_dependencies: Vec<String>,
    pub passed: usize,
    pub failed: usize,
    pub ignored: usize,
    pub build_failed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RealismDemoReport {
    pub slug: String,
    pub title: String,
    pub flip: f64,
    pub floor_flip: Option<f64>,
    pub detail_energy: Option<f64>,
    pub floor_detail_energy: Option<f64>,
    pub temporal_stability: Option<f64>,
    pub floor_temporal_stability: Option<f64>,
    pub clipped: f64,
    pub crushed: f64,
    pub untextured: f64,
    pub unlit: f64,
    pub constant_ambient: f64,
    pub texture_repetition: f64,
    pub cg_flags: Vec<String>,
    pub lights_without_shadow: usize,
    pub floating_objects: usize,
    pub luminance_median: f64,
    pub luminance_in_range: bool,
    pub reference_width: u32,
    pub reference_height: u32,
    pub reference_samples: u32,
    pub capture_mode: String,
    pub passed: bool,
    pub live_image: Option<String>,
    pub reference_image: Option<String>,
    pub heatmap_image: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ValidationReport {
    pub id: String,
    pub krate: String,
    pub title: String,
    pub quantity: String,
    pub unit: String,
    pub published: Option<f64>,
    pub dataset: Option<String>,
    pub measured: f64,
    pub error: f64,
    pub metric: String,
    pub tolerance: f64,
    pub level: String,
    pub kind: String,
    /// `passed`, `failed`, or `ignored`.
    pub status: &'static str,
    pub within_tolerance: bool,
    pub references: Vec<ValidationReference>,
    pub proves: String,
    pub note: Option<String>,
    pub curve: Vec<ValidationCurvePoint>,
}

pub struct Report {
    pub crates: Vec<CrateReport>,
    pub capabilities: Vec<CapabilityReport>,
    pub tests: Vec<Test>,
    pub realism: Vec<RealismDemoReport>,
    pub validation: Vec<ValidationReport>,
}

/// Split a libtest path into (module, name), placing integration tests
/// under `tests/<file>` so they never collide with a unit `tests` module.
fn module_and_name(result: &TestResult) -> (String, String) {
    let (module, name) = match result.path.rsplit_once("::") {
        Some((m, n)) => (m.to_string(), n.to_string()),
        None => (String::new(), result.path.clone()),
    };
    if let Some(file) = result.target.strip_prefix("tests/") {
        let bin = format!("tests/{}", file.trim_end_matches(".rs"));
        let module = if module.is_empty() {
            bin
        } else {
            format!("{bin}::{module}")
        };
        return (module, name);
    }
    (module, name)
}

/// A doc-test line reads `crates/x/src/lib.rs - item::path (line 16)`; the
/// item is empty for crate-level docs.
fn doc_test(krate: &str, result: &TestResult) -> Test {
    let (file, rest) = result
        .path
        .split_once(" - ")
        .unwrap_or((result.path.as_str(), ""));
    let (item, line) = match rest.rsplit_once("(line ") {
        Some((item, n)) => (item.trim(), n.trim_end_matches(')').parse().ok()),
        None => (rest.trim(), None),
    };
    let description = if item.is_empty() {
        "The crate-level documentation example compiles and runs as written.".to_string()
    } else {
        format!("The documentation example for `{item}` compiles and runs as written.")
    };
    let item = if item.is_empty() { "crate docs" } else { item };
    let short = file.rsplit('/').next().unwrap_or(file);
    let name = match line {
        Some(n) => format!("{item} ({short}:{n})"),
        None => format!("{item} ({short})"),
    };
    Test {
        id: format!("{krate}::doc::{name}"),
        krate: krate.to_string(),
        module: "doc".to_string(),
        name,
        description: Some(description),
        status: result.status,
        file: Some(file.to_string()),
        line,
    }
}

fn join_crate_tests(input: &CrateInput) -> Vec<Test> {
    let mut crate_tests = Vec::with_capacity(input.results.len());
    for result in &input.results {
        if result.target == "doc" {
            crate_tests.push(doc_test(&input.name, result));
            continue;
        }
        let (module, name) = module_and_name(result);
        let source = input
            .sources
            .iter()
            .find(|(target, _)| *target == result.target)
            .and_then(|(_, sources)| sources.iter().find(|s| s.path == result.path));
        crate_tests.push(Test {
            id: format!(
                "{}::{}{}",
                input.name,
                if module.is_empty() {
                    String::new()
                } else {
                    format!("{module}::")
                },
                name
            ),
            krate: input.name.clone(),
            module,
            name,
            description: source.and_then(|s| s.description.clone()),
            status: result.status,
            file: source.map(|s| format!("crates/{}/{}", input.name, s.file)),
            line: source.map(|s| s.line),
        });
    }
    crate_tests
}

fn join_crate_capabilities(input: &CrateInput, crate_tests: &[Test]) -> Vec<CapabilityReport> {
    input
        .capabilities
        .iter()
        .map(|cap| {
            let mut ids = Vec::new();
            let mut unmatched = Vec::new();
            for pattern in &cap.proves {
                let before = ids.len();
                for t in crate_tests {
                    if capabilities::proves(pattern, &t.module, &t.name) && !ids.contains(&t.id) {
                        ids.push(t.id.clone());
                    }
                }
                if ids.len() == before {
                    unmatched.push(pattern.clone());
                }
            }
            let proving: Vec<&Test> = crate_tests.iter().filter(|t| ids.contains(&t.id)).collect();
            let status = if proving.iter().any(|t| t.status == Status::Failed) {
                "failing"
            } else if proving.iter().any(|t| t.status == Status::Passed) {
                "passing"
            } else {
                "untested"
            };
            CapabilityReport {
                krate: input.name.clone(),
                name: cap.name.clone(),
                description: cap.description.clone(),
                demo: cap.demo.clone(),
                status,
                tests: ids,
                unmatched,
                model: cap.model.clone(),
                assumptions: cap.assumptions.clone(),
                valid_range: cap.valid_range.clone(),
                references: cap.references.clone(),
            }
        })
        .collect()
}

fn join_crate_validations(input: &CrateInput, crate_tests: &[Test]) -> Vec<ValidationReport> {
    input
        .validations
        .iter()
        .map(|v| {
            let matching: Vec<&Test> = crate_tests
                .iter()
                .filter(|t| capabilities::proves(&v.proves, &t.module, &t.name))
                .collect();
            let status = if matching.iter().any(|t| t.status == Status::Failed) {
                "failed"
            } else if matching.iter().any(|t| t.status == Status::Passed) {
                "passed"
            } else {
                "ignored"
            };
            let dataset = v
                .dataset
                .as_ref()
                .map(|rel| format!("crates/{}/validation/{rel}", input.name));
            ValidationReport {
                id: v.id.clone(),
                krate: input.name.clone(),
                title: v.title.clone(),
                quantity: v.quantity.clone(),
                unit: v.unit.clone(),
                published: v.published,
                dataset,
                measured: v.measured,
                error: v.error_value(),
                metric: v.metric.as_str().to_string(),
                tolerance: v.tolerance,
                level: v.level.as_str().to_string(),
                kind: v.kind.as_str().to_string(),
                status,
                within_tolerance: v.within_tolerance(),
                references: v.references.clone(),
                proves: v.proves.clone(),
                note: v.note.clone(),
                curve: v.curve.clone(),
            }
        })
        .collect()
}

fn crate_summary(input: &CrateInput, crate_tests: &[Test]) -> CrateReport {
    let count = |s: Status| crate_tests.iter().filter(|t| t.status == s).count();
    CrateReport {
        name: input.name.clone(),
        description: input.description.clone(),
        workspace_dependencies: input.workspace_dependencies.clone(),
        external_dependencies: input.external_dependencies.clone(),
        passed: count(Status::Passed),
        failed: count(Status::Failed),
        ignored: count(Status::Ignored),
        build_failed: input.build_failed,
    }
}

pub fn join(inputs: &[CrateInput]) -> Report {
    let mut crates = Vec::new();
    let mut capabilities = Vec::new();
    let mut tests = Vec::new();
    let mut validation = Vec::new();
    for input in inputs {
        let crate_tests = join_crate_tests(input);
        capabilities.extend(join_crate_capabilities(input, &crate_tests));
        validation.extend(join_crate_validations(input, &crate_tests));
        crates.push(crate_summary(input, &crate_tests));
        tests.extend(crate_tests);
    }
    Report {
        crates,
        capabilities,
        tests,
        realism: Vec::new(),
        validation,
    }
}

/// One line per `proves` entry that matched no test, naming the crate, the
/// capability and the entry, e.g. ``simbiguity-circuits capability `Probes`
/// proves `site/test/ac.test.js`, which matched no test``.
///
/// An empty list means every capability on the status page is backed by the
/// tests it claims; site-report refuses to publish otherwise.
pub fn unmatched_proves(report: &Report) -> Vec<String> {
    report
        .capabilities
        .iter()
        .flat_map(|cap| {
            cap.unmatched.iter().map(|pattern| {
                format!(
                    "{} capability `{}` proves `{pattern}`, which matched no test",
                    cap.krate, cap.name
                )
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
