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
//! 3. `CHANGELOG.md` has a non-empty `## [<version>]` section (or
//!    `changelog.d/` fragments that fold into it on release) saying what
//!    changed, including every breaking change;
//! 4. the public-API listings in `api/` match the source, so the changelog
//!    was written against the API actually being released;
//! 5. the working tree is clean and the tag doesn't exist yet.
//!
//! When `changelog.d/` contains fragments, a non-dry-run release folds them
//! into `## [<version>]`, deletes the fragment files, and commits that update
//! before creating the annotated tag. It never pushes: it prints the
//! `git push` line for a person to run.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use repo_rules::{changelog, json, public_api, publish as publish_rules, readme_demos};

use crate::perf_history_io::{
    promote_next_snapshot, verify_release_snapshot, PerfSnapshot, HISTORY_DIR_REL,
};

/// `readme`: regenerates the `<!-- crates:start -->` .. `<!-- crates:end -->`
/// and `<!-- demos:start -->` .. `<!-- demos:end -->` regions of `README.md`
/// from workspace `Cargo.toml` manifests and `site/demos/*/demo.toml`.
pub fn readme(root: &Path) -> Result<(), String> {
    let changed = readme_demos::write_readme(root)?;
    report_regeneration("readme", "README.md", changed);
    Ok(())
}

/// `manifest`: regenerates `site/demos/manifest.json` from
/// `site/demos/*/demo.toml`.
pub fn manifest(root: &Path) -> Result<(), String> {
    let changed = readme_demos::write_manifest(root)?;
    report_regeneration("manifest", "site/demos/manifest.json", changed);
    Ok(())
}

/// `demos`: regenerates both `README.md`'s Demos region and
/// `site/demos/manifest.json` from `site/demos/*/demo.toml`.
pub fn demos(root: &Path) -> Result<(), String> {
    readme(root)?;
    manifest(root)
}

/// `changelog`: regenerates `## [Unreleased]` in `CHANGELOG.md` from
/// `changelog.d/*.md`.
pub fn changelog(root: &Path) -> Result<(), String> {
    let changed = changelog::write_unreleased(root)?;
    report_regeneration("changelog", "CHANGELOG.md", changed);
    Ok(())
}

fn report_regeneration(cmd: &str, target: &str, changed: bool) {
    if changed {
        eprintln!("{cmd}: updated {target}");
    } else {
        eprintln!("{cmd}: {target} is already up to date");
    }
}

/// Runs every check, folds any `changelog.d/` fragments into
/// `## [<version>]` (removing the fragment files), and unless `--dry-run`,
/// commits the folded changelog and creates the annotated tag.
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let (version, dry_run) = parse_args(args)?;
    let version = version.as_str();
    parse_semver(version)?;

    let manifest = read(root, "Cargo.toml")?;
    check_workspace_version(&manifest, version)?;

    let (effective_changelog, fragment_files, notes) = prepare_release_changelog(root, version)?;

    check_listings_current(&public_api::differences(root)?)?;
    check_publish_ready(root, version)?;

    let tag = format!("v{version}");
    if !dry_run {
        check_release_branch(root, version)?;
    }
    check_tree_ready(root, &tag)?;
    let perf_snapshot = check_perf_snapshot(root, &tag)?;

    if dry_run {
        if !fragment_files.is_empty() {
            eprintln!(
                "release: would fold {} changelog fragment(s) into ## [{version}] and remove them",
                fragment_files.len()
            );
        }
        eprintln!(
            "release: would promote {HISTORY_DIR_REL}/next.jsonl to {HISTORY_DIR_REL}/{tag}.jsonl and update releases.json"
        );
        eprintln!("release: {tag} is ready (dry run, no tag made). Notes:\n{notes}");
        return Ok(());
    }
    commit_release_prep(
        root,
        &tag,
        &effective_changelog,
        &fragment_files,
        &perf_snapshot,
    )?;
    let message = format!("simbiguity {version}\n\n{notes}");
    git(root, &["tag", "-a", &tag, "-m", &message])?;
    eprintln!("release: tagged {tag}. Publish it with:\n  git push origin {tag}");
    Ok(())
}

/// Load `changelog.d/` fragments, fold them into `CHANGELOG.md` if present,
/// and return `(effective_changelog, fragment_paths, release_notes)`.
fn prepare_release_changelog(
    root: &Path,
    version: &str,
) -> Result<(String, Vec<PathBuf>, String), String> {
    let fragments = changelog::load_fragments(root)?;
    let fragment_files = changelog::fragment_paths(root)?;
    let raw_changelog = read(root, "CHANGELOG.md")?;
    let effective_changelog = if fragments.is_empty() {
        raw_changelog
    } else {
        changelog::fold_release(&raw_changelog, version, &fragments)?
    };
    let notes = changelog_section(&effective_changelog, version)?;
    Ok((effective_changelog, fragment_files, notes))
}

/// Verifies `site/status/history/next.jsonl` exists and was recorded for
/// `HEAD` or `HEAD`'s parent, and that `<tag>.jsonl` does not already exist.
pub fn check_perf_snapshot(root: &Path, tag: &str) -> Result<PerfSnapshot, String> {
    let head = git(root, &["rev-parse", "HEAD"])?.trim().to_string();
    let parent = git(root, &["rev-parse", "HEAD^"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    verify_release_snapshot(root, tag, &head, parent.as_deref())
}

/// Promotes `next.jsonl` to `<tag>.jsonl`, appends `tag` to `releases.json`,
/// folds any `changelog.d/` fragments into `CHANGELOG.md`, and commits all of
/// them together so the upcoming annotated tag contains its own snapshot.
fn commit_release_prep(
    root: &Path,
    tag: &str,
    effective_changelog: &str,
    fragment_files: &[PathBuf],
    snapshot: &PerfSnapshot,
) -> Result<(), String> {
    promote_next_snapshot(root, tag, snapshot)?;

    let mut add_paths: Vec<&str> = vec![HISTORY_DIR_REL];
    if !fragment_files.is_empty() {
        fs::write(root.join("CHANGELOG.md"), effective_changelog)
            .map_err(|e| format!("writing CHANGELOG.md: {e}"))?;
        for path in fragment_files {
            fs::remove_file(path).map_err(|e| format!("removing {}: {e}", path.display()))?;
        }
        add_paths.push("CHANGELOG.md");
        add_paths.push("changelog.d");
    }

    let mut git_args = vec!["add", "-A", "--"];
    git_args.extend(add_paths);
    git(root, &git_args)?;

    let commit_msg = if fragment_files.is_empty() {
        format!("release: snapshot performance history for {tag}")
    } else {
        format!("release: fold changelog fragments and snapshot performance history for {tag}")
    };
    git(root, &["commit", "-m", &commit_msg])?;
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
