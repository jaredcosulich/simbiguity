//! Repo rules enforcing the schema, ordering, size budget, and append-only
//! immutability of `site/status/history/*.jsonl`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::json::{self, Json};
use crate::repo_root;

const HISTORY_DIR: &str = "site/status/history";

fn jsonl_files(history_dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(history_dir)
        .expect("read site/status/history")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("jsonl"))
        .collect();
    files.sort();
    files
}

fn read_releases_index(history_dir: &Path) -> Vec<String> {
    let index_path = history_dir.join("releases.json");
    let text = fs::read_to_string(&index_path).expect("read releases.json");
    let parsed = json::parse(&text).expect("releases.json parses as JSON");
    let Json::Arr(items) = parsed else {
        panic!("releases.json must be a JSON array");
    };
    items
        .into_iter()
        .map(|v| {
            v.as_str()
                .expect("releases.json entries must be strings")
                .to_string()
        })
        .collect()
}

/// Every `site/status/history/*.jsonl` file parses cleanly with
/// `repo_rules::json`, starts with a valid header naming release/commit/date/
/// adapter/viewport/runs, lists its demo rows sorted strictly by slug, and
/// covers every entry named in `releases.json`.
#[test]
fn perf_history_jsonl_files_are_valid_and_sorted() {
    let root = repo_root();
    let history_dir = root.join(HISTORY_DIR);
    let entries = read_releases_index(&history_dir);
    assert!(
        !entries.is_empty(),
        "releases.json must list at least one entry"
    );

    for entry in &entries {
        let path = history_dir.join(format!("{entry}.jsonl"));
        assert!(
            path.is_file(),
            "releases.json entry `{entry}` is missing {}",
            path.display()
        );
    }

    let files = jsonl_files(&history_dir);
    assert!(
        !files.is_empty(),
        "expected at least one .jsonl file in {HISTORY_DIR}"
    );

    for path in files {
        let text = fs::read_to_string(&path).expect("read jsonl");
        let lines: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        assert!(
            lines.len() >= 2,
            "{} must have a header and at least one demo row",
            path.display()
        );

        let header = json::parse(lines[0])
            .unwrap_or_else(|e| panic!("{} header JSON invalid: {e}", path.display()));
        for key in ["release", "commit", "at", "adapter", "viewport"] {
            assert!(
                header.get(key).and_then(Json::as_str).is_some(),
                "{} header missing string field `{key}`",
                path.display()
            );
        }
        assert!(
            header.get("runs").and_then(Json::as_usize).is_some(),
            "{} header missing integer `runs`",
            path.display()
        );

        let mut prev_slug: Option<String> = None;
        for (i, raw) in lines[1..].iter().enumerate() {
            let row = json::parse(raw)
                .unwrap_or_else(|e| panic!("{} line {} JSON invalid: {e}", path.display(), i + 2));
            let slug = row
                .get("d")
                .and_then(Json::as_str)
                .unwrap_or_else(|| panic!("{} line {} missing string `d`", path.display(), i + 2));
            if let Some(prev) = &prev_slug {
                assert!(
                    slug > prev.as_str(),
                    "{} demo lines must be strictly sorted by slug: `{prev}` before `{slug}`",
                    path.display()
                );
            }
            prev_slug = Some(slug.to_string());
        }
    }
}

/// Frozen `v*.jsonl` release history files are append-only: once committed,
/// every `site/status/history/v*.jsonl` file at HEAD must stay byte-identical
/// to the commit that first added it (`git log --diff-filter=A`).
#[test]
fn release_history_files_are_append_only() {
    let root = repo_root();
    let history_dir = root.join(HISTORY_DIR);
    let mut changed_count = 0usize;
    let mut changed_names = Vec::new();

    for path in jsonl_files(&history_dir) {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if !name.starts_with('v') {
            continue;
        }
        let rel = format!("{HISTORY_DIR}/{name}");
        let log_out = Command::new("git")
            .current_dir(&root)
            .args(["log", "--diff-filter=A", "--format=%H", "--", &rel])
            .output()
            .expect("git log runs");
        assert!(log_out.status.success(), "git log failed for {rel}");
        let commits: Vec<&str> = std::str::from_utf8(&log_out.stdout)
            .expect("utf8")
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let Some(&first_commit) = commits.last() else {
            // File not yet committed on this branch; once committed, future changes are caught.
            continue;
        };
        let show_out = Command::new("git")
            .current_dir(&root)
            .args(["show", &format!("{first_commit}:{rel}")])
            .output()
            .expect("git show runs");
        assert!(
            show_out.status.success(),
            "git show failed for {first_commit}:{rel}"
        );
        let current_bytes = fs::read(&path).expect("read current release history file");
        if current_bytes != show_out.stdout {
            changed_count += 1;
            changed_names.push(rel);
        }
    }

    assert_eq!(
        changed_count, 0,
        "frozen release history files were modified after their first commit: {changed_names:?}"
    );
}

/// At least three historical releases (`v0.3.0`, `v0.4.0`, `v0.5.0`) are
/// backfilled and indexed in `site/status/history/releases.json`.
#[test]
fn perf_history_release_count() {
    let history_dir = repo_root().join(HISTORY_DIR);
    let entries = read_releases_index(&history_dir);
    let versioned_count = entries.iter().filter(|e| e.starts_with('v')).count();
    assert!(
        versioned_count >= 3,
        "expected >= 3 backfilled releases in releases.json, found {versioned_count}: {entries:?}"
    );
}

/// Every release JSONL file stays compact (<= 8192 bytes, ~3.5 KB for 78 demos)
/// so fetching a full multi-release history remains cheap for the status page.
#[test]
fn perf_history_bytes_per_release() {
    let history_dir = repo_root().join(HISTORY_DIR);
    for path in jsonl_files(&history_dir) {
        let bytes = fs::metadata(&path).expect("stat jsonl").len() as usize;
        assert!(
            bytes <= 8192,
            "{} is {bytes} bytes, exceeding the 8192-byte per-release budget",
            path.display()
        );
    }
}
