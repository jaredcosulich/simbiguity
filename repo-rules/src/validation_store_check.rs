//! Workspace manifest loading and CSV provenance validation for real-world
//! validation datasets (`crates/*/validation/`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::capabilities::{proves, source_tests};
use crate::validation_store::{ValidationManifest, MAX_DATASET_BYTES};
use crate::validation_store_parse::parse;

fn list_files_with_ext(dir: &Path, ext: &str) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("reading {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()) == Some(ext))
        .collect();
    files.sort();
    Ok(files)
}

/// Loads every validation manifest under `crate_dir/validation/*.toml` in sorted order.
pub fn load_crate(crate_dir: &Path) -> Result<Vec<ValidationManifest>, String> {
    let dir = crate_dir.join("validation");
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let krate = crate_dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut out = Vec::new();
    for path in list_files_with_ext(&dir, "toml")? {
        let text =
            fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        let mut manifest =
            parse(&text).map_err(|e| format!("{}:{}: {}", path.display(), e.line, e.message))?;
        manifest.krate = krate.clone();
        out.push(manifest);
    }
    Ok(out)
}

/// Loads every validation manifest across all crates under `root/crates/`.
pub fn load_all(root: &Path) -> Result<Vec<ValidationManifest>, String> {
    let mut out = Vec::new();
    for dir in crate::crate_dirs(root)? {
        out.extend(load_crate(&dir)?);
    }
    Ok(out)
}

#[derive(Default)]
struct ProvenanceFlags {
    source: bool,
    year: bool,
    url: bool,
    table_or_figure: bool,
    method: bool,
    licence: bool,
    units: bool,
}

fn record_header_line(
    path: &Path,
    line: &str,
    flags: &mut ProvenanceFlags,
    errors: &mut Vec<String>,
) {
    let body = line.trim_start_matches('#').trim();
    let Some((key, val)) = body.split_once(':') else {
        return;
    };
    let v = val.trim();
    match key.trim().to_ascii_lowercase().as_str() {
        "source" if !v.is_empty() => flags.source = true,
        "year" => {
            if v.len() == 4 && v.bytes().all(|b| b.is_ascii_digit()) {
                flags.year = true;
            } else {
                errors.push(format!(
                    "{}: `# year:` must be a 4-digit year, found `{v}`",
                    path.display()
                ));
            }
        }
        "url" => {
            if v.starts_with("https://") || v.starts_with("http://") {
                flags.url = true;
            } else {
                errors.push(format!(
                    "{}: `# url:` must start with http(s)://, found `{v}`",
                    path.display()
                ));
            }
        }
        "table" | "figure" if !v.is_empty() => flags.table_or_figure = true,
        "method" => {
            let lower = v.to_ascii_lowercase();
            if lower.starts_with("transcribed")
                || lower.starts_with("digitised")
                || lower.starts_with("digitized")
            {
                flags.method = true;
            } else {
                errors.push(format!(
                    "{}: `# method:` must start with `transcribed` or `digitised`, found `{v}`",
                    path.display()
                ));
            }
        }
        "licence" | "license" if !v.is_empty() => flags.licence = true,
        "units" if !v.is_empty() => flags.units = true,
        _ => {}
    }
}

fn scan_provenance_headers(
    path: &Path,
    text: &str,
    errors: &mut Vec<String>,
) -> (ProvenanceFlags, usize) {
    let mut flags = ProvenanceFlags::default();
    let mut header_done = false;
    let mut non_comment_lines = 0usize;

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if !header_done && line.starts_with('#') {
            record_header_line(path, line, &mut flags, errors);
        } else {
            header_done = true;
            if !line.starts_with('#') {
                non_comment_lines += 1;
            }
        }
    }
    (flags, non_comment_lines)
}

/// Validates one CSV dataset file's size, `#` provenance header block, and non-empty data rows.
pub fn check_dataset_provenance(path: &Path) -> Vec<String> {
    let mut errors = Vec::new();
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(e) => {
            errors.push(format!("{}: cannot stat dataset ({e})", path.display()));
            return errors;
        }
    };
    if meta.len() as usize > MAX_DATASET_BYTES {
        errors.push(format!(
            "{}: dataset size {} bytes exceeds {} byte limit",
            path.display(),
            meta.len(),
            MAX_DATASET_BYTES
        ));
    }
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            errors.push(format!("{}: cannot read dataset ({e})", path.display()));
            return errors;
        }
    };

    let (flags, non_comment_lines) = scan_provenance_headers(path, &text, &mut errors);
    for (ok, label) in [
        (flags.source, "# source:"),
        (flags.year, "# year:"),
        (flags.url, "# url:"),
        (flags.table_or_figure, "# table: or # figure:"),
        (flags.method, "# method:"),
        (flags.licence, "# licence:"),
        (flags.units, "# units:"),
    ] {
        if !ok {
            errors.push(format!(
                "{}: missing required provenance header `{label}`",
                path.display()
            ));
        }
    }

    if non_comment_lines < 2 {
        errors.push(format!(
            "{}: CSV must have a column header plus at least one data row (found {} non-comment line(s))",
            path.display(),
            non_comment_lines
        ));
    }
    errors
}

fn check_crate_validations(
    crate_dir: &Path,
    seen_ids: &mut BTreeSet<String>,
    violations: &mut Vec<String>,
) -> Result<(), String> {
    let val_dir = crate_dir.join("validation");
    if !val_dir.is_dir() {
        return Ok(());
    }
    let krate = crate_dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let tests = source_tests(crate_dir);

    for path in list_files_with_ext(&val_dir, "toml")? {
        let text =
            fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        let manifest = match parse(&text) {
            Ok(m) => m,
            Err(e) => {
                violations.push(format!("{}:{}: {}", path.display(), e.line, e.message));
                continue;
            }
        };
        if !seen_ids.insert(manifest.id.clone()) {
            violations.push(format!(
                "{}: duplicate validation id `{}`",
                path.display(),
                manifest.id
            ));
        }
        if !tests.iter().any(|(m, n)| proves(&manifest.proves, m, n)) {
            violations.push(format!(
                "{krate} › {}: `proves = \"{}\"` matched no test in source",
                manifest.id, manifest.proves
            ));
        }
        if let Some(rel) = &manifest.dataset {
            let data_path = val_dir.join(rel);
            if !data_path.is_file() {
                violations.push(format!(
                    "{krate} › {}: dataset `{rel}` does not exist at {}",
                    manifest.id,
                    data_path.display()
                ));
            } else {
                violations.extend(check_dataset_provenance(&data_path));
            }
        }
    }

    let data_dir = val_dir.join("data");
    if data_dir.is_dir() {
        for csv_path in list_files_with_ext(&data_dir, "csv")? {
            violations.extend(check_dataset_provenance(&csv_path));
        }
    }
    Ok(())
}

/// Checks every validation manifest and CSV dataset across the workspace.
///
/// Returns a list of human-readable violation strings (empty means clean).
pub fn check_workspace(root: &Path) -> Result<Vec<String>, String> {
    let mut violations = Vec::new();
    let mut seen_ids = BTreeSet::new();
    for crate_dir in crate::crate_dirs(root)? {
        check_crate_validations(&crate_dir, &mut seen_ids, &mut violations)?;
    }
    Ok(violations)
}
