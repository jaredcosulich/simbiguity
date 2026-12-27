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
//! When `changelog.d/` contains fragments or `site/pkg-budget/allowances/`
//! contains per-feature WASM budget allowances, a non-dry-run release folds
//! them into `CHANGELOG.md` / `site/pkg-budget/*.txt`, deletes the folded
//! files, and commits that update before creating the annotated tag. It never
//! pushes: it prints the `git push` line for a person to run.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use repo_rules::{changelog, public_api, readme_demos, wasm_budget};

use crate::perf_history_io::{
    promote_next_snapshot, verify_release_snapshot, PerfSnapshot, HISTORY_DIR_REL,
};
use crate::release_checks::{git, read};

pub use crate::release_checks::{
    changelog_section, check_listings_current, check_publish_ready, check_release_branch,
    check_tree_ready, check_workspace_version, parse_args, parse_semver,
};
#[cfg(test)]
pub use crate::release_checks::{primary_branch, workspace_version};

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

/// Runs every check, folds any `changelog.d/` fragments and
/// `site/pkg-budget/allowances/` files, and unless `--dry-run`, commits the
/// release preparation and creates the annotated tag.
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let (version, dry_run) = parse_args(args)?;
    let version = version.as_str();
    parse_semver(version)?;

    let manifest = read(root, "Cargo.toml")?;
    check_workspace_version(&manifest, version)?;

    let (effective_changelog, fragment_files, notes) = prepare_release_changelog(root, version)?;
    let allowances = prepare_release_allowances(root)?;

    check_listings_current(&public_api::differences(root)?)?;
    check_publish_ready(root, version)?;

    let tag = format!("v{version}");
    if !dry_run {
        check_release_branch(root, version)?;
    }
    check_tree_ready(root, &tag)?;
    let perf_snapshot = check_perf_snapshot(root, &tag)?;

    if dry_run {
        report_dry_run(version, &tag, &fragment_files, &allowances, &notes);
        return Ok(());
    }

    let folded_allowances = if allowances.is_empty() {
        false
    } else {
        !wasm_budget::fold_allowances(root)?.is_empty()
    };
    commit_release_prep(
        root,
        &tag,
        &effective_changelog,
        &fragment_files,
        folded_allowances,
        &perf_snapshot,
    )?;
    let message = format!("simbiguity {version}\n\n{notes}");
    git(root, &["tag", "-a", &tag, "-m", &message])?;
    eprintln!("release: tagged {tag}. Publish it with:\n  git push origin {tag}");
    Ok(())
}

fn report_dry_run(
    version: &str,
    tag: &str,
    fragment_files: &[PathBuf],
    allowances: &BTreeMap<String, Vec<wasm_budget::BudgetAllowance>>,
    notes: &str,
) {
    if !fragment_files.is_empty() {
        eprintln!(
            "release: would fold {} changelog fragment(s) into ## [{version}] and remove them",
            fragment_files.len()
        );
    }
    if let Some(summary) = wasm_budget::format_dry_run_allowances(allowances) {
        eprintln!("{summary}");
    }
    eprintln!(
        "release: would promote {HISTORY_DIR_REL}/next.jsonl to {HISTORY_DIR_REL}/{tag}.jsonl and update releases.json"
    );
    eprintln!("release: {tag} is ready (dry run, no tag made). Notes:\n{notes}");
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

/// Loads and validates any pending per-feature WASM budget allowances under
/// `site/pkg-budget/allowances/`, also verifying that each target artifact
/// exists in `site/pkg-budget/*.txt`.
fn prepare_release_allowances(
    root: &Path,
) -> Result<BTreeMap<String, Vec<wasm_budget::BudgetAllowance>>, String> {
    let budget_dir = wasm_budget::default_budget_path(root);
    if !budget_dir.is_dir() {
        return Ok(BTreeMap::new());
    }
    let allowances = wasm_budget::load_allowances(&budget_dir)?;
    if !allowances.is_empty() {
        let _ = wasm_budget::load_budget_entries(&budget_dir)?;
    }
    Ok(allowances)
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

fn release_commit_message(tag: &str, folded_fragments: bool, folded_allowances: bool) -> String {
    match (folded_fragments, folded_allowances) {
        (true, true) => format!(
            "release: fold changelog fragments, fold WASM budget allowances, and snapshot performance history for {tag}"
        ),
        (true, false) => format!(
            "release: fold changelog fragments and snapshot performance history for {tag}"
        ),
        (false, true) => format!(
            "release: fold WASM budget allowances and snapshot performance history for {tag}"
        ),
        (false, false) => format!("release: snapshot performance history for {tag}"),
    }
}

/// Promotes `next.jsonl` to `<tag>.jsonl`, appends `tag` to `releases.json`,
/// folds any `changelog.d/` fragments into `CHANGELOG.md`, includes folded
/// `site/pkg-budget` allowance updates when present, and commits all of them
/// together so the upcoming annotated tag contains its own snapshot.
fn commit_release_prep(
    root: &Path,
    tag: &str,
    effective_changelog: &str,
    fragment_files: &[PathBuf],
    folded_allowances: bool,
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
    if folded_allowances {
        add_paths.push("site/pkg-budget");
    }

    let mut git_args = vec!["add", "-A", "--"];
    git_args.extend(add_paths);
    git(root, &git_args)?;

    let commit_msg = release_commit_message(tag, !fragment_files.is_empty(), folded_allowances);
    git(root, &["commit", "-m", &commit_msg])?;
    Ok(())
}
