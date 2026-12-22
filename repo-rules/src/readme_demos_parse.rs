//! Zero-dependency TOML subset parser for `site/demos/<slug>/demo.toml`.
//!
//! Understands `"..."` basic strings, `"""..."""` multi-line basic strings,
//! string arrays, unsigned integers, booleans, and `#` comments.

use crate::readme_demos::{DemoMeta, RealismConfig};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Root,
    Interaction,
    Realism,
}

/// Parse one `demo.toml` file for directory `slug`.
///
/// Understands only the small TOML subset `demo.toml` uses (`"..."` basic
/// strings, `"""..."""` multi-line basic strings, string arrays, unsigned
/// integers, floats, booleans, `[interaction]` and `[realism]` tables, and
/// `#` comments) so `repo-rules` stays zero-dep.
pub fn parse_demo_toml(slug: &str, text: &str) -> Result<DemoMeta, String> {
    let mut fields = ParsedFields::default();
    let mut section = Section::Root;

    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line_no = i + 1;
        let raw = lines[i];
        let trimmed = strip_comment(raw).trim();
        i += 1;
        if trimmed.is_empty() {
            continue;
        }
        if let Some(table) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            match table.trim() {
                "interaction" => {
                    section = Section::Interaction;
                    continue;
                }
                "realism" => {
                    section = Section::Realism;
                    fields.realism.get_or_insert_with(RealismConfig::default);
                    continue;
                }
                other => {
                    return Err(format_err(
                        slug,
                        line_no,
                        format!("unknown table `[{other}]`"),
                    ));
                }
            }
        }
        let Some((key, rest)) = trimmed.split_once('=') else {
            return Err(format_err(
                slug,
                line_no,
                format!("expected `key = value`, found `{trimmed}`"),
            ));
        };
        let key = key.trim();
        let raw_after_eq = raw
            .split_once('=')
            .map(|(_, v)| v.trim_start())
            .unwrap_or("");

        match section {
            Section::Root => apply_field(&mut fields, key, raw_after_eq, rest, &lines, &mut i),
            Section::Interaction => apply_interaction_field(&mut fields, key, rest),
            Section::Realism => {
                let realism = fields.realism.get_or_insert_with(RealismConfig::default);
                apply_realism_field(realism, key, rest)
            }
        }
        .map_err(|m| format_err(slug, line_no, m))?;
    }

    finish_demo_meta(slug, fields)
}

fn apply_interaction_field(fields: &mut ParsedFields, key: &str, rest: &str) -> Result<(), String> {
    match key {
        "kind" => {
            let val = parse_string(rest.trim())?;
            validate_interaction_kind(&val)?;
            fields.interaction = Some(val);
            Ok(())
        }
        other => Err(format!("unknown key `{other}` in `[interaction]`")),
    }
}

/// Validates a demo `[interaction]` kind: `orbit`, `walk`, `slider:<id>`, or
/// `click:<selector>`.
pub fn validate_interaction_kind(kind: &str) -> Result<(), String> {
    if kind == "orbit" || kind == "walk" {
        return Ok(());
    }
    if let Some(id) = kind.strip_prefix("slider:") {
        if !id.trim().is_empty() {
            return Ok(());
        }
    }
    if let Some(selector) = kind.strip_prefix("click:") {
        if !selector.trim().is_empty() {
            return Ok(());
        }
    }
    Err(format!(
        "invalid interaction `{kind}`; expected `orbit`, `walk`, `slider:<id>`, or `click:<selector>`"
    ))
}

fn apply_realism_field(realism: &mut RealismConfig, key: &str, rest: &str) -> Result<(), String> {
    let val = rest.trim();
    match key {
        "view_3d" => realism.view_3d = parse_bool_flag("view_3d", val)?,
        "pose" => realism.pose = parse_string(val)?,
        "hash" => realism.hash = parse_string(val)?,
        "seed" => {
            realism.seed = val
                .parse::<u64>()
                .map_err(|_| format!("expected non-negative integer for `seed`, found `{val}`"))?;
        }
        "time" => {
            let t = val
                .parse::<f64>()
                .map_err(|_| format!("expected finite number for `time`, found `{val}`"))?;
            if !t.is_finite() || t < 0.0 {
                return Err(format!(
                    "expected non-negative finite number for `time`, found `{val}`"
                ));
            }
            realism.time = t;
        }
        "settle_frames" => realism.settle_frames = parse_order_value("settle_frames", val)?,
        "stability_frames" => {
            realism.stability_frames = parse_order_value("stability_frames", val)?;
        }
        other => return Err(format!("unknown [realism] key `{other}`")),
    }
    Ok(())
}

fn apply_field(
    fields: &mut ParsedFields,
    key: &str,
    raw_after_eq: &str,
    rest: &str,
    lines: &[&str],
    i: &mut usize,
) -> Result<(), String> {
    match key {
        "title" => fields.title = Some(parse_string(rest.trim())?),
        "blurb" => fields.blurb = Some(parse_blurb_value(raw_after_eq, rest, lines, i)?),
        "crates" => {
            let buf = collect_array_value(rest, lines, i);
            fields.crates = parse_string_array(&buf)?;
        }
        "order" => fields.order = Some(parse_order_value("order", rest.trim())?),
        "readme" => fields.readme = parse_readme_flag(rest.trim())?,
        "capabilities" => {
            let buf = collect_array_value(rest, lines, i);
            fields.capabilities = parse_string_array(&buf)?;
        }
        "description" => {
            fields.description = Some(parse_blurb_value(raw_after_eq, rest, lines, i)?);
        }
        "manifest_title" => fields.manifest_title = Some(parse_string(rest.trim())?),
        "thumbnail" => fields.thumbnail = Some(parse_string(rest.trim())?),
        "manifest_order" => {
            fields.manifest_order = Some(parse_order_value("manifest_order", rest.trim())?);
        }
        other => return Err(format!("unknown key `{other}`")),
    }
    Ok(())
}

struct ParsedFields {
    title: Option<String>,
    blurb: Option<String>,
    crates: Vec<String>,
    order: Option<u32>,
    readme: bool,
    capabilities: Vec<String>,
    description: Option<String>,
    manifest_title: Option<String>,
    thumbnail: Option<String>,
    manifest_order: Option<u32>,
    interaction: Option<String>,
    realism: Option<RealismConfig>,
}

impl Default for ParsedFields {
    fn default() -> Self {
        Self {
            title: None,
            blurb: None,
            crates: Vec::new(),
            order: None,
            readme: true,
            capabilities: Vec::new(),
            description: None,
            manifest_title: None,
            thumbnail: None,
            manifest_order: None,
            interaction: None,
            realism: None,
        }
    }
}

fn finish_demo_meta(slug: &str, fields: ParsedFields) -> Result<DemoMeta, String> {
    let title = fields
        .title
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("{slug}/demo.toml: missing non-empty `title`"))?;
    let blurb = fields
        .blurb
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("{slug}/demo.toml: missing non-empty `blurb`"))?;

    Ok(DemoMeta {
        slug: slug.to_string(),
        title,
        blurb,
        crates: fields.crates,
        order: fields.order,
        readme: fields.readme,
        capabilities: fields.capabilities,
        description: fields.description,
        manifest_title: fields.manifest_title,
        thumbnail: fields.thumbnail,
        manifest_order: fields.manifest_order,
        interaction: fields.interaction,
        realism: fields.realism,
    })
}

fn parse_blurb_value(
    raw_after_eq: &str,
    rest: &str,
    lines: &[&str],
    i: &mut usize,
) -> Result<String, String> {
    // Use the raw line after `=` when checking for a multi-line `"""` so
    // `#` characters inside the string (e.g. URL fragments) are preserved.
    if let Some(after_open) = raw_after_eq.strip_prefix("\"\"\"") {
        parse_multiline_string(after_open, lines, i)
    } else {
        parse_string(rest.trim())
    }
}

fn collect_array_value(rest: &str, lines: &[&str], i: &mut usize) -> String {
    let mut buf = rest.trim().to_string();
    while buf.starts_with('[') && !buf.trim_end().ends_with(']') && *i < lines.len() {
        buf.push(' ');
        buf.push_str(strip_comment(lines[*i]).trim());
        *i += 1;
    }
    buf
}

fn parse_order_value(key: &str, raw: &str) -> Result<u32, String> {
    raw.parse::<u32>()
        .map_err(|_| format!("expected non-negative integer for `{key}`, found `{raw}`"))
}

fn parse_readme_flag(raw: &str) -> Result<bool, String> {
    parse_bool_flag("readme", raw)
}

fn parse_bool_flag(key: &str, raw: &str) -> Result<bool, String> {
    match raw {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(format!(
            "expected `true` or `false` for `{key}`, found `{other}`"
        )),
    }
}

fn format_err(slug: &str, line_no: usize, message: String) -> String {
    format!("{slug}/demo.toml:{line_no}: {message}")
}

fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        match c {
            '\\' if in_str => escaped = !escaped,
            '"' if !escaped => in_str = !in_str,
            '#' if !in_str => return &line[..i],
            _ => escaped = false,
        }
        if c != '\\' {
            escaped = false;
        }
    }
    line
}

fn parse_multiline_string(
    first_rest: &str,
    lines: &[&str],
    i: &mut usize,
) -> Result<String, String> {
    if let Some((body, trailing)) = first_rest.split_once("\"\"\"") {
        let trailing = strip_comment(trailing).trim();
        if !trailing.is_empty() {
            return Err(format!("unexpected text after `\"\"\"`: `{trailing}`"));
        }
        return unescape_basic(body);
    }

    let mut raw = String::new();
    // Standard TOML: a newline immediately after the opening `"""` is trimmed.
    if !first_rest.is_empty() {
        raw.push_str(first_rest);
        raw.push('\n');
    }
    while *i < lines.len() {
        let line = lines[*i];
        *i += 1;
        if let Some((before, trailing)) = line.split_once("\"\"\"") {
            let trailing = strip_comment(trailing).trim();
            if !trailing.is_empty() {
                return Err(format!("unexpected text after `\"\"\"`: `{trailing}`"));
            }
            raw.push_str(before);
            return unescape_basic(raw.trim_end_matches('\n'));
        }
        raw.push_str(line);
        raw.push('\n');
    }
    Err("unterminated multi-line `\"\"\"` string".into())
}

fn parse_string(value: &str) -> Result<String, String> {
    let (s, rest) = take_string(value.trim())?;
    if !rest.trim().is_empty() {
        return Err(format!("unexpected text after string: `{}`", rest.trim()));
    }
    Ok(s)
}

fn take_string(value: &str) -> Result<(String, &str), String> {
    let body = value
        .strip_prefix('"')
        .ok_or_else(|| format!("expected a \"string\", found `{value}`"))?;
    let mut out = String::new();
    let mut chars = body.char_indices();
    while let Some((idx, c)) = chars.next() {
        match c {
            '"' => return Ok((out, &body[idx + 1..])),
            '\\' => push_escape(&mut out, chars.next().map(|(_, e)| e))?,
            c => out.push(c),
        }
    }
    Err("unterminated string".into())
}

fn unescape_basic(body: &str) -> Result<String, String> {
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            push_escape(&mut out, chars.next())?;
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

fn push_escape(out: &mut String, esc: Option<char>) -> Result<(), String> {
    match esc {
        Some('n') => out.push('\n'),
        Some('t') => out.push('\t'),
        Some('"') => out.push('"'),
        Some('\\') => out.push('\\'),
        other => return Err(format!("unsupported escape `\\{}`", other.unwrap_or(' '))),
    }
    Ok(())
}

fn parse_string_array(value: &str) -> Result<Vec<String>, String> {
    let inner = value
        .trim()
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .ok_or_else(|| format!("expected an [array], found `{value}`"))?;
    let mut items = Vec::new();
    let mut rest = inner.trim();
    while !rest.is_empty() {
        let (item, after) = take_string(rest)?;
        items.push(item);
        rest = after.trim_start();
        rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
    }
    Ok(items)
}
