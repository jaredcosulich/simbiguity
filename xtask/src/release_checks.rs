//! Pure release pre-flight checks, CLI argument parsing, and git/file helpers
//! used by `xtask/src/release.rs`.

use std::fs;
use std::path::Path;
use std::process::Command;

use repo_rules::{json, publish as publish_rules};

/// The version to release and whether `--dry-run` was given. The version
/// is the first argument that is not a `--flag`, in any position.
pub fn parse_args(args: &[String]) -> Result<(String, bool), String> {
    let dry_run = args.iter().any(|a| a == "--dry-run");
    let version = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .ok_or("usage: release <version> [--dry-run]")?;
    Ok((version.clone(), dry_run))
}

/// A file at the repo root as text, or which file could not be read.
pub(crate) fn read(root: &Path, file: &str) -> Result<String, String> {
    fs::read_to_string(root.join(file)).map_err(|e| format!("reading {file}: {e}"))
}

/// Refuses unless the manifest's `[workspace.package]` version is
/// `version`: every crate shares it, so it must be bumped before tagging.
pub fn check_workspace_version(manifest: &str, version: &str) -> Result<(), String> {
    let current = workspace_version(manifest).ok_or("no version in [workspace.package]")?;
    if current != version {
        return Err(format!(
            "Cargo.toml says {current}, not {version}: bump [workspace.package] version first"
        ));
    }
    Ok(())
}

/// Refuses when any public-API listing is out of date (`stale` holds one
/// line per crate, from `repo_rules::public_api::differences`), so the
/// changelog is written against the API actually being released.
pub fn check_listings_current(stale: &[String]) -> Result<(), String> {
    if stale.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the public-API listings are out of date (run `cargo run -p xtask -- public-api`, \
         review the diff and note it in CHANGELOG.md):\n  {}",
        stale.join("\n  ")
    ))
}

/// Refuses when any publishable manifest violates crates.io publish rules or
/// any crate README is missing or out of date.
pub fn check_publish_ready(root: &Path, version: &str) -> Result<(), String> {
    let (_ws_ver, packages) =
        publish_rules::load_workspace_packages(root).map_err(|e| e.to_string())?;
    let violations = publish_rules::metadata_violations(&packages, version);
    if !violations.is_empty() {
        return Err(format!(
            "manifests are not ready to publish to crates.io:\n  {}",
            violations.join("\n  ")
        ));
    }
    let stale_readmes = publish_rules::crate_readme_diffs(root).map_err(|e| e.to_string())?;
    if !stale_readmes.is_empty() {
        return Err(format!(
            "crate READMEs are out of date (run `cargo run -p xtask -- crate-readmes`):\n  {}",
            stale_readmes.join("\n  ")
        ));
    }
    Ok(())
}

/// Reads the primary branch name from `.codeyam/editor.json`'s
/// `audit.branchBaseRef`, falling back to `"main"` when absent or unreadable.
pub fn primary_branch(root: &Path) -> String {
    let Ok(text) = fs::read_to_string(root.join(".codeyam/editor.json")) else {
        return "main".to_string();
    };
    let Ok(parsed) = json::parse(&text) else {
        return "main".to_string();
    };
    parsed
        .get("audit")
        .and_then(|audit| audit.get("branchBaseRef"))
        .and_then(json::Json::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("main")
        .to_string()
}

/// Refuses when the current git branch is the primary branch so a release
/// snapshot is prepared on `release-<version>` and finalized with its PR
/// rather than needing a separate finalize on the primary branch.
pub fn check_release_branch(root: &Path, version: &str) -> Result<(), String> {
    let primary = primary_branch(root);
    let current = git(root, &["rev-parse", "--abbrev-ref", "HEAD"])?
        .trim()
        .to_string();
    if current == primary {
        return Err(format!(
            "refusing to run `release` on primary branch `{primary}`: \
             switch to `release-{version}`, run `cargo run -p xtask -- release {version}` there, \
             then push, open a PR, merge into `{primary}`, and tag after the merge \
             (pass `--dry-run` to preview checks on `{primary}`)"
        ));
    }
    Ok(())
}

/// Refuses when the working tree has uncommitted changes (the tag would
/// not describe them) or when `tag` already exists.
pub fn check_tree_ready(root: &Path, tag: &str) -> Result<(), String> {
    let status = git(root, &["status", "--porcelain"])?;
    if !status.trim().is_empty() {
        return Err("the working tree has uncommitted changes: commit them first".into());
    }
    if !git(root, &["tag", "--list", tag])?.trim().is_empty() {
        return Err(format!("tag {tag} already exists"));
    }
    Ok(())
}

/// `MAJOR.MINOR.PATCH` as three numbers, or why it isn't.
pub fn parse_semver(v: &str) -> Result<(u64, u64, u64), String> {
    let parts: Vec<&str> = v.split('.').collect();
    let [major, minor, patch] = parts.as_slice() else {
        return Err(format!("`{v}` is not MAJOR.MINOR.PATCH"));
    };
    let num = |s: &str| {
        s.parse::<u64>()
            .map_err(|_| format!("`{v}` is not MAJOR.MINOR.PATCH"))
    };
    Ok((num(major)?, num(minor)?, num(patch)?))
}

/// The `version = "…"` in the manifest's `[workspace.package]` table.
pub fn workspace_version(manifest: &str) -> Option<String> {
    let mut in_table = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_table = line == "[workspace.package]";
            continue;
        }
        if in_table {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim() == "version" {
                    return Some(value.trim().trim_matches('"').to_string());
                }
            }
        }
    }
    None
}

/// The body of the changelog's `## [<version>]` section, which must say
/// something: a release with no notes is refused.
pub fn changelog_section(changelog: &str, version: &str) -> Result<String, String> {
    let heading = format!("## [{version}]");
    let mut lines = changelog.lines();
    if !lines.any(|l| l.starts_with(&heading)) {
        return Err(format!("CHANGELOG.md has no `{heading}` section"));
    }
    let body: Vec<&str> = lines.take_while(|l| !l.starts_with("## ")).collect();
    let text = body.join("\n").trim().to_string();
    if text.is_empty() {
        return Err(format!("CHANGELOG.md's `{heading}` section is empty"));
    }
    Ok(text)
}

pub(crate) fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|e| format!("running git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
