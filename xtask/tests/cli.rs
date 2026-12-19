//! The xtask binary's command line, run as a subprocess.

use std::process::Command;

fn xtask(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .output()
        .expect("xtask runs")
}

/// Invoking `xtask` with no subcommand exits non-zero and prints the usage
/// line to stderr.
#[test]
fn no_subcommand_prints_usage() {
    let out = xtask(&[]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("usage: cargo run -p xtask -- [site-report|bench]"));
    assert!(stderr.contains("browser-bench"));
    assert!(stderr.contains("timing-survey"));
}

/// Invoking `xtask` with an unknown subcommand exits non-zero and prints the
/// usage hint to stderr.
#[test]
fn unknown_subcommand_prints_usage() {
    let out = xtask(&["build-everything"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("usage:"));
}

/// Passing an invalid flag to `xtask site-report` exits non-zero and prints
/// the `site-report:` prefixed error message to stderr.
#[test]
fn site_report_error_fails_the_command() {
    let out = xtask(&["site-report", "--bogus"]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("site-report: unknown argument `--bogus`")
    );
}

/// Invoking `xtask shader-parity-ref` prints valid Rust reference JSON on
/// success and exits non-zero with a prefixed error on an unknown target.
#[test]
fn shader_parity_ref_subcommand_outputs_json_and_reports_errors() {
    let ok = xtask(&[
        "shader-parity-ref",
        "shadow-filter",
        "--size",
        "8",
        "--frames",
        "0",
    ]);
    assert!(ok.status.success());
    let stdout = String::from_utf8_lossy(&ok.stdout);
    assert!(stdout.contains("\"target\":\"shadow-filter\""));
    assert!(stdout.contains("\"size\":8"));

    let bad = xtask(&["shader-parity-ref", "unknown"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("shader-parity-ref: unknown"));
}
