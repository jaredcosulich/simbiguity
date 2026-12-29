//! Browser-test shard parsing and matrix parity auditing for
//! `scripts/check-all.sh` and `.github/workflows/ci.yml`.

use std::collections::BTreeSet;

/// One entry declared inside `BROWSER_TESTS="..."` in `scripts/check-all.sh`,
/// pairing its optional leading shard identifier with its test file path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserTestShardEntry {
    /// Leading shard identifier (e.g. `"1"`), or `None` when omitted.
    pub shard: Option<String>,
    /// Repo-relative test path (e.g. `"site/integration/demo-health.test.js"`).
    pub path: String,
}

fn looks_like_test_path(token: &str) -> bool {
    token.contains('.') || token.contains('/')
}

fn parse_browser_shard_line(line: &str) -> Vec<BrowserTestShardEntry> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() >= 2
        && !looks_like_test_path(tokens[0])
        && looks_like_test_path(tokens[tokens.len() - 1])
    {
        let shard = tokens[..tokens.len() - 1].join(" ");
        return vec![BrowserTestShardEntry {
            shard: Some(shard),
            path: tokens[tokens.len() - 1].to_string(),
        }];
    }
    tokens
        .into_iter()
        .map(|token| BrowserTestShardEntry {
            shard: None,
            path: token.to_string(),
        })
        .collect()
}

/// Extracts every `(shard, path)` entry declared inside `BROWSER_TESTS="..."`
/// in a POSIX shell script such as `scripts/check-all.sh`.
pub fn extract_browser_test_shards(script: &str) -> Vec<BrowserTestShardEntry> {
    let Some((_, after_open)) = script.split_once("BROWSER_TESTS=\"") else {
        return Vec::new();
    };
    let Some((body, _)) = after_open.split_once('"') else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for raw in body.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        entries.extend(parse_browser_shard_line(line));
    }
    entries
}

/// Extracts the non-empty test file paths declared inside `BROWSER_TESTS="..."`
/// in a POSIX shell script such as `scripts/check-all.sh`.
pub fn extract_browser_tests_list(script: &str) -> Vec<String> {
    extract_browser_test_shards(script)
        .into_iter()
        .map(|entry| entry.path)
        .collect()
}

/// Counts entries in `BROWSER_TESTS="..."` that are missing a shard identifier.
pub fn count_browser_test_files_without_shard(script: &str) -> usize {
    extract_browser_test_shards(script)
        .into_iter()
        .filter(|entry| entry.shard.is_none())
        .count()
}

fn check_browser_shard_entries<'a>(
    entries: &'a [BrowserTestShardEntry],
    expected: &BTreeSet<&str>,
    matrix_shards: &[String],
    issues: &mut Vec<String>,
) -> BTreeSet<&'a str> {
    let mut seen_paths: BTreeSet<&str> = BTreeSet::new();
    let mut used_shards: BTreeSet<&str> = BTreeSet::new();
    for entry in entries {
        if !seen_paths.insert(entry.path.as_str()) {
            issues.push(format!(
                "BROWSER_TESTS lists `{}` more than once",
                entry.path
            ));
        }
        match entry.shard.as_deref() {
            None => issues.push(format!(
                "BROWSER_TESTS entry `{}` is missing a shard number",
                entry.path
            )),
            Some(shard) if !expected.contains(shard) => issues.push(format!(
                "BROWSER_TESTS entry `{}` uses shard `{shard}` not in CI matrix {matrix_shards:?}",
                entry.path
            )),
            Some(shard) => {
                used_shards.insert(shard);
            }
        }
    }
    used_shards
}

/// Audits `BROWSER_TESTS="..."` shard assignments against `matrix_shards`
/// (from `.github/workflows/ci.yml`), verifying that every test file has
/// exactly one shard number in the matrix, no file is duplicated, and no
/// matrix shard is empty.
pub fn find_browser_shard_issues(script: &str, matrix_shards: &[String]) -> Vec<String> {
    let mut issues = Vec::new();
    let expected: BTreeSet<&str> = matrix_shards.iter().map(String::as_str).collect();
    if expected.is_empty() {
        issues.push("CI `browser` job declares no strategy.matrix.shard values".into());
        return issues;
    }
    if expected.len() != matrix_shards.len() {
        issues.push(format!(
            "CI `browser` job strategy.matrix.shard contains duplicates: {matrix_shards:?}"
        ));
    }

    let entries = extract_browser_test_shards(script);
    let used_shards = check_browser_shard_entries(&entries, &expected, matrix_shards, &mut issues);

    for shard in &expected {
        if !used_shards.contains(shard) {
            issues.push(format!(
                "CI `browser` matrix shard `{shard}` has no assigned test files in BROWSER_TESTS"
            ));
        }
    }

    issues
}

#[cfg(test)]
#[path = "shell_script_shards_tests.rs"]
mod tests;
