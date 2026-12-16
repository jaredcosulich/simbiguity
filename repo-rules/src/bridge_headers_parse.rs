//! Rust source scanner for `#[no_mangle] extern "C" fn` bridge exports.
//!
//! Used by [`crate::bridge_headers`] to parse multi-line FFI signatures,
//! preceding `///` doc comments, and `static mut` singleton detection from each
//! bridge crate's top-level `src/*.rs` files.

use std::fs;
use std::path::{Path, PathBuf};

use crate::bridge_headers::{c_type, CType, ExportSig};

/// Strips a trailing `// ...` line comment from a signature fragment.
fn strip_line_comment(line: &str) -> &str {
    match line.find("//") {
        Some(idx) => &line[..idx],
        None => line,
    }
}

/// Parses every non-comment `extern "C" fn` signature in `text`, including
/// multi-line parameter lists, `pub`/`unsafe` qualifiers, and `///` doc
/// comments directly above the item (or its `#[...]` attributes).
pub fn parse_exports(text: &str) -> Result<Vec<ExportSig>, String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut sigs = Vec::new();
    let mut pending_doc: Vec<String> = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim();

        if let Some(doc_rest) = trimmed.strip_prefix("///") {
            // Ignore `////` separator comments, which are regular comments in Rust.
            if !doc_rest.starts_with('/') {
                let cleaned = doc_rest.strip_prefix(' ').unwrap_or(doc_rest);
                pending_doc.push(cleaned.trim_end().to_string());
                i += 1;
                continue;
            }
        }

        if trimmed.starts_with("//") {
            pending_doc.clear();
            i += 1;
            continue;
        }

        if trimmed.starts_with("#[") {
            // Keep pending doc comments attached across `#[no_mangle]`, `#[allow(...)]`, etc.
            i += 1;
            continue;
        }

        if trimmed.is_empty() {
            pending_doc.clear();
            i += 1;
            continue;
        }

        if let Some(rest) = trimmed.split("extern \"C\" fn ").nth(1) {
            let doc = std::mem::take(&mut pending_doc);
            let mut sig_buf = String::from(strip_line_comment(rest));
            let mut j = i;
            while !sig_buf.contains('{') && !sig_buf.contains(';') {
                j += 1;
                if j >= lines.len() {
                    break;
                }
                sig_buf.push(' ');
                sig_buf.push_str(strip_line_comment(lines[j]).trim());
            }
            let sig = parse_single_signature(&sig_buf, doc)?;
            sigs.push(sig);
            i = j + 1;
            continue;
        }

        pending_doc.clear();
        i += 1;
    }

    Ok(sigs)
}

/// Parses one `name: Type` parameter fragment of an `extern "C" fn` signature.
fn parse_param(export_name: &str, raw_param: &str) -> Result<(String, CType), String> {
    let (raw_name, raw_ty) = raw_param
        .split_once(':')
        .ok_or_else(|| format!("export `{export_name}`: malformed parameter `{raw_param}`"))?;
    let param_name = raw_name
        .trim()
        .strip_prefix("mut ")
        .unwrap_or(raw_name.trim())
        .trim()
        .to_string();
    let mapped = c_type(raw_ty)
        .map_err(|e| format!("export `{export_name}` parameter `{param_name}`: {e}"))?;
    if mapped == CType::Void {
        return Err(format!(
            "export `{export_name}` parameter `{param_name}`: unmappable type `()`"
        ));
    }
    Ok((param_name, mapped))
}

/// Parses the optional `-> RetType` clause following an export's parameter list.
fn parse_return_type(export_name: &str, after_params: &str) -> Result<Option<CType>, String> {
    if after_params.is_empty() {
        return Ok(None);
    }
    let Some(ret_ty) = after_params.strip_prefix("->") else {
        return Err(format!(
            "export `{export_name}`: unexpected tokens after parameters: `{after_params}`"
        ));
    };
    let mapped = c_type(ret_ty).map_err(|e| format!("export `{export_name}` return type: {e}"))?;
    Ok((mapped != CType::Void).then_some(mapped))
}

fn parse_single_signature(sig_buf: &str, doc: Vec<String>) -> Result<ExportSig, String> {
    let header = sig_buf.split(['{', ';']).next().unwrap_or(sig_buf).trim();

    let open = header
        .find('(')
        .ok_or_else(|| format!("malformed extern \"C\" signature (missing `(`): `{header}`"))?;
    let name = header[..open].trim().to_string();
    if name.is_empty() {
        return Err(format!("missing export name in signature `{header}`"));
    }

    let rest = &header[open + 1..];
    let close = find_matching_paren(rest)
        .ok_or_else(|| format!("export `{name}`: unterminated parameter list"))?;
    let params_str = rest[..close].trim();
    let after_params = rest[close + 1..].trim();

    let mut params = Vec::new();
    if !params_str.is_empty() {
        for raw_param in params_str.split(',') {
            let p = raw_param.trim();
            if !p.is_empty() {
                params.push(parse_param(&name, p)?);
            }
        }
    }

    let ret = parse_return_type(&name, after_params)?;
    Ok(ExportSig {
        name,
        params,
        ret,
        doc,
    })
}

fn find_matching_paren(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                if depth == 0 {
                    return Some(idx);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

/// Returns `true` if `text` declares a `static mut` item outside `//` comments.
pub fn source_uses_static_mut(text: &str) -> bool {
    text.lines().any(|line| {
        let code = strip_line_comment(line).trim_start();
        code.contains("static mut ")
    })
}

/// Scans a bridge crate's top-level `src/*.rs` files (skipping `tests.rs` and
/// `*_tests.rs`), returning its sorted [`ExportSig`] list and whether the
/// bridge uses `static mut` singleton state.
pub fn crate_exports(crate_dir: &Path) -> Result<(Vec<ExportSig>, bool), String> {
    let src = crate_dir.join("src");
    let mut files: Vec<PathBuf> = fs::read_dir(&src)
        .map_err(|e| format!("reading {}: {e}", src.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("rs"))
        .collect();
    files.sort();

    let mut sigs = Vec::new();
    let mut singleton = false;
    for path in files {
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if file_name == "tests.rs" || file_name.ends_with("_tests.rs") {
            continue;
        }
        let text =
            fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        if source_uses_static_mut(&text) {
            singleton = true;
        }
        let parsed = parse_exports(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        sigs.extend(parsed);
    }

    sigs.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((sigs, singleton))
}
