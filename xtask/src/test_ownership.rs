//! Static scanners that enforce test file ownership across Rust crates and
//! plain Node tests. Used by `repo_hygiene_tests` to verify that tests only
//! read files belonging to their own partition (or explicitly allowlisted).

use std::fs;
use std::path::{Component, Path, PathBuf};

/// Resolves `.` and `..` path components lexically without requiring the
/// target to exist on disk.
pub(crate) fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Formats a path with forward slashes so glob matching is platform-independent.
fn to_slash_string(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            Component::ParentDir => Some("..".to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Formats `path` relative to `root` with forward slashes when possible.
fn rel_to_root(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .map(to_slash_string)
        .unwrap_or_else(|_| path.display().to_string())
}

/// Matches a simple repo-relative glob supporting `*` (within one path
/// segment) and `**` (across path segments).
pub(crate) fn glob_matches(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    glob_match_slice(&p, &t)
}

fn glob_match_slice(pat: &[char], txt: &[char]) -> bool {
    if pat.is_empty() {
        return txt.is_empty();
    }
    if pat.len() >= 2 && pat[0] == '*' && pat[1] == '*' {
        let rest = &pat[2..];
        let rest = if rest.first() == Some(&'/') {
            &rest[1..]
        } else {
            rest
        };
        if glob_match_slice(rest, txt) {
            return true;
        }
        return !txt.is_empty() && glob_match_slice(pat, &txt[1..]);
    }
    if pat[0] == '*' {
        if glob_match_slice(&pat[1..], txt) {
            return true;
        }
        return !txt.is_empty() && txt[0] != '/' && glob_match_slice(pat, &txt[1..]);
    }
    !txt.is_empty() && pat[0] == txt[0] && glob_match_slice(&pat[1..], &txt[1..])
}

/// Copies a quoted string literal starting at `start` verbatim into `out`,
/// returning the byte index immediately after the closing quote.
fn copy_quoted_literal(source: &str, start: usize, quote: u8, out: &mut String) -> usize {
    let bytes = source.as_bytes();
    out.push(quote as char);
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            out.push('\\');
            let escaped = source[i + 1..].chars().next().unwrap();
            out.push(escaped);
            i += 1 + escaped.len_utf8();
            continue;
        }
        let ch = source[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
        if ch as u32 == quote as u32 {
            break;
        }
    }
    i
}

/// Strips `//` line comments and `/* ... */` block comments while preserving
/// quoted string literals. Set `nested_blocks` for Rust and `single_quoted`
/// for JavaScript.
pub(crate) fn strip_c_style_comments(
    source: &str,
    nested_blocks: bool,
    single_quoted: bool,
) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let mut depth = 1usize;
            i += 2;
            while i < bytes.len() && depth > 0 {
                if nested_blocks && bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*'
                {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    if bytes[i] == b'\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
            }
            continue;
        }
        if bytes[i] == b'"' || (single_quoted && bytes[i] == b'\'') {
            i = copy_quoted_literal(source, i, bytes[i], &mut out);
            continue;
        }
        let ch = source[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Matches an `include_str!("...")` or `include_bytes!("...")` invocation at
/// byte offset `pos`, returning `(literal, next_index)` on success.
fn match_rust_include_call(cleaned: &str, pos: usize) -> Option<(String, usize)> {
    let bytes = cleaned.as_bytes();
    if pos > 0 && is_ident_byte(bytes[pos - 1]) {
        return None;
    }
    for macro_name in ["include_str", "include_bytes"] {
        if !cleaned[pos..].starts_with(macro_name) {
            continue;
        }
        let mut j = skip_ws(bytes, pos + macro_name.len());
        if j >= bytes.len() || bytes[j] != b'!' {
            continue;
        }
        j = skip_ws(bytes, j + 1);
        if j >= bytes.len() || !matches!(bytes[j], b'(' | b'[' | b'{') {
            continue;
        }
        j = skip_ws(bytes, j + 1);
        if let Some(parsed) = parse_rust_string_literal(cleaned, j) {
            return Some(parsed);
        }
    }
    None
}

/// Extracts string-literal path arguments from `include_str!("...")` and
/// `include_bytes!("...")` invocations in Rust source.
pub(crate) fn extract_rust_include_paths(source: &str) -> Vec<String> {
    let cleaned = strip_c_style_comments(source, true, false);
    let mut targets = Vec::new();
    let bytes = cleaned.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i = skip_quoted(bytes, i, b'"');
            continue;
        }
        if let Some((lit, next)) = match_rust_include_call(&cleaned, i) {
            targets.push(lit);
            i = next;
            continue;
        }
        i += cleaned[i..].chars().next().map_or(1, char::len_utf8);
    }
    targets
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

fn skip_quoted(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn parse_quoted_string(src: &str, start: usize, quote: u8) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if start >= bytes.len() || bytes[start] != quote {
        return None;
    }
    let mut out = String::new();
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            let escaped = src[i + 1..].chars().next()?;
            out.push(escaped);
            i += 1 + escaped.len_utf8();
            continue;
        }
        if bytes[i] == quote {
            return Some((out, i + 1));
        }
        let ch = src[i..].chars().next()?;
        out.push(ch);
        i += ch.len_utf8();
    }
    None
}

fn parse_rust_raw_string(src: &str, start: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if start >= bytes.len() || bytes[start] != b'r' {
        return None;
    }
    let mut hashes = 0usize;
    let mut i = start + 1;
    while i < bytes.len() && bytes[i] == b'#' {
        hashes += 1;
        i += 1;
    }
    if i >= bytes.len() || bytes[i] != b'"' {
        return None;
    }
    let content_start = i + 1;
    let mut end_delim = String::with_capacity(1 + hashes);
    end_delim.push('"');
    for _ in 0..hashes {
        end_delim.push('#');
    }
    let rel_end = src[content_start..].find(&end_delim)?;
    let content = src[content_start..content_start + rel_end].to_string();
    Some((content, content_start + rel_end + end_delim.len()))
}

fn parse_rust_string_literal(src: &str, start: usize) -> Option<(String, usize)> {
    let bytes = src.as_bytes();
    if start >= bytes.len() {
        return None;
    }
    if bytes[start] == b'"' {
        return parse_quoted_string(src, start, b'"');
    }
    parse_rust_raw_string(src, start)
}

/// Walks a directory recursively, returning all files with the given suffix in
/// sorted order.
fn walk_files_with_suffix(dir: &Path, suffix: &str, skip_dirs: &[&Path]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk_recursive(dir, suffix, skip_dirs, &mut out);
    out.sort();
    out
}

fn walk_recursive(dir: &Path, suffix: &str, skip_dirs: &[&Path], out: &mut Vec<PathBuf>) {
    if skip_dirs.contains(&dir) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_recursive(&path, suffix, skip_dirs, out);
        } else if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(suffix))
        {
            out.push(path);
        }
    }
}

/// Checks one Rust source file inside `crate_name` and appends any
/// unallowlisted out-of-crate `include_str!`/`include_bytes!` diagnostics.
fn check_crate_rs_file(
    rs_file: &Path,
    crate_name: &str,
    crate_norm: &Path,
    root: &Path,
    root_norm: &Path,
    allowlist: &[(&str, &str, &str)],
    violations: &mut Vec<String>,
) {
    let Ok(content) = fs::read_to_string(rs_file) else {
        return;
    };
    let parent = rs_file.parent().unwrap_or(crate_norm);
    for target in extract_rust_include_paths(&content) {
        let resolved = normalize_lexical(&parent.join(&target));
        if resolved.starts_with(crate_norm) {
            continue;
        }
        let rel = rel_to_root(&resolved, root_norm);
        let allowed = allowlist
            .iter()
            .any(|(c, pat, _)| *c == crate_name && glob_matches(pat, &rel));
        if !allowed {
            let file_rel = rel_to_root(rs_file, root);
            violations.push(format!(
                "{crate_name} ({file_rel}): include target \"{target}\" resolves to \"{rel}\" outside crates/{crate_name}/; move it inside the crate or add an entry to OUT_OF_CRATE_INCLUDES and the crate's partition (see ARCHITECTURE.md \"Test ownership\")"
            ));
        }
    }
}

/// Scans `crates/*/src/**/*.rs` for `include_str!`/`include_bytes!` targets
/// that resolve outside their owning crate's directory and are not listed in
/// `allowlist`.
pub(crate) fn find_out_of_crate_includes(
    root: &Path,
    allowlist: &[(&str, &str, &str)],
) -> Vec<String> {
    let root_norm = normalize_lexical(root);
    let crate_dirs = crate::crate_dirs(root).expect("crates/ directory must be readable");

    let mut violations = Vec::new();
    for crate_dir in crate_dirs {
        let crate_name = crate_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("<unknown>");
        let crate_norm = normalize_lexical(&crate_dir);
        let src_dir = crate_dir.join("src");
        for rs_file in walk_files_with_suffix(&src_dir, ".rs", &[]) {
            check_crate_rs_file(
                &rs_file,
                crate_name,
                &crate_norm,
                root,
                &root_norm,
                allowlist,
                &mut violations,
            );
        }
    }
    violations
}

#[path = "test_ownership_js.rs"]
mod js;

pub(crate) use js::{extract_js_read_targets, find_disallowed_node_test_reads};

#[cfg(test)]
#[path = "test_ownership_tests.rs"]
mod tests;
