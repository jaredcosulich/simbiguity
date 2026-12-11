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
    assert!(String::from_utf8_lossy(&out.stderr)
        .contains("usage: cargo run -p xtask -- [site-report|bench]"));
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
