//! JavaScript read-target extraction and plain Node test ownership scanning.

use std::fs;
use std::path::Path;

use super::{
    is_ident_byte, normalize_lexical, parse_quoted_string, rel_to_root, skip_quoted, skip_ws,
    strip_c_style_comments, to_slash_string, walk_files_with_suffix,
};

fn parse_js_quoted(src: &str, start: usize) -> Option<(String, usize)> {
    let quote = *src.as_bytes().get(start)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    parse_quoted_string(src, start, quote)
}

fn has_remote_scheme(target: &str) -> bool {
    target.starts_with("http://")
        || target.starts_with("https://")
        || target.starts_with("data:")
        || target.starts_with("blob:")
}

/// Matches `new URL("...")` at `pos`, returning `Some((Some(path), next))` for
/// local paths or `Some((None, next))` when the URL uses a remote scheme.
fn match_new_url_call(cleaned: &str, pos: usize) -> Option<(Option<String>, usize)> {
    let bytes = cleaned.as_bytes();
    if (pos > 0 && is_ident_byte(bytes[pos - 1])) || !cleaned[pos..].starts_with("new") {
        return None;
    }
    let after_new = pos + 3;
    if after_new >= bytes.len() || !bytes[after_new].is_ascii_whitespace() {
        return None;
    }
    let j = skip_ws(bytes, after_new);
    if !cleaned[j..].starts_with("URL") {
        return None;
    }
    let j = skip_ws(bytes, j + 3);
    if j >= bytes.len() || bytes[j] != b'(' {
        return None;
    }
    let j = skip_ws(bytes, j + 1);
    let (lit, next) = parse_js_quoted(cleaned, j)?;
    let target = (!has_remote_scheme(&lit)).then_some(lit);
    Some((target, next))
}

/// Matches `readFileSync("...")` or `readFile("...")` at `pos`.
fn match_read_file_call(cleaned: &str, pos: usize) -> Option<(String, usize)> {
    let bytes = cleaned.as_bytes();
    if pos > 0 && is_ident_byte(bytes[pos - 1]) {
        return None;
    }
    for fn_name in ["readFileSync", "readFile"] {
        if !cleaned[pos..].starts_with(fn_name) {
            continue;
        }
        let j = skip_ws(bytes, pos + fn_name.len());
        if j >= bytes.len() || bytes[j] != b'(' {
            continue;
        }
        let j = skip_ws(bytes, j + 1);
        if let Some(parsed) = parse_js_quoted(cleaned, j) {
            return Some(parsed);
        }
    }
    None
}

/// Matches `join(__dirname, "...")` or `resolve(__dirname, "...")` at `pos`.
fn match_dirname_join_call(cleaned: &str, pos: usize) -> Option<(String, usize)> {
    let bytes = cleaned.as_bytes();
    if pos > 0 && is_ident_byte(bytes[pos - 1]) {
        return None;
    }
    for fn_name in ["join", "resolve"] {
        if !cleaned[pos..].starts_with(fn_name) {
            continue;
        }
        let j = skip_ws(bytes, pos + fn_name.len());
        if j >= bytes.len() || bytes[j] != b'(' {
            continue;
        }
        let j = skip_ws(bytes, j + 1);
        if !cleaned[j..].starts_with("__dirname") {
            continue;
        }
        let j = skip_ws(bytes, j + "__dirname".len());
        if j >= bytes.len() || bytes[j] != b',' {
            continue;
        }
        let j = skip_ws(bytes, j + 1);
        if let Some(parsed) = parse_js_quoted(cleaned, j) {
            return Some(parsed);
        }
    }
    None
}

/// Matches any tracked JS file-read form at `pos`.
fn match_js_read_call(cleaned: &str, pos: usize) -> Option<(Option<String>, usize)> {
    if let Some(hit) = match_new_url_call(cleaned, pos) {
        return Some(hit);
    }
    if let Some((lit, next)) = match_read_file_call(cleaned, pos) {
        return Some((Some(lit), next));
    }
    if let Some((lit, next)) = match_dirname_join_call(cleaned, pos) {
        return Some((Some(lit), next));
    }
    None
}

/// Extracts relative path targets passed to `new URL("...")`, `readFileSync("...")`,
/// `readFile("...")`, or `path.join(__dirname, "...")` / `path.resolve(__dirname, "...")`
/// in a JavaScript test file.
pub(crate) fn extract_js_read_targets(source: &str) -> Vec<String> {
    let cleaned = strip_c_style_comments(source, false, true);
    let bytes = cleaned.as_bytes();
    let mut targets = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            i = skip_quoted(bytes, i, bytes[i]);
            continue;
        }
        if let Some((maybe_target, next)) = match_js_read_call(&cleaned, i) {
            if let Some(target) = maybe_target {
                targets.push(target);
            }
            i = next;
            continue;
        }
        i += cleaned[i..].chars().next().map_or(1, char::len_utf8);
    }

    targets
}

/// Returns true when a resolved repo-relative path points into `site/pkg/` or
/// outside `site/`.
fn is_disallowed_site_path(rel: Option<&str>) -> bool {
    match rel {
        None => true,
        Some(r) => {
            r == "site/pkg"
                || r.starts_with("site/pkg/")
                || (r != "site" && !r.starts_with("site/"))
        }
    }
}

/// Checks one plain Node test file and appends diagnostics for reads targeting
/// `site/pkg/` or outside `site/`.
fn check_node_test_file(
    test_file: &Path,
    root: &Path,
    root_norm: &Path,
    violations: &mut Vec<String>,
) {
    let Ok(content) = fs::read_to_string(test_file) else {
        return;
    };
    let parent = test_file.parent().unwrap_or(root);
    for target in extract_js_read_targets(&content) {
        let trimmed = target.strip_prefix("file://").unwrap_or(&target);
        let resolved = if Path::new(trimmed).is_absolute() {
            normalize_lexical(Path::new(trimmed))
        } else {
            normalize_lexical(&parent.join(trimmed))
        };
        let rel = resolved.strip_prefix(root_norm).map(to_slash_string).ok();
        if is_disallowed_site_path(rel.as_deref()) {
            let file_rel = rel_to_root(test_file, root);
            let resolved_desc = rel.unwrap_or_else(|| resolved.display().to_string());
            violations.push(format!(
                "{file_rel}: reads \"{target}\" (resolves to \"{resolved_desc}\"); plain node tests must read only site/ sources outside site/pkg/ — move WASM integration tests to site/integration/ (see ARCHITECTURE.md \"Test ownership\")"
            ));
        }
    }
}

/// Scans `site/**/*.test.js` outside `site/integration/` and returns a
/// diagnostic for every read target that resolves into `site/pkg/` or outside
/// `site/`.
pub(crate) fn find_disallowed_node_test_reads(root: &Path) -> Vec<String> {
    let root_norm = normalize_lexical(root);
    let site_dir = root.join("site");
    let integration_dir = site_dir.join("integration");
    let pkg_dir = site_dir.join("pkg");
    let test_files = walk_files_with_suffix(&site_dir, ".test.js", &[&integration_dir, &pkg_dir]);

    let mut violations = Vec::new();
    for test_file in test_files {
        check_node_test_file(&test_file, root, &root_norm, &mut violations);
    }
    violations
}
