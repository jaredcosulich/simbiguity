//! Reads Rust `ABI_VERSION` constants and JavaScript `export const ABI_VERSION`
//! declarations for WASM browser bridges.

use std::fs;

use crate::bridge_exports::{bridge_src_rs_files, BridgeInfo};

/// Parsed Rust-side `ABI_VERSION` declaration for one bridge crate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RustAbiVersion {
    /// Numeric value of `pub const ABI_VERSION: u32 = N;`.
    pub version: u32,
    /// Repo-relative path to the source file defining `pub const ABI_VERSION`,
    /// e.g. `crates/simbiguity-glaciers-wasm/src/status.rs`.
    pub const_rel_path: String,
    /// Whether `<engine>_abi_version()` returns `ABI_VERSION` (or a path ending
    /// in `::ABI_VERSION`) rather than a bare literal.
    pub fn_returns_const: bool,
}

/// Returns `text` with any `#[cfg(test)]`-annotated item (`mod tests;` or
/// `mod tests { ... }`) omitted so ABI scanners only read production code.
pub(crate) fn strip_cfg_test_items(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_cfg_test = false;
    let mut skip_depth: i32 = 0;
    for raw in text.lines() {
        let trimmed = raw.trim();
        let code = trimmed.split("//").next().unwrap_or("").trim();
        if skip_depth > 0 {
            skip_depth += code.matches('{').count() as i32;
            skip_depth -= code.matches('}').count() as i32;
            if skip_depth < 0 {
                skip_depth = 0;
            }
            continue;
        }
        let effective = if let Some(rest) = code.strip_prefix("#[cfg(test)]") {
            pending_cfg_test = true;
            rest.trim()
        } else {
            code
        };
        if pending_cfg_test {
            if effective.is_empty() || effective.starts_with("#[") {
                continue;
            }
            let opens = effective.matches('{').count() as i32;
            let closes = effective.matches('}').count() as i32;
            if opens > closes {
                skip_depth = opens - closes;
                pending_cfg_test = false;
            } else if effective.ends_with(';') || (opens > 0 && opens == closes) {
                pending_cfg_test = false;
            }
            continue;
        }
        out.push_str(raw);
        out.push('\n');
    }
    out
}

/// Parses `pub const ABI_VERSION: u32 = <N>;` from Rust source text, ignoring
/// comments and `#[cfg(test)]` items.
pub fn parse_rust_abi_version_const(text: &str) -> Option<u32> {
    let prod = strip_cfg_test_items(text);
    for raw in prod.lines() {
        let line = raw.trim();
        if line.starts_with("//") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("pub const ABI_VERSION: u32 =") {
            let num = rest
                .split("//")
                .next()
                .unwrap_or("")
                .trim()
                .trim_end_matches(';')
                .trim();
            if let Ok(v) = num.parse::<u32>() {
                return Some(v);
            }
        }
    }
    None
}

/// Collects the text inside the first balanced `{ ... }` block starting at
/// `first_line` and continuing through `rest`, ignoring `//` line comments.
fn extract_braced_body<'a>(
    first_line: &'a str,
    rest: &mut impl Iterator<Item = &'a str>,
) -> Option<String> {
    let mut body = String::new();
    let mut started = false;
    let mut depth: i32 = 0;
    let mut current = first_line;
    loop {
        let code = current.split("//").next().unwrap_or("");
        for ch in code.chars() {
            if ch == '{' {
                if started {
                    body.push(ch);
                }
                started = true;
                depth += 1;
            } else if ch == '}' {
                depth -= 1;
                if depth == 0 && started {
                    return Some(body);
                }
                if started {
                    body.push(ch);
                }
            } else if started {
                body.push(ch);
            }
        }
        current = rest.next()?;
    }
}

/// Checks whether `<engine>_abi_version()` in `text` returns `ABI_VERSION`
/// (or `<path>::ABI_VERSION`) rather than a bare literal. Returns `None` if
/// `text` does not define `<engine>_abi_version`.
pub fn rust_abi_version_fn_returns_const(text: &str, engine: &str) -> Option<bool> {
    let prod = strip_cfg_test_items(text);
    let needle = format!("extern \"C\" fn {engine}_abi_version(");
    let mut lines = prod.lines();
    while let Some(raw) = lines.next() {
        let line = raw.trim();
        if line.starts_with("//") || !line.contains(&needle) {
            continue;
        }
        return match extract_braced_body(line, &mut lines) {
            Some(body) => {
                let trimmed = body.trim();
                Some(trimmed == "ABI_VERSION" || trimmed.ends_with("::ABI_VERSION"))
            }
            None => Some(false),
        };
    }
    None
}

/// Reads a bridge crate's `pub const ABI_VERSION: u32 = N;` declaration and
/// checks that `<engine>_abi_version()` returns `ABI_VERSION`.
pub fn rust_abi_version(bridge: &BridgeInfo) -> Result<RustAbiVersion, String> {
    let files = bridge_src_rs_files(&bridge.crate_dir)?;
    let mut found_const: Option<(u32, String)> = None;
    let mut fn_returns_const: Option<bool> = None;

    for path in files {
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let text =
            fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        if let Some(version) = parse_rust_abi_version_const(&text) {
            let rel = format!("crates/{}/src/{file_name}", bridge.crate_name);
            if let Some((_, prev)) = &found_const {
                return Err(format!(
                    "{}: duplicate `pub const ABI_VERSION: u32` in {prev} and {rel}",
                    bridge.engine
                ));
            }
            found_const = Some((version, rel));
        }
        if let Some(returns_const) = rust_abi_version_fn_returns_const(&text, &bridge.engine) {
            fn_returns_const = Some(returns_const);
        }
    }

    let (version, const_rel_path) = found_const.ok_or_else(|| {
        format!(
            "{}: missing `pub const ABI_VERSION: u32 = N;` in crates/{}/src/",
            bridge.engine, bridge.crate_name
        )
    })?;
    let fn_returns_const = fn_returns_const.ok_or_else(|| {
        format!(
            "{}: missing `{}_abi_version` export in crates/{}/src/",
            bridge.engine, bridge.engine, bridge.crate_name
        )
    })?;
    Ok(RustAbiVersion {
        version,
        const_rel_path,
        fn_returns_const,
    })
}

/// Parses `export const ABI_VERSION = <N>;` from `site/js/engines/<engine>.js`.
pub fn parse_js_abi_version(text: &str) -> Result<u32, String> {
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with("//") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("export const ABI_VERSION =") {
            let num = rest
                .split("//")
                .next()
                .unwrap_or("")
                .trim()
                .trim_end_matches(';')
                .trim();
            return num
                .parse::<u32>()
                .map_err(|e| format!("invalid JS ABI_VERSION `{num}`: {e}"));
        }
    }
    Err("missing `export const ABI_VERSION = N;`".to_string())
}
