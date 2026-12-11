use super::*;

fn module(path: &[&str]) -> Vec<String> {
    path.iter().map(|s| s.to_string()).collect()
}

// A test inside an inline tests module gets its module path, line and comment.
#[test]
fn finds_a_commented_test_in_an_inline_module() {
    let src = "\
pub fn clamp() {}

#[cfg(test)]
mod tests {
    use super::*;

    // Clamp keeps a value
    // inside its range.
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

// Attributes between the comment and the test do not hide the comment.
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

// A test with no comment has no description, and module docs are not one.
#[test]
fn uncommented_test_has_no_description() {
    // One `\n`-joined line per fixture line, so the repo-wide description
    // guard below does not read this fixture's `#[test]` as a real test.
    let src = concat!("//! Module docs.\n", "#[test]\n", "fn bare() {}\n");
    let (tests, _) = scan_source(src, &[], "src/lib.rs");
    assert_eq!(tests[0].description, None);
}

// Leaving an inline module returns later tests to the outer module.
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

// Out-of-line modules are reported for the walk, with any path attribute.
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

// A path attribute applies only to the item right after it.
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

// Declaration parsing understands visibility and rejects non-modules.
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

// Braces in strings, char literals and comments do not count.
#[test]
fn brace_delta_ignores_literals_and_comments() {
    assert_eq!(brace_delta("fn a() {"), 1);
    assert_eq!(brace_delta("}"), -1);
    assert_eq!(brace_delta("let s = \"{{\\\"\"; // }"), 0);
    assert_eq!(brace_delta("let c = '{'; let q = '\\''; f::<'a>() {"), 1);
}

// The walk follows mod declarations into flat, nested and path-attribute files.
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

// A root file that does not exist yields no tests rather than an error.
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

// The guard rejects a missing description and the bulk placeholder (alone or
// tacked onto a real sentence), and accepts a real one.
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

// Every test in the repo (each engine crate, repo-rules and xtask) has a real
// description, because those comments are published on the status page.
// A new test with no comment, or with the placeholder, fails here with its
// file and line.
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
