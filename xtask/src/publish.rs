//! Crates.io publishing automation and per-crate README generation.
//!
//! ```text
//! cargo run -p xtask -- publish-order
//! cargo run -p xtask -- publish [--dry-run]
//! cargo run -p xtask -- crate-readmes
//! ```
//!
//! `publish` computes the topological dependency order directly from the
//! workspace manifests, checks crates.io's sparse index via `cargo info` to
//! skip any `crate@version` already uploaded, waits for each newly published
//! crate to appear in the index before publishing its dependants, and backs
//! off and retries on HTTP 429 rate-limit responses.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

use repo_rules::publish as publish_rules;

const DEFAULT_RATE_LIMIT_WAIT_SECS: u64 = 60;
const INDEX_POLL_INTERVAL_SECS: u64 = 5;
const INDEX_POLL_MAX_ATTEMPTS: usize = 24;
const MAX_RATE_LIMIT_RETRIES: usize = 60;

/// Prints the computed topological publish order for all publishable crates,
/// one crate name per line.
pub fn print_order(root: &Path) -> Result<(), String> {
    let (_version, packages) =
        publish_rules::load_workspace_packages(root).map_err(|e| e.to_string())?;
    let order = publish_rules::workspace_publish_order(&packages).map_err(|e| e.to_string())?;
    for name in order {
        println!("{name}");
    }
    Ok(())
}

/// Regenerates `crates/<name>/README.md` for every publishable crate.
pub fn crate_readmes(root: &Path) -> Result<(), String> {
    let changed = publish_rules::write_crate_readmes(root).map_err(|e| e.to_string())?;
    if changed == 0 {
        eprintln!("crate-readmes: all crate READMEs are already up to date");
    } else {
        eprintln!("crate-readmes: updated {changed} crate README(s)");
    }
    Ok(())
}

/// Returns the crates from `order` that are not yet present in
/// `already_published`, preserving topological publish order.
pub fn next_to_publish(order: &[String], already_published: &[String]) -> Vec<String> {
    let done: BTreeSet<&str> = already_published.iter().map(String::as_str).collect();
    order
        .iter()
        .filter(|name| !done.contains(name.as_str()))
        .cloned()
        .collect()
}

/// Parses arguments for `xtask publish [--dry-run]`, returning `true` when
/// `--dry-run` is present.
pub fn parse_publish_args(args: &[String]) -> Result<bool, String> {
    let mut dry_run = false;
    for arg in args {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            other => {
                return Err(format!(
                    "unknown argument `{other}` (usage: publish [--dry-run])"
                ))
            }
        }
    }
    Ok(dry_run)
}

/// Detects a crates.io HTTP 429 / rate-limit refusal in `cargo publish` stderr.
pub fn is_rate_limited(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("429")
        || lower.contains("too many requests")
        || lower.contains("rate limit")
        || lower.contains("please try again after")
}

/// Detects a crates.io response stating the crate version is already uploaded.
pub fn is_already_uploaded(stderr: &str) -> bool {
    stderr.contains("already exists on crates.io")
        || (stderr.contains("crate version") && stderr.contains("is already uploaded"))
}

/// Extracts a retry wait duration in seconds from crates.io's stderr text if
/// present, otherwise falls back to [`DEFAULT_RATE_LIMIT_WAIT_SECS`].
pub fn rate_limit_wait_secs(stderr: &str) -> u64 {
    let lower = stderr.to_ascii_lowercase();
    if let Some(pos) = lower.find("retry-after") {
        let tail = &lower[pos..];
        if let Some(secs) = first_number(tail) {
            return secs.clamp(5, 900);
        }
    }
    DEFAULT_RATE_LIMIT_WAIT_SECS
}

fn first_number(s: &str) -> Option<u64> {
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let digits: String = s[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// Runs `xtask publish [--dry-run]`: validates publish metadata, computes the
/// dependency order, and either verifies packaging (`--dry-run`) or publishes
/// each unpublished crate to crates.io in order.
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let dry_run = parse_publish_args(args)?;
    let (version, packages) =
        publish_rules::load_workspace_packages(root).map_err(|e| e.to_string())?;

    let violations = publish_rules::metadata_violations(&packages, &version);
    if !violations.is_empty() {
        return Err(format!(
            "cannot publish until manifest violations are fixed:\n  {}",
            violations.join("\n  ")
        ));
    }

    let order = publish_rules::workspace_publish_order(&packages).map_err(|e| e.to_string())?;
    if dry_run {
        return run_dry_run(root, &version, &order);
    }

    let already_published = collect_already_published(root, &version, &order);
    let pending = next_to_publish(&order, &already_published);
    eprintln!(
        "publish: {}/{} already on crates.io; {} remaining for {version}",
        already_published.len(),
        order.len(),
        pending.len()
    );

    for (idx, name) in pending.iter().enumerate() {
        eprintln!(
            "publish: [{}/{}] uploading {name}@{version}...",
            idx + 1,
            pending.len()
        );
        publish_one_with_retry(root, name, &version)?;
        wait_for_index(root, name, &version)?;
    }
    eprintln!(
        "publish: all {} crates at {version} are published",
        order.len()
    );
    Ok(())
}

fn run_dry_run(root: &Path, version: &str, order: &[String]) -> Result<(), String> {
    eprintln!(
        "publish: dry run for {} publishable crates at {version}",
        order.len()
    );
    for (idx, name) in order.iter().enumerate() {
        eprintln!("  {:2}/{} {name}@{version}", idx + 1, order.len());
    }
    run_cargo_package(root, order)
}

fn collect_already_published(root: &Path, version: &str, order: &[String]) -> Vec<String> {
    order
        .iter()
        .filter(|name| is_version_published(root, name, version))
        .cloned()
        .collect()
}

fn cargo_bin() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".into())
}

fn run_cargo_package(root: &Path, order: &[String]) -> Result<(), String> {
    let mut cmd = Command::new(cargo_bin());
    cmd.current_dir(root).args(["package", "--locked"]);
    for name in order {
        cmd.args(["-p", name]);
    }
    let status = cmd
        .status()
        .map_err(|e| format!("running cargo package --locked: {e}"))?;
    if !status.success() {
        return Err(format!("cargo package --locked exited with {status}"));
    }
    Ok(())
}

/// Asks Cargo's sparse-index lookup (`cargo info <name>@<version>`) whether
/// `name@version` is already available on crates.io.
fn is_version_published(root: &Path, name: &str, version: &str) -> bool {
    let spec = format!("{name}@{version}");
    Command::new(cargo_bin())
        .current_dir(root)
        .args(["info", &spec, "--registry", "crates-io"])
        .output()
        .is_ok_and(|out| out.status.success())
}

fn publish_one_with_retry(root: &Path, name: &str, version: &str) -> Result<(), String> {
    for attempt in 1..=MAX_RATE_LIMIT_RETRIES {
        let out = Command::new(cargo_bin())
            .current_dir(root)
            .args(["publish", "-p", name, "--locked"])
            .output()
            .map_err(|e| format!("running cargo publish -p {name}: {e}"))?;
        if out.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        if is_already_uploaded(&stderr) {
            eprintln!("publish: {name}@{version} already uploaded, skipping");
            return Ok(());
        }
        if is_rate_limited(&stderr) && attempt < MAX_RATE_LIMIT_RETRIES {
            let wait = rate_limit_wait_secs(&stderr);
            eprintln!(
                "publish: rate-limited uploading {name}@{version} (attempt {attempt}/{MAX_RATE_LIMIT_RETRIES}); sleeping {wait}s"
            );
            thread::sleep(Duration::from_secs(wait));
            continue;
        }
        return Err(format!(
            "cargo publish -p {name} --locked failed:\n{}",
            stderr.trim()
        ));
    }
    Err(format!(
        "exhausted {MAX_RATE_LIMIT_RETRIES} retries publishing {name}@{version}"
    ))
}

fn wait_for_index(root: &Path, name: &str, version: &str) -> Result<(), String> {
    for _ in 0..INDEX_POLL_MAX_ATTEMPTS {
        if is_version_published(root, name, version) {
            return Ok(());
        }
        thread::sleep(Duration::from_secs(INDEX_POLL_INTERVAL_SECS));
    }
    Err(format!(
        "timed out waiting for {name}@{version} to appear in the crates.io index"
    ))
}

#[cfg(test)]
#[path = "publish_tests.rs"]
mod tests;
