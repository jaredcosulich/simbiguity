//! Zero-dependency TOML parser for `crates/*/validation/*.toml` manifests.

use crate::capabilities::{string, strip_comment, ManifestError};
use crate::validation_store::{
    ValidationCurvePoint, ValidationKind, ValidationLevel, ValidationManifest, ValidationMetric,
    ValidationReference,
};

fn err(line: usize, message: impl Into<String>) -> ManifestError {
    ManifestError {
        line,
        message: message.into(),
    }
}

fn parse_f64(value: &str) -> Result<f64, String> {
    let v = value
        .trim()
        .parse::<f64>()
        .map_err(|_| format!("expected a number, found `{}`", value.trim()))?;
    if !v.is_finite() {
        return Err(format!("number must be finite, found `{}`", value.trim()));
    }
    Ok(v)
}

fn parse_u16(value: &str) -> Result<u16, String> {
    value
        .trim()
        .parse::<u16>()
        .map_err(|_| format!("expected an integer, found `{}`", value.trim()))
}

fn take_string(value: &str) -> Result<(String, &str), String> {
    let body = value
        .strip_prefix('"')
        .ok_or_else(|| format!("expected a \"string\", found `{value}`"))?;
    let mut out = String::new();
    let mut chars = body.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Ok((out, &body[i + 1..])),
            '\\' => match chars.next().map(|(_, e)| e) {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                other => return Err(format!("unsupported escape `\\{}`", other.unwrap_or(' '))),
            },
            c => out.push(c),
        }
    }
    Err("unterminated string".into())
}

fn take_bare_token(value: &str) -> (&str, &str) {
    let end = value
        .find(|c: char| c == ',' || c == '}' || c.is_ascii_whitespace())
        .unwrap_or(value.len());
    (&value[..end], &value[end..])
}

fn parse_one_reference(mut table: &str) -> Result<(ValidationReference, &str), String> {
    let mut r = ValidationReference::default();
    let mut saw_year = false;
    let rest = loop {
        if let Some(after) = table.strip_prefix('}') {
            break after.trim_start();
        }
        let (key, after) = table
            .split_once('=')
            .ok_or_else(|| format!("expected `key = value` in reference, found `{table}`"))?;
        let after = after.trim_start();
        let next = match key.trim() {
            "title" => {
                let (text, tail) = take_string(after)?;
                r.title = text;
                tail
            }
            "url" => {
                let (text, tail) = take_string(after)?;
                r.url = text;
                tail
            }
            "year" => {
                if after.starts_with('"') {
                    let (s, tail) = take_string(after)?;
                    r.year = parse_u16(&s)?;
                    saw_year = true;
                    tail
                } else {
                    let (tok, tail) = take_bare_token(after);
                    r.year = parse_u16(tok)?;
                    saw_year = true;
                    tail
                }
            }
            other => return Err(format!("unknown reference key `{other}`")),
        };
        table = next.trim_start();
        table = table.strip_prefix(',').unwrap_or(table).trim_start();
        if table.is_empty() {
            return Err("unterminated reference { table }".into());
        }
    };
    if r.title.is_empty() {
        return Err("a reference has no title".into());
    }
    if !saw_year || !(1000..=9999).contains(&r.year) {
        return Err(format!(
            "reference `{}` needs a 4-digit year (got {})",
            r.title, r.year
        ));
    }
    if !(r.url.starts_with("https://") || r.url.starts_with("http://")) {
        return Err(format!("reference `{}` needs an http(s) url", r.title));
    }
    Ok((r, rest))
}

fn parse_references(value: &str) -> Result<Vec<ValidationReference>, String> {
    let inner = value
        .trim()
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .ok_or_else(|| format!("expected an [array], found `{value}`"))?;
    let mut refs = Vec::new();
    let mut rest = inner.trim();
    while !rest.is_empty() {
        let table = rest
            .strip_prefix('{')
            .ok_or_else(|| format!("expected an inline {{ table }}, found `{rest}`"))?
            .trim_start();
        let (r, after) = parse_one_reference(table)?;
        refs.push(r);
        rest = after.strip_prefix(',').unwrap_or(after).trim_start();
    }
    Ok(refs)
}

fn parse_one_curve_point(mut table: &str) -> Result<(ValidationCurvePoint, &str), String> {
    let mut x = None;
    let mut published = None;
    let mut simulated = None;
    let rest = loop {
        if let Some(after) = table.strip_prefix('}') {
            break after.trim_start();
        }
        let (key, after) = table
            .split_once('=')
            .ok_or_else(|| format!("expected `key = value` in curve point, found `{table}`"))?;
        let (tok, next) = take_bare_token(after.trim_start());
        let val = parse_f64(tok)?;
        match key.trim() {
            "x" => x = Some(val),
            "published" => published = Some(val),
            "simulated" => simulated = Some(val),
            other => return Err(format!("unknown curve point key `{other}`")),
        }
        table = next.trim_start();
        table = table.strip_prefix(',').unwrap_or(table).trim_start();
        if table.is_empty() {
            return Err("unterminated curve point { table }".into());
        }
    };
    Ok((
        ValidationCurvePoint {
            x: x.ok_or("curve point missing `x`")?,
            published: published.ok_or("curve point missing `published`")?,
            simulated: simulated.ok_or("curve point missing `simulated`")?,
        },
        rest,
    ))
}

fn parse_curve(value: &str) -> Result<Vec<ValidationCurvePoint>, String> {
    let inner = value
        .trim()
        .strip_prefix('[')
        .and_then(|v| v.strip_suffix(']'))
        .ok_or_else(|| format!("expected an [array], found `{value}`"))?;
    let mut pts = Vec::new();
    let mut rest = inner.trim();
    while !rest.is_empty() {
        let table = rest
            .strip_prefix('{')
            .ok_or_else(|| format!("expected an inline {{ table }} in curve, found `{rest}`"))?
            .trim_start();
        let (pt, after) = parse_one_curve_point(table)?;
        pts.push(pt);
        rest = after.strip_prefix(',').unwrap_or(after).trim_start();
    }
    Ok(pts)
}

#[derive(Default)]
struct RawManifest {
    id: Option<String>,
    title: Option<String>,
    quantity: Option<String>,
    unit: Option<String>,
    published: Option<f64>,
    dataset: Option<String>,
    measured: Option<f64>,
    metric: Option<ValidationMetric>,
    tolerance: Option<f64>,
    level: Option<ValidationLevel>,
    kind: Option<ValidationKind>,
    references: Vec<ValidationReference>,
    proves: Option<String>,
    note: Option<String>,
    curve: Vec<ValidationCurvePoint>,
}

fn apply_field(
    raw: &mut RawManifest,
    key: &str,
    value: &str,
    line_no: usize,
) -> Result<(), ManifestError> {
    let map = |m: String| err(line_no, m);
    match key {
        "id" => raw.id = Some(string(value).map_err(map)?),
        "title" => raw.title = Some(string(value).map_err(map)?),
        "quantity" => raw.quantity = Some(string(value).map_err(map)?),
        "unit" => raw.unit = Some(string(value).map_err(map)?),
        "published" => raw.published = Some(parse_f64(value).map_err(map)?),
        "dataset" => raw.dataset = Some(string(value).map_err(map)?),
        "measured" => raw.measured = Some(parse_f64(value).map_err(map)?),
        "metric" => {
            let s = string(value).map_err(map)?;
            raw.metric = Some(ValidationMetric::parse(&s).map_err(map)?);
        }
        "tolerance" => raw.tolerance = Some(parse_f64(value).map_err(map)?),
        "level" => {
            let s = string(value).map_err(map)?;
            raw.level = Some(ValidationLevel::parse(&s).map_err(map)?);
        }
        "kind" => {
            let s = string(value).map_err(map)?;
            raw.kind = Some(ValidationKind::parse(&s).map_err(map)?);
        }
        "references" => raw.references = parse_references(value).map_err(map)?,
        "proves" => raw.proves = Some(string(value).map_err(map)?),
        "note" => raw.note = Some(string(value).map_err(map)?),
        "curve" => raw.curve = parse_curve(value).map_err(map)?,
        other => return Err(err(line_no, format!("unknown key `{other}`"))),
    }
    Ok(())
}

fn build_manifest(raw: RawManifest) -> Result<ValidationManifest, ManifestError> {
    let id = raw
        .id
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| err(0, "missing required key `id`"))?;
    let req_str = |opt: Option<String>, name: &str| {
        opt.filter(|s| !s.trim().is_empty())
            .ok_or_else(|| err(0, format!("{id}: missing required key `{name}`")))
    };
    let title = req_str(raw.title, "title")?;
    let quantity = req_str(raw.quantity, "quantity")?;
    let unit = req_str(raw.unit, "unit")?;
    if raw.published.is_none() && raw.dataset.is_none() {
        return Err(err(
            0,
            format!("{id}: manifest must set `published`, `dataset`, or both"),
        ));
    }
    let measured = raw
        .measured
        .ok_or_else(|| err(0, format!("{id}: missing required key `measured`")))?;
    let metric = raw
        .metric
        .ok_or_else(|| err(0, format!("{id}: missing required key `metric`")))?;
    let tolerance = raw
        .tolerance
        .ok_or_else(|| err(0, format!("{id}: missing required key `tolerance`")))?;
    if tolerance <= 0.0 {
        return Err(err(0, format!("{id}: `tolerance` must be positive")));
    }
    let level = raw
        .level
        .ok_or_else(|| err(0, format!("{id}: missing required key `level`")))?;
    let kind = raw
        .kind
        .ok_or_else(|| err(0, format!("{id}: missing required key `kind`")))?;
    if raw.references.is_empty() {
        return Err(err(
            0,
            format!("{id}: manifest must include at least one reference"),
        ));
    }
    let proves = req_str(raw.proves, "proves")?;
    Ok(ValidationManifest {
        id,
        krate: String::new(),
        title,
        quantity,
        unit,
        published: raw.published,
        dataset: raw.dataset,
        measured,
        metric,
        tolerance,
        level,
        kind,
        references: raw.references,
        proves,
        note: raw.note,
        curve: raw.curve,
    })
}

/// Parses one validation manifest TOML file.
pub fn parse(text: &str) -> Result<ValidationManifest, ManifestError> {
    let mut raw = RawManifest::default();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line_no = i + 1;
        let line = strip_comment(lines[i]).trim().to_string();
        i += 1;
        if line.is_empty() || line == "[validation]" {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(err(
                line_no,
                format!("expected `key = value`, found `{line}`"),
            ));
        };
        let mut value = value.trim().to_string();
        if value.starts_with('[') {
            while !value.trim_end().ends_with(']') && i < lines.len() {
                value.push(' ');
                value.push_str(strip_comment(lines[i]).trim());
                i += 1;
            }
        }
        apply_field(&mut raw, key.trim(), &value, line_no)?;
    }
    build_manifest(raw)
}
