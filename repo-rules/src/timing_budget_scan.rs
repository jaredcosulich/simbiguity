//! Zero-dependency Rust source collector and lightweight test-function lexer
//! shared by timing-budget and ignored-test repository gates.

use std::fs;
use std::path::{Path, PathBuf};

/// Collects every `.rs` file under `crates/` and `xtask/`, sorted by path,
/// returning `(repo_relative_forward_slash_path, source_text)` pairs.
pub(crate) fn collect_workspace_rs_sources(root: &Path) -> Result<Vec<(String, String)>, String> {
    let mut files = Vec::new();
    for top in ["crates", "xtask"] {
        let dir = root.join(top);
        if dir.is_dir() {
            collect_rs(&dir, &mut files)?;
        }
    }
    files.sort();

    let mut out = Vec::with_capacity(files.len());
    for path in files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let text = fs::read_to_string(&path).map_err(|e| format!("reading {rel}: {e}"))?;
        out.push((rel, text));
    }
    Ok(out)
}

/// Visits every `#[test]` function in `text`, passing its collected attributes,
/// function name, and full function body to `visit`.
pub(crate) fn for_each_test_fn(text: &str, mut visit: impl FnMut(&[&str], String, &str)) {
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if trimmed == "#[test]" {
            let mut attrs = Vec::new();
            let mut back = i;
            while back > 0 {
                back -= 1;
                let prev = lines[back].trim();
                if prev.starts_with("#[") {
                    attrs.push(prev);
                } else {
                    break;
                }
            }
            let mut j = i + 1;
            let mut fn_name = None;
            while j < lines.len() {
                let line = lines[j].trim();
                if line.starts_with("#[") || line.is_empty() || line.starts_with("//") {
                    if line.starts_with("#[") {
                        attrs.push(line);
                    }
                    j += 1;
                    continue;
                }
                fn_name = parse_fn_name(line);
                break;
            }

            if let Some(name) = fn_name {
                let (body, end_idx) = extract_fn_body(&lines, j);
                visit(&attrs, name, &body);
                i = end_idx + 1;
                continue;
            }
        }
        i += 1;
    }
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("reading {}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name == "target" || name.starts_with('.') {
                continue;
            }
            collect_rs(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn parse_fn_name(line: &str) -> Option<String> {
    let line = line.strip_prefix("pub ").unwrap_or(line);
    let line = line.strip_prefix("async ").unwrap_or(line);
    let rest = line.strip_prefix("fn ")?;
    let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_'))?;
    if end == 0 {
        return None;
    }
    Some(rest[..end].to_string())
}

fn extract_fn_body(lines: &[&str], start_line: usize) -> (String, usize) {
    let mut body = String::new();
    let mut depth = 0i32;
    let mut opened = false;
    let mut idx = start_line;
    while idx < lines.len() {
        let line = lines[idx];
        body.push_str(line);
        body.push('\n');
        let (opens, closes) = count_braces_outside_literals(line);
        if opens > 0 {
            opened = true;
        }
        depth += opens - closes;
        if opened && depth <= 0 {
            break;
        }
        idx += 1;
    }
    (body, idx)
}

fn count_braces_outside_literals(line: &str) -> (i32, i32) {
    let mut opens = 0;
    let mut closes = 0;
    let mut chars = line.chars().peekable();
    let mut in_str = false;
    while let Some(c) = chars.next() {
        if in_str {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '/' if chars.peek() == Some(&'/') => break,
            '\'' => {
                let mut look = chars.clone();
                let first = look.next();
                let second = look.next();
                if first == Some('\\') {
                    chars.next();
                    chars.next();
                    if chars.peek() == Some(&'\'') {
                        chars.next();
                    }
                } else if second == Some('\'') {
                    chars.next();
                    chars.next();
                }
            }
            '{' => opens += 1,
            '}' => closes += 1,
            _ => {}
        }
    }
    (opens, closes)
}

/// Strips `//` line comments and replaces string/raw-string literal contents
/// with `""` so substring checks inspect executable code rather than fixtures
/// or prose.
pub(crate) fn strip_line_comments(body: &str) -> String {
    let bytes = body.as_bytes();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'r'
            && (i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_')
                || (bytes[i - 1] == b'b'
                    && (i == 1 || !(bytes[i - 2].is_ascii_alphanumeric() || bytes[i - 2] == b'_'))))
        {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] == b'#' {
                j += 1;
            }
            if bytes.get(j) == Some(&b'"') {
                let hashes = j - (i + 1);
                i = j + 1;
                while i < bytes.len() {
                    if bytes[i] == b'"'
                        && i + 1 + hashes <= bytes.len()
                        && bytes[i + 1..i + 1 + hashes].iter().all(|&b| b == b'#')
                    {
                        i += 1 + hashes;
                        break;
                    }
                    i += 1;
                }
                out.push_str("\"\"");
                continue;
            }
        }
        if bytes[i] == b'"' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            out.push_str("\"\"");
            continue;
        }
        let ch = body[i..].chars().next().expect("valid utf-8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}
