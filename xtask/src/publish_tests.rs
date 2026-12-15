//! Tests for `xtask publish`, `xtask publish-order`, `xtask crate-readmes`,
//! and the publish-readiness gate in `xtask release`.

use std::fs;
use std::path::PathBuf;

use crate::publish;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn scratch_workspace(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("xtask-publish-{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("crates/simbiguity-math/src")).expect("create math crate");
    fs::write(
        dir.join("Cargo.toml"),
        "[workspace.package]\nversion = \"0.3.0\"\nrepository = \"https://example.com/simbiguity\"\n",
    )
    .expect("write root manifest");
    fs::write(
        dir.join("crates/simbiguity-math/Cargo.toml"),
        r#"[package]
name = "simbiguity-math"
description = "Math primitives."
license.workspace = true
repository.workspace = true
readme = "README.md"
keywords = ["math", "simulation"]
categories = ["mathematics", "no-std"]
include = ["src/**", "Cargo.toml", "README.md"]

[package.metadata.docs.rs]
features = ["std"]
"#,
    )
    .expect("write crate manifest");
    fs::write(
        dir.join("crates/simbiguity-math/src/lib.rs"),
        "//! Deterministic vectors and matrices.\n",
    )
    .expect("write lib.rs");
    dir
}

/// Given a 5-crate publish order where the first 3 versions are already on
/// crates.io, `next_to_publish` returns only the remaining 2 starting at the
/// 4th crate, and handles empty or fully-published inputs cleanly.
#[test]
fn next_to_publish_skips_versions_already_uploaded() {
    let order = strings(&["a", "b", "c", "d", "e"]);
    let uploaded = strings(&["a", "b", "c"]);
    let remaining = publish::next_to_publish(&order, &uploaded);
    assert_eq!(remaining.len(), 2);
    assert_eq!(remaining, strings(&["d", "e"]));

    // Nothing uploaded yet -> full order preserved.
    assert_eq!(publish::next_to_publish(&order, &[]), order);

    // Non-contiguous upload still preserves topological order for the remainder.
    assert_eq!(
        publish::next_to_publish(&order, &strings(&["a", "c", "e"])),
        strings(&["b", "d"])
    );

    // Everything uploaded -> empty remainder.
    assert!(publish::next_to_publish(&order, &order).is_empty());
}

/// `parse_publish_args` accepts no flags or `--dry-run` and refuses unknown
/// flags with a usage hint.
#[test]
fn parse_publish_args_accepts_empty_and_dry_run_and_rejects_unknown() {
    assert_eq!(publish::parse_publish_args(&[]), Ok(false));
    assert_eq!(
        publish::parse_publish_args(&strings(&["--dry-run"])),
        Ok(true)
    );
    let err = publish::parse_publish_args(&strings(&["--force"])).unwrap_err();
    assert!(err.contains("unknown argument `--force`"), "{err}");
    assert!(err.contains("usage: publish"), "{err}");
}

/// Stderr classifiers recognize HTTP 429 rate-limit messages, parse
/// `Retry-After` delays (clamped to safe bounds), and recognize already-uploaded
/// crate version responses.
#[test]
fn rate_limit_and_already_uploaded_detectors_classify_stderr() {
    assert!(publish::is_rate_limited(
        "error: status 429 Too Many Requests"
    ));
    assert!(publish::is_rate_limited(
        "You have published too many new crates in a short period of time. Please try again after..."
    ));
    assert!(publish::is_rate_limited("API rate limit exceeded"));
    assert!(!publish::is_rate_limited(
        "error: failed to verify package tarball"
    ));

    assert_eq!(publish::rate_limit_wait_secs("Retry-After: 120"), 120);
    assert_eq!(publish::rate_limit_wait_secs("retry-after: 2"), 5); // clamped lower bound
    assert_eq!(publish::rate_limit_wait_secs("retry-after: 9999"), 900); // clamped upper bound
    assert_eq!(publish::rate_limit_wait_secs("429 Too Many Requests"), 60); // default fallback

    assert!(publish::is_already_uploaded(
        "error: crate version `0.3.0` is already uploaded"
    ));
    assert!(publish::is_already_uploaded(
        "error: simbiguity-math@0.3.0 already exists on crates.io"
    ));
    assert!(!publish::is_already_uploaded("error: network timeout"));
}

/// `print_order` and `crate_readmes` succeed on a valid scratch workspace, and
/// `crate_readmes` creates the missing README and is idempotent on re-run.
#[test]
fn print_order_and_crate_readmes_succeed_on_scratch_workspace() {
    let dir = scratch_workspace("order-and-readme");
    publish::print_order(&dir).expect("print_order succeeds");

    assert!(!dir.join("crates/simbiguity-math/README.md").exists());
    publish::crate_readmes(&dir).expect("crate_readmes creates README");
    assert!(dir.join("crates/simbiguity-math/README.md").is_file());
    publish::crate_readmes(&dir).expect("crate_readmes is idempotent");

    let _ = fs::remove_dir_all(&dir);
}

/// `publish::run` refuses unknown CLI arguments and refuses a workspace whose
/// manifests violate publish rules before invoking Cargo.
#[test]
fn publish_run_rejects_invalid_args_and_broken_manifests() {
    let dir = scratch_workspace("run-checks");
    let bad_arg = publish::run(&dir, &strings(&["--bogus"])).unwrap_err();
    assert!(bad_arg.contains("unknown argument"), "{bad_arg}");

    // Break manifest by removing description & metadata.
    fs::write(
        dir.join("crates/simbiguity-math/Cargo.toml"),
        "[package]\nname = \"simbiguity-math\"\n",
    )
    .expect("break manifest");
    let err = publish::run(&dir, &strings(&["--dry-run"])).unwrap_err();
    assert!(
        err.contains("cannot publish until manifest violations are fixed"),
        "{err}"
    );
    assert!(err.contains("simbiguity-math"), "{err}");

    let _ = fs::remove_dir_all(&dir);
}
