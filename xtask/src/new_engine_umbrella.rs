//! Pure text editors for sorted in-place updates of `crates/simbiguity/Cargo.toml`
//! and `crates/simbiguity/src/lib.rs` when scaffolding a new engine.

use crate::new_engine_edits::{join_lines, pascal_case};

/// Inserts `<name>` into `[features]`, `std = [...]`, and `[dependencies]` of
/// `crates/simbiguity/Cargo.toml` in sorted position.
pub fn insert_umbrella_manifest(src: &str, name: &str, version: &str) -> Result<String, String> {
    let crate_name = format!("simbiguity-{name}");
    let feature_prefix = format!("{name} = ");
    if src
        .lines()
        .any(|l| l.trim_start().starts_with(&feature_prefix))
    {
        return Err(format!(
            "feature `{name}` already exists in crates/simbiguity/Cargo.toml"
        ));
    }
    if src.contains(&format!("{crate_name} = ")) {
        return Err(format!(
            "dependency `{crate_name}` already exists in crates/simbiguity/Cargo.toml"
        ));
    }

    let step1 = insert_umbrella_feature(src, name, &crate_name)?;
    let step2 = insert_umbrella_std(&step1, &crate_name)?;
    insert_umbrella_dependency(&step2, &crate_name, version)
}

fn insert_umbrella_feature(src: &str, name: &str, crate_name: &str) -> Result<String, String> {
    let lines: Vec<&str> = src.lines().collect();
    let feat_start = lines
        .iter()
        .position(|l| l.trim() == "[features]")
        .ok_or_else(|| "crates/simbiguity/Cargo.toml missing `[features]`".to_string())?;
    let feat_end = lines[feat_start + 1..]
        .iter()
        .position(|l| l.trim().starts_with('['))
        .map_or(lines.len(), |rel| feat_start + 1 + rel);

    let mut insert_at: Option<usize> = None;
    let mut std_idx: Option<usize> = None;
    let mut last_feature_idx: Option<usize> = None;

    for (idx, line) in lines.iter().enumerate().take(feat_end).skip(feat_start + 1) {
        let trimmed = line.trim();
        let Some((key, _)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key == "default" {
            continue;
        }
        if key == "std" {
            std_idx = Some(idx);
            break;
        }
        last_feature_idx = Some(idx);
        if insert_at.is_none() && name < key {
            insert_at = Some(idx);
        }
    }

    let target = insert_at
        .or(std_idx)
        .or_else(|| last_feature_idx.map(|i| i + 1))
        .unwrap_or(feat_end);
    let new_line = format!("{name} = [\"dep:{crate_name}\", \"core\"]");
    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
    out.insert(target, new_line);
    Ok(join_lines(&out, src.ends_with('\n')))
}

fn insert_umbrella_std(src: &str, crate_name: &str) -> Result<String, String> {
    let entry = format!("{crate_name}?/std");
    let lines: Vec<&str> = src.lines().collect();
    let std_start = lines
        .iter()
        .position(|l| l.trim_start().starts_with("std = ["))
        .ok_or_else(|| "crates/simbiguity/Cargo.toml missing `std = [...]`".to_string())?;

    let mut std_end = std_start;
    while std_end < lines.len() && !lines[std_end].contains(']') {
        std_end += 1;
    }
    if std_end >= lines.len() {
        return Err("unterminated `std = [` array in crates/simbiguity/Cargo.toml".to_string());
    }

    let block = lines[std_start..=std_end].join("\n");
    let mut entries: Vec<String> = block
        .split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect();
    if entries.iter().any(|e| e == &entry) {
        return Err(format!("`{entry}` already exists in `std = [...]`"));
    }
    entries.push(entry);
    entries.sort();

    let mut rendered = Vec::with_capacity(entries.len() + 2);
    rendered.push("std = [".to_string());
    for item in &entries {
        rendered.push(format!("    \"{item}\","));
    }
    rendered.push("]".to_string());

    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 2);
    for l in &lines[..std_start] {
        out.push((*l).to_string());
    }
    out.extend(rendered);
    for l in &lines[std_end + 1..] {
        out.push((*l).to_string());
    }
    Ok(join_lines(&out, src.ends_with('\n')))
}

fn insert_umbrella_dependency(
    src: &str,
    crate_name: &str,
    version: &str,
) -> Result<String, String> {
    let lines: Vec<&str> = src.lines().collect();
    let deps_start = lines
        .iter()
        .position(|l| l.trim() == "[dependencies]")
        .ok_or_else(|| "crates/simbiguity/Cargo.toml missing `[dependencies]`".to_string())?;
    let deps_end = lines[deps_start + 1..]
        .iter()
        .position(|l| l.trim().starts_with('['))
        .map_or(lines.len(), |rel| deps_start + 1 + rel);

    let mut insert_at: Option<usize> = None;
    let mut last_dep_idx: Option<usize> = None;
    for (idx, line) in lines.iter().enumerate().take(deps_end).skip(deps_start + 1) {
        let trimmed = line.trim();
        let Some((key, _)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        last_dep_idx = Some(idx);
        if insert_at.is_none() && crate_name < key {
            insert_at = Some(idx);
        }
    }

    let target = insert_at
        .or_else(|| last_dep_idx.map(|i| i + 1))
        .unwrap_or(deps_end);
    let new_line = format!(
        "{crate_name} = {{ path = \"../{crate_name}\", version = \"{version}\", optional = true }}"
    );
    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
    out.insert(target, new_line);
    Ok(join_lines(&out, src.ends_with('\n')))
}

/// Inserts the `pub use simbiguity_<name> as <name>;` re-export into
/// `crates/simbiguity/src/lib.rs`, and also inserts the sorted prelude entry
/// when `pub mod prelude {` is declared inline in `lib.rs`.
pub fn insert_umbrella_lib(
    src: &str,
    name: &str,
    title: &str,
    blurb: &str,
) -> Result<String, String> {
    let cfg_attr = format!("#[cfg(feature = \"{name}\")]");
    if src.contains(&cfg_attr) {
        return Err(format!(
            "feature `{name}` already exists in crates/simbiguity/src/lib.rs"
        ));
    }

    let step1 = insert_umbrella_reexport(src, name, title, blurb)?;
    if step1.lines().any(|l| l.trim() == "pub mod prelude;") {
        Ok(step1)
    } else {
        insert_umbrella_prelude(&step1, name)
    }
}

/// Inserts the sorted `#[cfg(feature = "<name>")] pub use ...;` block into a
/// standalone `crates/simbiguity/src/prelude.rs` module file.
pub fn insert_umbrella_prelude_file(src: &str, name: &str) -> Result<String, String> {
    let cfg_attr = format!("#[cfg(feature = \"{name}\")]");
    if src.contains(&cfg_attr) {
        return Err(format!(
            "feature `{name}` already exists in crates/simbiguity/src/prelude.rs"
        ));
    }
    let lines: Vec<&str> = src.lines().collect();
    let (section_start, section_end) = find_engine_prelude_bounds(&lines, 0, lines.len());
    insert_prelude_entry(
        &lines,
        section_start,
        section_end,
        name,
        "",
        src.ends_with('\n'),
    )
}

fn insert_umbrella_reexport(
    src: &str,
    name: &str,
    title: &str,
    blurb: &str,
) -> Result<String, String> {
    let lines: Vec<&str> = src.lines().collect();
    let anchor = lines
        .iter()
        .position(|l| l.trim() == "#[cfg(feature = \"circuits-view\")]")
        .map(|idx| {
            let mut start = idx;
            while start > 0 && lines[start - 1].trim_start().starts_with("///") {
                start -= 1;
            }
            start
        })
        .or_else(|| lines.iter().position(|l| l.starts_with("pub mod prelude")))
        .ok_or_else(|| "crates/simbiguity/src/lib.rs missing re-export anchor".to_string())?;

    let mut block = vec![
        format!("/// {title}: {blurb} ([`simbiguity_{name}`])."),
        format!("#[cfg(feature = \"{name}\")]"),
        format!("pub use simbiguity_{name} as {name};"),
        String::new(),
    ];

    let mut out: Vec<String> = Vec::with_capacity(lines.len() + block.len());
    for l in &lines[..anchor] {
        out.push((*l).to_string());
    }
    out.append(&mut block);
    for l in &lines[anchor..] {
        out.push((*l).to_string());
    }
    Ok(join_lines(&out, src.ends_with('\n')))
}

fn find_engine_prelude_bounds(
    lines: &[&str],
    range_start: usize,
    range_end: usize,
) -> (usize, usize) {
    let mut start = range_start;
    for (idx, line) in lines.iter().enumerate().take(range_end).skip(range_start) {
        if line.trim() == "#[cfg(feature = \"aeolian\")]" {
            start = idx;
            break;
        }
    }

    let mut end = range_end;
    for (idx, line) in lines.iter().enumerate().take(range_end).skip(start) {
        if line.trim() == "#[cfg(feature = \"anim\")]" {
            end = idx;
            while end > start && lines[end - 1].trim().is_empty() {
                end -= 1;
            }
            break;
        }
    }

    (start, end)
}

fn locate_prelude_engine_bounds(lines: &[&str]) -> Result<(usize, usize), String> {
    let prelude_start = lines
        .iter()
        .position(|l| l.trim() == "pub mod prelude {")
        .ok_or_else(|| "crates/simbiguity/src/lib.rs missing `pub mod prelude {`".to_string())?;
    let prelude_end = lines[prelude_start + 1..]
        .iter()
        .position(|l| l == &"}")
        .map(|rel| prelude_start + 1 + rel)
        .ok_or_else(|| {
            "unterminated `pub mod prelude` in crates/simbiguity/src/lib.rs".to_string()
        })?;

    Ok(find_engine_prelude_bounds(
        lines,
        prelude_start + 1,
        prelude_end,
    ))
}

fn format_prelude_use_block(name: &str, indent: &str) -> Vec<String> {
    let pascal = pascal_case(name);
    let single_line = format!(
        "{indent}pub use simbiguity_{name}::{{{pascal}Error, {pascal}Params, {pascal}Sim, {pascal}Snapshot, {pascal}State}};"
    );
    let mut block = vec![format!("{indent}#[cfg(feature = \"{name}\")]")];
    if single_line.len() <= 100 {
        block.push(single_line);
    } else {
        block.push(format!("{indent}pub use simbiguity_{name}::{{"));
        block.push(format!(
            "{indent}    {pascal}Error, {pascal}Params, {pascal}Sim, {pascal}Snapshot, {pascal}State,"
        ));
        block.push(format!("{indent}}};"));
    }
    block
}

fn insert_prelude_entry(
    lines: &[&str],
    section_start: usize,
    section_end: usize,
    name: &str,
    indent: &str,
    trailing_newline: bool,
) -> Result<String, String> {
    let mut insert_at = section_end;
    for (idx, line) in lines
        .iter()
        .enumerate()
        .take(section_end)
        .skip(section_start)
    {
        if let Some(existing) = line
            .trim()
            .strip_prefix("#[cfg(feature = \"")
            .and_then(|rest| rest.strip_suffix("\")]"))
        {
            if name < existing {
                insert_at = idx;
                break;
            }
        }
    }

    let block = format_prelude_use_block(name, indent);
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + block.len());
    for l in &lines[..insert_at] {
        out.push((*l).to_string());
    }
    out.extend(block);
    for l in &lines[insert_at..] {
        out.push((*l).to_string());
    }
    Ok(join_lines(&out, trailing_newline))
}

fn insert_umbrella_prelude(src: &str, name: &str) -> Result<String, String> {
    let lines: Vec<&str> = src.lines().collect();
    let (section_start, section_end) = locate_prelude_engine_bounds(&lines)?;
    insert_prelude_entry(
        &lines,
        section_start,
        section_end,
        name,
        "    ",
        src.ends_with('\n'),
    )
}
