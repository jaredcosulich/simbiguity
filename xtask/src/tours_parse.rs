//! Parser for `site/demos/<slug>/tour.toml` files.
//!
//! Accepts top-level `kind`, `hash`, and optional `hz`, plus `[[key]]` and
//! `[[stop]]` array-of-tables sections without requiring an external TOML crate.

use simbiguity_anim::{TourKey, TourKind, TourStop};

/// Default tour bake sample rate, Hz.
pub const TOUR_BAKE_HZ: u32 = 60;

/// Parsed contents of a `site/demos/<slug>/tour.toml` file.
#[derive(Debug, Clone, PartialEq)]
pub struct TourSpec {
    pub kind: TourKind,
    pub hash: String,
    pub hz: u32,
    pub keys: Vec<TourKey>,
    pub stops: Vec<TourStop>,
}

#[derive(Default)]
struct RawKey {
    line: usize,
    t: Option<f64>,
    x: Option<f64>,
    y: Option<f64>,
    z: Option<f64>,
    yaw_deg: Option<f64>,
    pitch_deg: Option<f64>,
    distance: Option<f64>,
    target_y: Option<f64>,
}

#[derive(Default)]
struct RawStop {
    line: usize,
    name: Option<String>,
    at_key: Option<usize>,
    hold_frames: Option<u32>,
}

enum Section {
    Root,
    Key,
    Stop,
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if in_quotes {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quotes = false;
            }
        } else if ch == '"' {
            in_quotes = true;
        } else if ch == '#' {
            return &line[..idx];
        }
    }
    line
}

fn parse_toml_string(value: &str) -> Result<String, String> {
    let s = value.trim();
    if s.len() < 2 || !s.starts_with('"') || !s.ends_with('"') {
        return Err(format!("expected quoted string, got `{s}`"));
    }
    let inner = &s[1..s.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => return Err(format!("unsupported escape `\\{other}`")),
                None => return Err("unterminated escape sequence".to_string()),
            }
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

fn parse_f64_field(value: &str, line_no: usize, key: &str) -> Result<f64, String> {
    let v: f64 = value
        .trim()
        .parse()
        .map_err(|_| format!("line {line_no}: `{key}` must be a finite number, got `{value}`"))?;
    if !v.is_finite() {
        return Err(format!("line {line_no}: `{key}` must be finite"));
    }
    Ok(v)
}

fn parse_usize_field(value: &str, line_no: usize, key: &str) -> Result<usize, String> {
    value.trim().parse().map_err(|_| {
        format!("line {line_no}: `{key}` must be a non-negative integer, got `{value}`")
    })
}

fn parse_u32_field(value: &str, line_no: usize, key: &str) -> Result<u32, String> {
    value.trim().parse().map_err(|_| {
        format!("line {line_no}: `{key}` must be a non-negative integer, got `{value}`")
    })
}

fn parse_root_field(
    key: &str,
    val: &str,
    line_no: usize,
    kind: &mut Option<TourKind>,
    hash: &mut String,
    hz: &mut u32,
) -> Result<(), String> {
    match key {
        "kind" => {
            let s = parse_toml_string(val).map_err(|m| format!("line {line_no}: {m}"))?;
            *kind = Some(match s.as_str() {
                "walk" => TourKind::Walk,
                "orbit" => TourKind::Orbit,
                other => {
                    return Err(format!(
                        "line {line_no}: unknown tour kind `{other}` (expected \"walk\" or \"orbit\")"
                    ));
                }
            });
        }
        "hash" => {
            *hash = parse_toml_string(val).map_err(|m| format!("line {line_no}: {m}"))?;
        }
        "hz" => {
            *hz = parse_u32_field(val, line_no, "hz")?;
            if *hz == 0 {
                return Err(format!("line {line_no}: `hz` must be >= 1"));
            }
        }
        other => return Err(format!("line {line_no}: unknown root key `{other}`")),
    }
    Ok(())
}

fn parse_key_field(cur: &mut RawKey, key: &str, val: &str, line_no: usize) -> Result<(), String> {
    match key {
        "t" => cur.t = Some(parse_f64_field(val, line_no, "t")?),
        "x" => cur.x = Some(parse_f64_field(val, line_no, "x")?),
        "y" => cur.y = Some(parse_f64_field(val, line_no, "y")?),
        "z" => cur.z = Some(parse_f64_field(val, line_no, "z")?),
        "yaw_deg" => cur.yaw_deg = Some(parse_f64_field(val, line_no, "yaw_deg")?),
        "pitch_deg" => cur.pitch_deg = Some(parse_f64_field(val, line_no, "pitch_deg")?),
        "distance" => cur.distance = Some(parse_f64_field(val, line_no, "distance")?),
        "target_y" => cur.target_y = Some(parse_f64_field(val, line_no, "target_y")?),
        other => return Err(format!("line {line_no}: unknown [[key]] field `{other}`")),
    }
    Ok(())
}

fn parse_stop_field(cur: &mut RawStop, key: &str, val: &str, line_no: usize) -> Result<(), String> {
    match key {
        "name" => {
            cur.name = Some(parse_toml_string(val).map_err(|m| format!("line {line_no}: {m}"))?);
        }
        "at_key" => cur.at_key = Some(parse_usize_field(val, line_no, "at_key")?),
        "hold_frames" => cur.hold_frames = Some(parse_u32_field(val, line_no, "hold_frames")?),
        other => return Err(format!("line {line_no}: unknown [[stop]] field `{other}`")),
    }
    Ok(())
}

fn finalize_keys(kind: TourKind, raw_keys: Vec<RawKey>) -> Result<Vec<TourKey>, String> {
    let mut keys = Vec::with_capacity(raw_keys.len());
    for (idx, rk) in raw_keys.into_iter().enumerate() {
        let label = format!("key #{} (line {})", idx, rk.line);
        let t = rk.t.ok_or_else(|| format!("{label}: missing `t`"))?;
        let pose = match kind {
            TourKind::Walk => [
                rk.x.ok_or_else(|| format!("{label}: missing `x`"))?,
                rk.y.ok_or_else(|| format!("{label}: missing `y`"))?,
                rk.z.ok_or_else(|| format!("{label}: missing `z`"))?,
                rk.yaw_deg
                    .ok_or_else(|| format!("{label}: missing `yaw_deg`"))?,
                rk.pitch_deg
                    .ok_or_else(|| format!("{label}: missing `pitch_deg`"))?,
            ],
            TourKind::Orbit => [
                rk.yaw_deg
                    .ok_or_else(|| format!("{label}: missing `yaw_deg`"))?,
                rk.pitch_deg
                    .ok_or_else(|| format!("{label}: missing `pitch_deg`"))?,
                rk.distance
                    .ok_or_else(|| format!("{label}: missing `distance`"))?,
                rk.target_y.unwrap_or(0.0),
                0.0,
            ],
        };
        keys.push(TourKey { t, pose });
    }
    Ok(keys)
}

fn finalize_stops(raw_stops: Vec<RawStop>) -> Result<Vec<TourStop>, String> {
    let mut stops = Vec::with_capacity(raw_stops.len());
    for (idx, rs) in raw_stops.into_iter().enumerate() {
        let label = format!("stop #{} (line {})", idx, rs.line);
        let name = rs
            .name
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("{label}: missing `name`"))?;
        let at_key = rs
            .at_key
            .ok_or_else(|| format!("{label}: missing `at_key`"))?;
        stops.push(TourStop {
            name,
            at_key,
            hold_frames: rs.hold_frames.unwrap_or(30),
        });
    }
    Ok(stops)
}

/// Parses `site/demos/<slug>/tour.toml` text into a [`TourSpec`].
pub fn parse_tour_toml(text: &str) -> Result<TourSpec, String> {
    let mut section = Section::Root;
    let mut kind: Option<TourKind> = None;
    let mut hash = String::new();
    let mut hz = TOUR_BAKE_HZ;
    let mut raw_keys: Vec<RawKey> = Vec::new();
    let mut raw_stops: Vec<RawStop> = Vec::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[key]]" {
            section = Section::Key;
            raw_keys.push(RawKey {
                line: line_no,
                ..RawKey::default()
            });
            continue;
        }
        if line == "[[stop]]" {
            section = Section::Stop;
            raw_stops.push(RawStop {
                line: line_no,
                ..RawStop::default()
            });
            continue;
        }
        if line.starts_with('[') {
            return Err(format!(
                "line {line_no}: unsupported section header `{line}` (expected [[key]] or [[stop]])"
            ));
        }

        let Some((k, v)) = line.split_once('=') else {
            return Err(format!(
                "line {line_no}: expected `key = value`, found `{line}`"
            ));
        };
        let key = k.trim();
        let val = v.trim();

        match section {
            Section::Root => parse_root_field(key, val, line_no, &mut kind, &mut hash, &mut hz)?,
            Section::Key => {
                let cur = raw_keys
                    .last_mut()
                    .ok_or_else(|| format!("line {line_no}: missing [[key]] header"))?;
                parse_key_field(cur, key, val, line_no)?;
            }
            Section::Stop => {
                let cur = raw_stops
                    .last_mut()
                    .ok_or_else(|| format!("line {line_no}: missing [[stop]] header"))?;
                parse_stop_field(cur, key, val, line_no)?;
            }
        }
    }

    let kind =
        kind.ok_or_else(|| "missing required top-level `kind = \"walk\" | \"orbit\"`".to_string())?;
    let keys = finalize_keys(kind, raw_keys)?;
    let stops = finalize_stops(raw_stops)?;

    Ok(TourSpec {
        kind,
        hash,
        hz,
        keys,
        stops,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses valid walk and orbit `tour.toml` documents with comments and `#hash` strings.
    #[test]
    fn parse_tour_toml_accepts_walk_and_orbit() {
        let walk_toml = r##"
# comment
kind = "walk"
hash = "#preset=noon" # trailing comment
hz = 60

[[key]]
t = 0.0
x = -1.0
y = 1.65
z = 1.5
yaw_deg = -30.0
pitch_deg = -8.0

[[key]]
t = 2.0
x = 1.0
y = 1.65
z = 0.5
yaw_deg = 10.0
pitch_deg = -5.0

[[stop]]
name = "noon-entry"
at_key = 0
hold_frames = 31
"##;
        let spec = parse_tour_toml(walk_toml).expect("valid walk toml");
        assert_eq!(spec.kind, TourKind::Walk);
        assert_eq!(spec.hash, "#preset=noon");
        assert_eq!(spec.hz, 60);
        assert_eq!(spec.keys.len(), 2);
        assert_eq!(spec.stops.len(), 1);
        assert_eq!(spec.stops[0].name, "noon-entry");

        let orbit_toml = r##"
kind = "orbit"
hash = "#preset=ripples"

[[key]]
t = 0.0
yaw_deg = 0.0
pitch_deg = 30.0
distance = 4.0

[[key]]
t = 4.0
yaw_deg = 180.0
pitch_deg = 35.0
distance = 4.5
target_y = 0.5
"##;
        let orbit = parse_tour_toml(orbit_toml).expect("valid orbit toml");
        assert_eq!(orbit.kind, TourKind::Orbit);
        assert_eq!(orbit.keys[0].pose[3], 0.0);
        assert_eq!(orbit.keys[1].pose[3], 0.5);
    }

    /// Rejects unknown section headers, unknown kinds, and missing required fields.
    #[test]
    fn parse_tour_toml_rejects_malformed_inputs() {
        assert!(parse_tour_toml("[bogus]\nkind = \"walk\"\n").is_err());
        assert!(parse_tour_toml("kind = \"fly\"\n").is_err());
        assert!(parse_tour_toml("hash = \"#a\"\n").is_err());
        assert!(parse_tour_toml("kind = \"walk\"\nhz = 0\n").is_err());
    }
}
