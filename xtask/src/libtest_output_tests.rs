use super::*;

fn result(target: &str, path: &str, status: Status) -> TestResult {
    TestResult {
        target: target.to_string(),
        path: path.to_string(),
        status,
    }
}

/// Unit-test lines emitted after `Running unittests src/lib.rs` are
/// attributed to `src/lib.rs` with their pass/fail statuses preserved.
#[test]
fn unit_tests_belong_to_the_running_target() {
    let log = "\
     Running unittests src/lib.rs (target/debug/deps/simbiguity_math-1a2b)

running 2 tests
test float::tests::clamp ... ok
test float::tests::sqrt ... FAILED
";
    assert_eq!(
        parse(log),
        vec![
            result("src/lib.rs", "float::tests::clamp", Status::Passed),
            result("src/lib.rs", "float::tests::sqrt", Status::Failed),
        ]
    );
}

/// Integration-test results are attributed to their file under `tests/` so
/// capability `proves` patterns can match them by file.
#[test]
fn integration_tests_are_attributed_to_their_file() {
    let log = "\
     Running tests/analysis.rs (target/debug/deps/analysis-9f)
test ohms_law_single_resistor ... ok
";
    assert_eq!(
        parse(log),
        vec![result(
            "tests/analysis.rs",
            "ohms_law_single_resistor",
            Status::Passed
        )]
    );
}

/// A `Doc-tests` header switches the active target to `doc` until the next
/// `Running` binary header arrives.
#[test]
fn doc_tests_switch_the_target_to_doc() {
    let log = "\
   Doc-tests simbiguity_math
test crates/simbiguity-math/src/lib.rs - (line 5) ... ok
     Running unittests src/lib.rs (target/debug/deps/x-1)
test tests::after ... ok
";
    let parsed = parse(log);
    assert_eq!(parsed[0].target, "doc");
    assert_eq!(
        parsed[0].path,
        "crates/simbiguity-math/src/lib.rs - (line 5)"
    );
    assert_eq!(parsed[1].target, "src/lib.rs");
}

/// Ignored tests are recorded as `Status::Ignored` whether or not cargo
/// prints a trailing ignore reason.
#[test]
fn ignored_tests_are_recorded_with_or_without_a_reason() {
    let log = "\
test slow ... ignored
test slower ... ignored, needs a GPU
";
    let statuses: Vec<Status> = parse(log).into_iter().map(|r| r.status).collect();
    assert_eq!(statuses, vec![Status::Ignored, Status::Ignored]);
}

/// libtest's ` - should panic` suffix is stripped from the parsed test path
/// so it matches the Rust function name in source.
#[test]
fn should_panic_suffix_is_stripped() {
    let parsed = parse("test tests::rejects_zero - should panic ... ok\n");
    assert_eq!(parsed[0].path, "tests::rejects_zero");
}

/// Compiler progress lines, summary totals, stdout banners, and bench lines
/// are ignored rather than mistaken for test results.
#[test]
fn unrelated_lines_are_ignored() {
    let log = "\
   Compiling simbiguity-math v0.1.0
running 1 test
test result: ok. 1 passed; 0 failed; 0 ignored
---- tests::x stdout ----
test something weird ... bench
";
    assert!(parse(log).is_empty());
}

/// `Status::as_str` renders the exact `"passed"`, `"failed"`, and
/// `"ignored"` strings expected by the status report JSON and page.
#[test]
fn status_strings_match_the_report() {
    assert_eq!(Status::Passed.as_str(), "passed");
    assert_eq!(Status::Failed.as_str(), "failed");
    assert_eq!(Status::Ignored.as_str(), "ignored");
}

/// A `Running` target line that omits a parenthesized binary path still
/// resolves to the target file name.
#[test]
fn running_target_without_binary() {
    assert_eq!(running_target("tests/render.rs"), "tests/render.rs");
}
