//! Guided camera tour 60 Hz JSON baker (`cargo run -p xtask -- tours`).
//!
//! Reads every `site/demos/<slug>/tour.toml`, builds a [`simbiguity_anim::CameraTour`]
//! over a centripetal Catmull-Rom spline with arc-length re-timing, and writes
//! deterministic `site/demos/<slug>/tour.json` files for browser playback and
//! frame-clock benchmarking.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use simbiguity_anim::{CameraTour, TourKind};

pub use crate::tours_parse::{parse_tour_toml, TourSpec};

/// Maximum baked `tour.json` size target, bytes (64 KiB).
pub const TOUR_JSON_MAX_BYTES: usize = 65_536;

fn push_json_escaped(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Formats `v` rounded to `1e-6`, normalizing `-0` to `0` and stripping trailing
/// decimal zeros so the baked JSON is both compact and bit-identical across runs.
fn push_rounded_1e6(out: &mut String, v: f64) {
    let mut r = (v * 1_000_000.0).round() / 1_000_000.0;
    if r == 0.0 {
        r = 0.0;
    }
    let formatted = format!("{r:.6}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        out.push('0');
    } else {
        out.push_str(trimmed);
    }
}

/// Bakes a parsed [`TourSpec`] into deterministic JSON bytes.
pub fn bake_tour_json(slug: &str, spec: &TourSpec) -> Result<String, String> {
    let tour = CameraTour::new(spec.kind, spec.keys.clone(), spec.stops.clone())
        .map_err(|e| format!("{slug}: {e}"))?;
    let baked = tour.bake(spec.hz);
    let kind_str = match spec.kind {
        TourKind::Walk => "walk",
        TourKind::Orbit => "orbit",
    };
    let pose_arity = match spec.kind {
        TourKind::Walk => 5,
        TourKind::Orbit => 4,
    };

    let mut out = String::with_capacity(baked.poses.len() * 36 + 512);
    out.push_str("{\n  \"version\": 1,\n  \"slug\": ");
    push_json_escaped(&mut out, slug);
    out.push_str(",\n  \"kind\": ");
    push_json_escaped(&mut out, kind_str);
    out.push_str(",\n  \"hash\": ");
    push_json_escaped(&mut out, &spec.hash);
    let _ = write!(out, ",\n  \"hz\": {},\n  \"stops\": [", spec.hz);
    for (idx, (name, first_frame, last_frame)) in baked.stops.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str("\n    {\"name\":");
        push_json_escaped(&mut out, name);
        let _ = write!(
            out,
            ",\"firstFrame\":{first_frame},\"lastFrame\":{last_frame}}}"
        );
    }
    if !baked.stops.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("],\n  \"poses\": [");
    for (idx, pose) in baked.poses.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push('[');
        for (c, &val) in pose.iter().take(pose_arity).enumerate() {
            if c > 0 {
                out.push(',');
            }
            push_rounded_1e6(&mut out, val);
        }
        out.push(']');
    }
    out.push_str("]\n}\n");
    Ok(out)
}

/// Discovers `(slug, tour.toml path)` for every demo under `site/demos/` that
/// defines a `tour.toml`, sorted lexicographically by slug.
pub fn discover_tour_files(root: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let demos_dir = root.join("site/demos");
    if !demos_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    for entry in
        fs::read_dir(&demos_dir).map_err(|e| format!("reading {}: {e}", demos_dir.display()))?
    {
        let entry = entry.map_err(|e| format!("reading dir entry: {e}"))?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let toml = path.join("tour.toml");
        if toml.is_file() {
            let slug = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| format!("non-UTF-8 demo directory: {}", path.display()))?
                .to_string();
            entries.push((slug, toml));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

/// Re-bakes every `site/demos/<slug>/tour.toml` in memory and returns the list
/// of slugs whose `site/demos/<slug>/tour.json` is missing or differs by even
/// one byte.
pub fn find_stale_tours(root: &Path) -> Result<Vec<String>, String> {
    let mut stale = Vec::new();
    for (slug, toml_path) in discover_tour_files(root)? {
        let text = fs::read_to_string(&toml_path)
            .map_err(|e| format!("reading {}: {e}", toml_path.display()))?;
        let spec = parse_tour_toml(&text).map_err(|e| format!("{}: {e}", toml_path.display()))?;
        let expected = bake_tour_json(&slug, &spec)?;
        let json_path = toml_path.with_file_name("tour.json");
        let existing = fs::read_to_string(&json_path).ok();
        if existing.as_deref() != Some(expected.as_str()) {
            stale.push(slug);
        }
    }
    Ok(stale)
}

/// Runs `cargo run -p xtask -- tours [--check]`.
pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let check_only = match args {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => return Err("usage: cargo run -p xtask -- tours [--check]".to_string()),
    };

    if check_only {
        let stale = find_stale_tours(root)?;
        if !stale.is_empty() {
            return Err(format!(
                "stale tour.json file(s): {} (run `cargo run -p xtask -- tours`)",
                stale.join(", ")
            ));
        }
        eprintln!("tours: all tour.json files are fresh");
        return Ok(());
    }

    let files = discover_tour_files(root)?;
    for (slug, toml_path) in &files {
        let text = fs::read_to_string(toml_path)
            .map_err(|e| format!("reading {}: {e}", toml_path.display()))?;
        let spec = parse_tour_toml(&text).map_err(|e| format!("{}: {e}", toml_path.display()))?;
        let json = bake_tour_json(slug, &spec)?;
        if json.len() > TOUR_JSON_MAX_BYTES {
            return Err(format!(
                "{slug}: baked tour.json is {} bytes (exceeds {TOUR_JSON_MAX_BYTES}-byte limit)",
                json.len()
            ));
        }
        let json_path = toml_path.with_file_name("tour.json");
        fs::write(&json_path, json.as_bytes())
            .map_err(|e| format!("writing {}: {e}", json_path.display()))?;
        eprintln!(
            "tours: baked {slug} -> {} ({} bytes)",
            json_path.display(),
            json.len()
        );
    }
    eprintln!("tours: baked {} tour(s)", files.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::repo_root;

    /// Two bakes of the same `tour.toml` keys produce zero differing bytes.
    #[test]
    fn tour_bake_is_bit_identical() {
        let root = repo_root();
        let files = discover_tour_files(&root).expect("discover tours");
        assert!(
            files.len() >= 5,
            "expected at least 5 guided tour.toml files, found {}",
            files.len()
        );
        let mut differing_bytes = 0usize;
        for (slug, path) in &files {
            let text = fs::read_to_string(path).expect("read tour.toml");
            let spec = parse_tour_toml(&text).expect("parse tour.toml");
            let a = bake_tour_json(slug, &spec).expect("first bake");
            let b = bake_tour_json(slug, &spec).expect("second bake");
            assert_eq!(a.len(), b.len(), "{slug}: bake length mismatch");
            differing_bytes += a
                .as_bytes()
                .iter()
                .zip(b.as_bytes().iter())
                .filter(|(x, y)| x != y)
                .count();
        }
        assert_eq!(differing_bytes, 0, "tour bake is not bit-identical");
    }

    /// Every `site/demos/<slug>/tour.json` matches its `tour.toml` byte-for-byte.
    #[test]
    fn tours_are_fresh() {
        let root = repo_root();
        let stale = find_stale_tours(&root).expect("check stale tours");
        assert_eq!(
            stale.len(),
            0,
            "stale tour.json file(s): {} (run `cargo run -p xtask -- tours`)",
            stale.join(", ")
        );
    }

    /// Every baked `tour.json` stays within the 65,536-byte (64 KiB) target.
    #[test]
    fn tour_json_bytes_max() {
        let root = repo_root();
        let files = discover_tour_files(&root).expect("discover tours");
        assert!(files.len() >= 5);
        let mut max_bytes = 0usize;
        for (slug, toml_path) in &files {
            let json_path = toml_path.with_file_name("tour.json");
            let len = fs::metadata(&json_path)
                .unwrap_or_else(|e| panic!("{slug}: missing {}: {e}", json_path.display()))
                .len() as usize;
            assert!(
                len <= TOUR_JSON_MAX_BYTES,
                "{slug}: tour.json is {len} bytes (> {TOUR_JSON_MAX_BYTES})"
            );
            max_bytes = max_bytes.max(len);
        }
        assert!(
            max_bytes > 0 && max_bytes <= 65536,
            "largest tour.json was {max_bytes} bytes (target <= 65536)"
        );
    }
}
