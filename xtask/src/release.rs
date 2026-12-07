//! `release`: check a version is ready and tag it.
//!
//! ```text
//! cargo run -p xtask -- release 0.1.0 --dry-run   # run every check, tag nothing
//! cargo run -p xtask -- release 0.1.0             # check, then `git tag -a v0.1.0`
//! ```
//!
//! Outside programs depend on simbiguity through a git tag
//! (`tag = "v0.1.0"` in their `Cargo.toml`), so a tag is a promise. Before
//! making one, this command checks that:
//!
//! 1. the version is `MAJOR.MINOR.PATCH`;
//! 2. it is the version in the workspace `Cargo.toml` (every crate shares it);
//! 3. `CHANGELOG.md` has a non-empty `## [<version>]` section saying what
//!    changed, including every breaking change;
//! 4. the public-API listings in `api/` match the source, so the changelog
//!    was written against the API actually being released;
//! 5. the working tree is clean and the tag doesn't exist yet.
//!
//! It never pushes: it prints the `git push` line for a person to run.

use std::path::Path;
use std::process::Command;

use crate::public_api;

/// Runs every check and, unless `--dry-run`, creates the annotated tag.
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let (version, dry_run) = parse_args(args)?;
    let version = version.as_str();
    parse_semver(version)?;

    let manifest = read(root, "Cargo.toml")?;
    check_workspace_version(&manifest, version)?;

    let changelog = read(root, "CHANGELOG.md")?;
    let notes = changelog_section(&changelog, version)?;

    check_listings_current(&public_api::differences(root)?)?;

    let tag = format!("v{version}");
    check_tree_ready(root, &tag)?;

    if dry_run {
        eprintln!("release: {tag} is ready (dry run, no tag made). Notes:\n{notes}");
        return Ok(());
    }
    let message = format!("simbiguity {version}\n\n{notes}");
    git(root, &["tag", "-a", &tag, "-m", &message])?;
    eprintln!("release: tagged {tag}. Publish it with:\n  git push origin {tag}");
    Ok(())
}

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
fn read(root: &Path, file: &str) -> Result<String, String> {
    std::fs::read_to_string(root.join(file)).map_err(|e| format!("reading {file}: {e}"))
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
/// line per crate, from [`public_api::differences`]), so the changelog is
/// written against the API actually being released.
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

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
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
