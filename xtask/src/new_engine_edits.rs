//! Pure text editors for sorted in-place updates of central registry files
//! when scaffolding a new engine with `cargo xtask new-engine`.
//!
//! Each function takes the current file text, inserts the new engine entry in
//! sorted position, refuses duplicates, and leaves all other lines untouched.

pub use crate::new_engine_umbrella::{
    insert_umbrella_lib, insert_umbrella_manifest, insert_umbrella_prelude_file,
};

/// Converts a lowercase engine identifier (e.g. `tides2`) to PascalCase (`Tides2`).
pub fn pascal_case(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => {
            let mut out = String::with_capacity(name.len());
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

/// Inserts `("simbiguity-<name>", Layer::Engine),` in sorted position among the
/// `Layer::Engine` rows of `repo-rules/src/layers.rs`.
pub fn insert_layer_row(src: &str, name: &str) -> Result<String, String> {
    let crate_name = format!("simbiguity-{name}");
    let entries = repo_rules::layers::parse_layer_table_source(src)?;
    if entries.iter().any(|(n, _)| n == &crate_name) {
        return Err(format!("`{crate_name}` already exists in LAYER_TABLE"));
    }

    let new_line = format!("    (\"{crate_name}\", Layer::Engine),");
    let lines: Vec<&str> = src.lines().collect();
    let mut insert_at: Option<usize> = None;
    let mut last_engine_idx: Option<usize> = None;

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let Some(after_open) = trimmed.strip_prefix("(\"") else {
            continue;
        };
        let Some((existing, rest)) = after_open.split_once("\",") else {
            continue;
        };
        if !rest.trim().starts_with("Layer::Engine") {
            continue;
        }
        last_engine_idx = Some(idx);
        if insert_at.is_none() && crate_name.as_str() < existing {
            insert_at = Some(idx);
        }
    }

    let target_idx = match (insert_at, last_engine_idx) {
        (Some(idx), _) => idx,
        (None, Some(last)) => last + 1,
        (None, None) => return Err("no `Layer::Engine` rows found in LAYER_TABLE".to_string()),
    };

    let mut out_lines: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
    out_lines.insert(target_idx, new_line);
    Ok(join_lines(&out_lines, src.ends_with('\n')))
}

/// Edits `ARCHITECTURE.md` in three places: the Engines diagram comma list,
/// the `| 3 Engines |` table cell, and the `| 6 Bridges |` table cell.
pub fn insert_architecture_md(src: &str, name: &str) -> Result<String, String> {
    let engine_crate = format!("simbiguity-{name}");
    let bridge_crate = format!("simbiguity-{name}-wasm");
    if src.contains(&format!("`{engine_crate}`")) {
        return Err(format!(
            "`{engine_crate}` already exists in ARCHITECTURE.md"
        ));
    }
    if src.contains(&format!("`{bridge_crate}`")) {
        return Err(format!(
            "`{bridge_crate}` already exists in ARCHITECTURE.md"
        ));
    }

    let step1 = insert_into_architecture_diagram(src, name)?;
    let step2 = insert_into_layer_table_cell(&step1, "| 3 Engines |", &engine_crate)?;
    insert_into_layer_table_cell(&step2, "| 6 Bridges |", &bridge_crate)
}

fn insert_into_architecture_diagram(src: &str, name: &str) -> Result<String, String> {
    const RIGHT_COL: usize = 41;
    let lines: Vec<&str> = src.lines().collect();
    let header_idx = lines
        .iter()
        .position(|l| l.contains("3  Engines") && l.contains("4  Presentation"))
        .ok_or_else(|| "ARCHITECTURE.md missing `3  Engines` diagram header".to_string())?;

    let mut end_idx = header_idx + 1;
    while end_idx < lines.len() && !lines[end_idx].trim_start().starts_with("(may use 1 and 2") {
        end_idx += 1;
    }
    if end_idx >= lines.len() {
        return Err("ARCHITECTURE.md missing `(may use 1 and 2` diagram footer".to_string());
    }

    let mut engines = Vec::new();
    let mut right_cols: Vec<String> = Vec::new();
    for line in &lines[header_idx + 1..end_idx] {
        let (left, right) = split_diagram_line(line, RIGHT_COL);
        if !right.is_empty() {
            right_cols.push(right.to_string());
        }
        for token in left.split(',') {
            let clean = token.trim();
            if !clean.is_empty() {
                engines.push(clean.to_string());
            }
        }
    }
    if engines.iter().any(|e| e == name) {
        return Err(format!(
            "`{name}` already exists in ARCHITECTURE.md diagram"
        ));
    }
    engines.push(name.to_string());
    engines.sort();

    let wrapped = wrap_engine_diagram_lines(&engines, &right_cols, RIGHT_COL);

    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 2);
    for l in &lines[..=header_idx] {
        out.push((*l).to_string());
    }
    out.extend(wrapped);
    for l in &lines[end_idx..] {
        out.push((*l).to_string());
    }
    Ok(join_lines(&out, src.ends_with('\n')))
}

fn split_diagram_line(line: &str, right_col: usize) -> (&str, &str) {
    if line.len() > right_col && line.is_char_boundary(right_col) {
        let right = line[right_col..].trim();
        let has_right_annotation = right.starts_with("render,")
            || right.starts_with("(may use")
            || right.starts_with("never an engine");
        if has_right_annotation {
            return (&line[..right_col], right);
        }
    }
    (line, "")
}

fn wrap_engine_diagram_lines(
    engines: &[String],
    right_cols: &[String],
    right_col: usize,
) -> Vec<String> {
    let indent = "     ";
    let mut rows: Vec<Vec<&str>> = Vec::new();
    let mut cur: Vec<&str> = Vec::new();
    let mut cur_len = indent.len();

    for (idx, eng) in engines.iter().enumerate() {
        let row_idx = rows.len();
        let max_len = if row_idx < right_cols.len() {
            right_col - 1
        } else {
            52
        };
        let is_last = idx + 1 == engines.len();
        let extra = if cur.is_empty() { 0 } else { 2 } + eng.len() + if is_last { 0 } else { 1 };
        if !cur.is_empty() && cur_len + extra > max_len {
            rows.push(cur);
            cur = vec![eng.as_str()];
            cur_len = indent.len() + eng.len();
        } else {
            if !cur.is_empty() {
                cur_len += 2;
            }
            cur.push(eng.as_str());
            cur_len += eng.len();
        }
    }
    if !cur.is_empty() {
        rows.push(cur);
    }

    let mut out = Vec::with_capacity(rows.len());
    for (row_idx, row) in rows.iter().enumerate() {
        let is_last_row = row_idx + 1 == rows.len();
        let mut left = format!("{indent}{}", row.join(", "));
        if !is_last_row {
            left.push(',');
        }
        if let Some(right) = right_cols.get(row_idx) {
            let pad = right_col.saturating_sub(left.len()).max(1);
            out.push(format!("{left}{}{right}", " ".repeat(pad)));
        } else {
            out.push(left);
        }
    }
    out
}

fn insert_into_layer_table_cell(
    src: &str,
    row_prefix: &str,
    crate_name: &str,
) -> Result<String, String> {
    let lines: Vec<&str> = src.lines().collect();
    let row_idx = lines
        .iter()
        .position(|l| l.starts_with(row_prefix))
        .ok_or_else(|| format!("ARCHITECTURE.md missing `{row_prefix}` row"))?;

    let row = lines[row_idx];
    let parts: Vec<&str> = row.split('|').collect();
    if parts.len() < 4 {
        return Err(format!("malformed ARCHITECTURE.md table row: {row}"));
    }
    let cell = parts[2].trim();
    let mut items: Vec<String> = cell
        .split(',')
        .map(|s| s.trim().trim_matches('`').to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if items.iter().any(|item| item == crate_name) {
        return Err(format!("`{crate_name}` already exists in `{row_prefix}`"));
    }
    items.push(crate_name.to_string());
    items.sort();

    let formatted = items
        .iter()
        .map(|item| format!("`{item}`"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut new_parts: Vec<String> = parts.iter().map(|p| (*p).to_string()).collect();
    new_parts[2] = format!(" {formatted} ");
    let updated_row = new_parts.join("|");

    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
    out[row_idx] = updated_row;
    Ok(join_lines(&out, src.ends_with('\n')))
}

/// Appends a `### <name>: ...` API table section to `site/docs/browser-api.md`
/// covering every export of the new bridge so `bridge_api_tests` passes.
pub fn append_browser_api_section(
    src: &str,
    name: &str,
    exports: &[String],
) -> Result<String, String> {
    let heading = format!("### {name}:");
    if src.lines().any(|l| l.starts_with(&heading)) {
        return Err(format!(
            "section `{heading}` already exists in site/docs/browser-api.md"
        ));
    }
    if exports.is_empty() {
        return Err("cannot append browser-api.md section with zero exports".to_string());
    }

    let mut status = Vec::new();
    let mut simulation = Vec::new();
    for exp in exports {
        if exp.ends_with("_abi_version") || exp.contains("_last_error_") {
            status.push(exp.as_str());
        } else {
            simulation.push(exp.as_str());
        }
    }
    status.sort_unstable();
    simulation.sort_unstable();

    let fmt_list = |items: &[&str]| -> String {
        items
            .iter()
            .map(|e| format!("`{e}`"))
            .collect::<Vec<_>>()
            .join(", ")
    };

    let mut out = src.trim_end_matches('\n').to_string();
    out.push_str(&format!(
        "\n\n### {name}: `simbiguity_{name}_wasm.wasm`, `engines/{name}.js`\n\n\
         | Group | Exports |\n\
         |---|---|\n"
    ));
    if !status.is_empty() {
        out.push_str(&format!("| status | {} |\n", fmt_list(&status)));
    }
    if !simulation.is_empty() {
        out.push_str(&format!("| simulation | {} |\n", fmt_list(&simulation)));
    }
    Ok(out)
}

pub(crate) fn join_lines(lines: &[String], trailing_newline: bool) -> String {
    let mut out = lines.join("\n");
    if trailing_newline {
        out.push('\n');
    }
    out
}
