use super::*;

fn module(path: &[&str]) -> Vec<String> {
    path.iter().map(|s| s.to_string()).collect()
}

/// Plain `//` comments do not count as a test description; only `///` doc
/// comments are captured for the status page.
#[test]
fn plain_comment_is_not_a_test_description() {
    // One `\n`-joined line per fixture line, so the repo-wide description
    // guard below does not read these fixture `#[test]` lines as real tests.
    let src = concat!(
        "// A normal comment.\n",
        "#[test]\n",
        "fn normal_comment() {}\n",
        "\n",
        "/// A doc comment.\n",
        "#[test]\n",
        "fn doc_comment() {}\n",
    );
    let (tests, _) = scan_source(src, &[], "src/lib.rs");
    assert_eq!(tests[0].description, None);
    assert_eq!(tests[1].description.as_deref(), Some("A doc comment."));
}

/// A test inside an inline `mod tests` block receives its full module path,
/// line number, and joined `///` doc comment.
#[test]
fn finds_a_commented_test_in_an_inline_module() {
    let src = "\
pub fn clamp() {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clamp keeps a value
    /// inside its range.
    #[test]
    fn clamps() {
        assert!(true);
    }
}
";
    let (tests, children) = scan_source(src, &module(&["float"]), "src/float.rs");
    assert!(children.is_empty());
    assert_eq!(
        tests,
        vec![TestSource {
            path: "float::tests::clamps".into(),
            file: "src/float.rs".into(),
            line: 10,
            description: Some("Clamp keeps a value inside its range.".into()),
        }]
    );
}

/// Attributes such as `#[should_panic]` placed between the `///` doc comment
/// and `#[test]` do not hide the test description.
#[test]
fn comment_above_skips_other_attributes() {
    let src = "\
/// Dividing by zero panics.
#[should_panic]
#[test]
#[ignore]
fn divides() {}
";
    let (tests, _) = scan_source(src, &[], "tests/a.rs");
    assert_eq!(
        tests[0].description.as_deref(),
        Some("Dividing by zero panics.")
    );
    assert_eq!(tests[0].path, "divides");
}

/// A test with no `///` doc comment reports no description, and outer `//!`
/// module documentation is never mistaken for one.
#[test]
fn uncommented_test_has_no_description() {
    // One `\n`-joined line per fixture line, so the repo-wide description
    // guard below does not read this fixture's `#[test]` as a real test.
    let src = concat!("//! Module docs.\n", "#[test]\n", "fn bare() {}\n");
    let (tests, _) = scan_source(src, &[], "src/lib.rs");
    assert_eq!(tests[0].description, None);
}

/// Leaving an inline `mod` block restores the enclosing module path for later
/// tests even when braces appear inside string or char literals.
#[test]
fn inline_module_closes_at_its_brace() {
    let src = concat!(
        "mod inner {\n",
        "    #[test]\n",
        "    fn a() { let s = \"}\"; let c = '{'; }\n",
        "}\n",
        "#[test]\n",
        "fn b() {}\n",
    );
    let (tests, _) = scan_source(src, &module(&["m"]), "src/m.rs");
    let paths: Vec<&str> = tests.iter().map(|t| t.path.as_str()).collect();
    assert_eq!(paths, vec!["m::inner::a", "m::b"]);
}

/// Out-of-line `mod` declarations are reported for recursive traversal along
/// with any `#[path = "..."]` override attached to them.
#[test]
fn reports_child_modules_with_path_attributes() {
    let src = "\
pub mod netlist;
#[cfg(test)]
#[path = \"mna_tests.rs\"]
mod tests;
pub(crate) mod dsu;
";
    let (_, children) = scan_source(src, &module(&["mna"]), "src/mna.rs");
    assert_eq!(
        children,
        vec![
            ChildModule {
                name: "netlist".into(),
                module: module(&["mna", "netlist"]),
                path_attr: None
            },
            ChildModule {
                name: "tests".into(),
                module: module(&["mna", "tests"]),
                path_attr: Some("mna_tests.rs".into()),
            },
            ChildModule {
                name: "dsu".into(),
                module: module(&["mna", "dsu"]),
                path_attr: None
            },
        ]
    );
}

/// A `#[path = "..."]` attribute applies only to the immediately following
/// item and does not leak onto a later `mod` declaration.
#[test]
fn path_attribute_does_not_leak_past_its_item() {
    let src = "\
#[path = \"x.rs\"]
fn not_a_module() {}
mod later;
";
    let (_, children) = scan_source(src, &[], "src/lib.rs");
    assert_eq!(children[0].path_attr, None);
}

/// Module, function, and path-attribute parsers handle visibility qualifiers
/// and `async fn` while rejecting unrelated statements.
#[test]
fn parses_module_and_fn_declarations() {
    assert_eq!(mod_declaration("mod a;"), Some(("a".into(), false)));
    assert_eq!(
        mod_declaration("pub(crate) mod b {"),
        Some(("b".into(), true))
    );
    assert_eq!(mod_declaration("pub mod c;"), Some(("c".into(), false)));
    assert_eq!(mod_declaration("model = 3;"), None);
    assert_eq!(fn_name("pub async fn go() {"), Some("go".into()));
    assert_eq!(fn_name("let x = 1;"), None);
    assert_eq!(path_attribute("#[path = \"t.rs\"]"), Some("t.rs".into()));
    assert_eq!(path_attribute("#[test]"), None);
}

/// Brace depth accounting ignores braces inside string literals, char
/// literals, and line comments so inline module boundaries stay accurate.
#[test]
fn brace_delta_ignores_literals_and_comments() {
    assert_eq!(brace_delta("fn a() {"), 1);
    assert_eq!(brace_delta("}"), -1);
    assert_eq!(brace_delta("let s = \"{{\\\"\"; // }"), 0);
    assert_eq!(brace_delta("let c = '{'; let q = '\\''; f::<'a>() {"), 1);
}

/// Scanning a crate on disk follows flat files, nested `mod.rs` directories,
/// and `#[path]` overrides across the module tree.
#[test]
fn scan_walks_the_module_tree_on_disk() {
    let dir = std::env::temp_dir().join(format!("xtask-scan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src/deep")).unwrap();
    std::fs::write(
        dir.join("src/lib.rs"),
        "mod flat;\nmod deep;\n#[path = \"other_tests.rs\"]\nmod tests;\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/flat.rs"), "// Flat.\n#[test]\nfn f() {}\n").unwrap();
    std::fs::write(dir.join("src/deep/mod.rs"), "#[test]\nfn d() {}\n").unwrap();
    std::fs::write(dir.join("src/other_tests.rs"), "#[test]\nfn o() {}\n").unwrap();

    let found = scan(&dir, "src/lib.rs");
    let _ = std::fs::remove_dir_all(&dir);

    let got: Vec<(String, String)> = found.into_iter().map(|t| (t.path, t.file)).collect();
    assert_eq!(
        got,
        vec![
            ("flat::f".into(), "src/flat.rs".into()),
            ("deep::d".into(), "src/deep/mod.rs".into()),
            ("tests::o".into(), "src/other_tests.rs".into()),
        ]
    );
}

/// Scanning a missing root file returns an empty list rather than panicking.
#[test]
fn scan_of_a_missing_root_is_empty() {
    assert!(scan(Path::new("/nonexistent-xtask-dir"), "src/lib.rs").is_empty());
}

/// Descriptions that say nothing about the test they sit above. They were
/// once bulk-inserted to satisfy a "has a comment" check; the status page then
/// showed the same empty line dozens of times.
const PLACEHOLDER_DESCRIPTIONS: &[&str] = &["Verified test behavior"];

/// Every test binary root in one crate: `src/lib.rs` (or `src/main.rs`) plus
/// each `tests/<name>.rs` integration test.
fn test_roots(crate_dir: &Path) -> Vec<String> {
    let mut roots: Vec<String> = ["src/lib.rs", "src/main.rs"]
        .into_iter()
        .filter(|r| crate_dir.join(r).is_file())
        .map(String::from)
        .collect();
    if let Ok(entries) = std::fs::read_dir(crate_dir.join("tests")) {
        let mut integration: Vec<String> = entries
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".rs"))
            .map(|n| format!("tests/{n}"))
            .collect();
        integration.sort();
        roots.extend(integration);
    }
    roots
}

/// What is wrong with a test's description, if anything. A placeholder is
/// rejected even when it trails a real sentence, because the scanner joins the
/// whole comment block and the status page would print it.
fn description_problem(description: Option<&str>) -> Option<&'static str> {
    match description {
        None => Some("has no description"),
        Some(d) if PLACEHOLDER_DESCRIPTIONS.iter().any(|p| d.contains(p)) => {
            Some("has a placeholder description")
        }
        Some(_) => None,
    }
}

/// The description guard flags missing descriptions and bulk placeholders
/// (alone or appended to a sentence) while accepting a real learner-facing
/// description.
#[test]
fn description_problem_flags_missing_and_placeholder_text() {
    assert_eq!(description_problem(None), Some("has no description"));
    assert_eq!(
        description_problem(Some("Verified test behavior")),
        Some("has a placeholder description")
    );
    assert_eq!(
        description_problem(Some("Checks undo. Verified test behavior")),
        Some("has a placeholder description")
    );
    assert_eq!(
        description_problem(Some("Two 100 ohm resistors in series make 200 ohms.")),
        None
    );
}

/// Every test across all engine crates, `repo-rules`, and `xtask` has a real
/// `///` doc-comment description so the status page explains what each test
/// proves.
#[test]
fn every_test_in_the_repo_has_a_real_description() {
    let repo = crate::repo_root();
    let mut crate_dirs: Vec<std::path::PathBuf> = std::fs::read_dir(repo.join("crates"))
        .expect("crates/ is readable")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join("Cargo.toml").is_file())
        .collect();
    crate_dirs.sort();
    crate_dirs.push(repo.join("repo-rules"));
    crate_dirs.push(repo.join("xtask"));

    let mut scanned = 0;
    let mut problems = Vec::new();
    for dir in &crate_dirs {
        for root in test_roots(dir) {
            for test in scan(dir, &root) {
                scanned += 1;
                if let Some(problem) = description_problem(test.description.as_deref()) {
                    problems.push(format!(
                        "{}/{}:{} `{}` {problem}",
                        dir.file_name().unwrap_or_default().to_string_lossy(),
                        test.file,
                        test.line,
                        test.path,
                    ));
                }
            }
        }
    }
    assert!(
        scanned > 100,
        "scanned only {scanned} tests; walk is broken"
    );
    assert!(
        problems.is_empty(),
        "{} test(s) need a learner-facing description:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// Every `#[test]` across the workspace has a `///` doc-comment description
/// directly above it, leaving exactly zero undocumented tests.
#[test]
fn tests_without_doc_comment() {
    let repo = crate::repo_root();
    let mut crate_dirs: Vec<std::path::PathBuf> = std::fs::read_dir(repo.join("crates"))
        .expect("crates/ is readable")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join("Cargo.toml").is_file())
        .collect();
    crate_dirs.sort();
    crate_dirs.push(repo.join("repo-rules"));
    crate_dirs.push(repo.join("xtask"));

    let mut missing = Vec::new();
    for dir in &crate_dirs {
        for root in test_roots(dir) {
            for test in scan(dir, &root) {
                if test.description.is_none() {
                    missing.push(format!(
                        "{}/{}:{} `{}`",
                        dir.file_name().unwrap_or_default().to_string_lossy(),
                        test.file,
                        test.line,
                        test.path,
                    ));
                }
            }
        }
    }
    assert_eq!(
        missing.len(),
        0,
        "found {} test(s) without a `///` doc comment:\n{}",
        missing.len(),
        missing.join("\n")
    );
}

/// `scan_source` ignores `#[test]` attributes embedded inside multiline raw
/// string literals (such as source fixtures in parser unit tests).
#[test]
fn scan_source_ignores_tests_inside_raw_string_literals() {
    let src = concat!(
        "/// Real test with an embedded Rust source fixture.\n",
        "#[test]\n",
        "fn real_parser_test() {\n",
        "    let fixture = r#\"\n",
        "#[test]\n",
        "fn fake_embedded_test() {}\n",
        "\"#;\n",
        "    assert!(!fixture.is_empty());\n",
        "}\n",
    );
    let (found, _) = scan_source(src, &[], "src/lib.rs");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].path, "real_parser_test");
}
