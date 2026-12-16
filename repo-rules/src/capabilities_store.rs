//! Per-file capability manifest storage (`capabilities/*.toml` with fallback to
//! legacy `capabilities.toml`) and one-time migration splitting.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::capabilities::{parse, strip_comment, Capability};

/// Lists `*.toml` files directly under `dir`, sorted by path.
fn list_toml_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("reading {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("toml"))
        .collect();
    files.sort();
    Ok(files)
}

/// Reads and parses a single capability manifest file, annotating errors with
/// path and line number.
fn load_manifest_file(path: &Path) -> Result<Vec<Capability>, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}:{}: {}", path.display(), e.line, e.message))
}

/// Whether `crate_dir` declares capabilities, either as one-file-per-entry
/// `capabilities/*.toml` or the legacy single `capabilities.toml`.
pub fn has_manifest(crate_dir: &Path) -> bool {
    if crate_dir.join("capabilities.toml").is_file() {
        return true;
    }
    let dir = crate_dir.join("capabilities");
    dir.is_dir() && list_toml_files(&dir).is_ok_and(|files| !files.is_empty())
}

/// Load every capability declared by `crate_dir`, reading all `*.toml` files
/// under `capabilities/` in sorted filename order and falling back to (or
/// appending) the legacy single `capabilities.toml` if present.
pub fn load_crate(crate_dir: &Path) -> Result<Vec<Capability>, String> {
    let mut caps = Vec::new();
    let dir = crate_dir.join("capabilities");
    if dir.is_dir() {
        for path in list_toml_files(&dir)? {
            caps.extend(load_manifest_file(&path)?);
        }
    }
    let legacy = crate_dir.join("capabilities.toml");
    if legacy.is_file() {
        caps.extend(load_manifest_file(&legacy)?);
    }
    Ok(caps)
}

/// Turn a capability `name` into a stable lowercase ASCII filename stem
/// (`"Ohm's law"` → `"ohms-law"`).
pub fn slug_for_name(name: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = true;
    for ch in name.chars() {
        match ch {
            '\'' | '\u{2019}' | '\u{2018}' => {}
            c if c.is_ascii_alphanumeric() => {
                slug.push(c.to_ascii_lowercase());
                prev_dash = false;
            }
            _ => {
                if !prev_dash {
                    slug.push('-');
                    prev_dash = true;
                }
            }
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.len() > 64 {
        let cut = slug[..64].rfind('-').unwrap_or(64);
        slug.truncate(cut);
        while slug.ends_with('-') {
            slug.pop();
        }
    }
    if slug.is_empty() {
        "capability".to_string()
    } else {
        slug
    }
}

/// Computes the inclusive-start, exclusive-end line range for capability
/// `idx` in `lines`, attaching any contiguous `#` comment lines directly above
/// `starts[idx]` and trimming trailing blank lines.
fn block_range(lines: &[&str], starts: &[usize], idx: usize) -> (usize, usize) {
    let start = starts[idx];
    let prev_limit = if idx > 0 { starts[idx - 1] + 1 } else { 0 };
    let mut c_start = start;
    while c_start > prev_limit && lines[c_start - 1].trim().starts_with('#') {
        c_start -= 1;
    }
    let mut end = if idx + 1 < starts.len() {
        let mut next = starts[idx + 1];
        while next > start + 1 && lines[next - 1].trim().starts_with('#') {
            next -= 1;
        }
        next
    } else {
        lines.len()
    };
    while end > start + 1 && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    (c_start, end)
}

/// Split a multi-entry `capabilities.toml` text into `(slug, block_toml)`
/// pairs, keeping any contiguous `#` comments directly above each
/// `[[capability]]` header attached to that capability.
pub fn split_manifest_blocks(text: &str) -> Result<Vec<(String, String)>, String> {
    let lines: Vec<&str> = text.lines().collect();
    let starts: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| strip_comment(line).trim() == "[[capability]]")
        .map(|(i, _)| i)
        .collect();
    if starts.is_empty() {
        return Ok(Vec::new());
    }

    let mut used: BTreeMap<String, usize> = BTreeMap::new();
    let mut out = Vec::with_capacity(starts.len());

    for idx in 0..starts.len() {
        let (c_start, end) = block_range(&lines, &starts, idx);
        let mut block = lines[c_start..end].join("\n");
        block.push('\n');
        let parsed = parse(&block).map_err(|e| format!("line {}: {}", e.line, e.message))?;
        let cap = parsed
            .first()
            .ok_or_else(|| "split block contained no capability".to_string())?;
        let base = slug_for_name(&cap.name);
        let count = used.entry(base.clone()).or_insert(0);
        *count += 1;
        let slug = if *count == 1 {
            base
        } else {
            format!("{base}-{count}")
        };
        out.push((slug, block));
    }

    Ok(out)
}

/// Split `crate_dir/capabilities.toml` into `crate_dir/capabilities/<slug>.toml`
/// files and remove the legacy single file. Returns the number of capability
/// files written (`0` if the crate has no legacy `capabilities.toml`).
pub fn migrate_crate(crate_dir: &Path) -> Result<usize, String> {
    let legacy = crate_dir.join("capabilities.toml");
    if !legacy.is_file() {
        return Ok(0);
    }
    let text =
        fs::read_to_string(&legacy).map_err(|e| format!("reading {}: {e}", legacy.display()))?;
    let expected =
        parse(&text).map_err(|e| format!("{}:{}: {}", legacy.display(), e.line, e.message))?;
    let blocks = split_manifest_blocks(&text).map_err(|e| format!("{}: {e}", legacy.display()))?;
    if blocks.len() != expected.len() {
        return Err(format!(
            "{}: split produced {} files for {} capabilities",
            legacy.display(),
            blocks.len(),
            expected.len()
        ));
    }
    let caps_dir = crate_dir.join("capabilities");
    fs::create_dir_all(&caps_dir).map_err(|e| format!("creating {}: {e}", caps_dir.display()))?;
    for (slug, block) in &blocks {
        let out_path = caps_dir.join(format!("{slug}.toml"));
        fs::write(&out_path, block).map_err(|e| format!("writing {}: {e}", out_path.display()))?;
    }
    fs::remove_file(&legacy).map_err(|e| format!("removing {}: {e}", legacy.display()))?;
    Ok(blocks.len())
}

/// Migrate every legacy `crates/*/capabilities.toml` under `root` to
/// `crates/*/capabilities/<slug>.toml`.
pub fn migrate_all(root: &Path) -> Result<(), String> {
    let mut crates_migrated = 0usize;
    let mut caps_written = 0usize;
    for dir in crate::crate_dirs(root)? {
        let count = migrate_crate(&dir)?;
        if count > 0 {
            crates_migrated += 1;
            caps_written += count;
        }
    }
    eprintln!("split-capabilities: wrote {caps_written} file(s) across {crates_migrated} crate(s)");
    Ok(())
}
