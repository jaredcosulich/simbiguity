//! Sidecar TOML parsing (`site/compare/pairs/<id>.toml`) and camera dial
//! resolution for [`crate::photo_pairs`].

use std::fs;
use std::path::{Path, PathBuf};

use simbiguity_render::tonemap::ev100;

use crate::jpeg_decode::ExifCamera;

/// Parsed sidecar specification from `site/compare/pairs/<id>.toml`.
#[derive(Debug, Clone, PartialEq)]
pub struct PairSidecar {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub demo: String,
    pub hash: String,
    pub status: String,
    pub local_photo: Option<String>,
    pub source_url: Option<String>,
    pub original_sha256: Option<String>,
    pub license: Option<String>,
    pub license_url: Option<String>,
    pub author: Option<String>,
    pub attribution: Option<String>,
    pub dedication: Option<String>,
    pub changes: Option<String>,
    pub crop: Option<[u32; 4]>,
    pub focal_35mm: Option<f64>,
    pub f_number: Option<f64>,
    pub shutter_s: Option<f64>,
    pub iso: Option<f64>,
    pub ev100_override: Option<f64>,
    pub subject_region: [f64; 4],
}

/// Camera settings resolved by merging EXIF tags with sidecar overrides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedCamera {
    pub focal_35mm: f64,
    pub f_number: f64,
    pub shutter_s: f64,
    pub iso: f64,
    pub ev100: f64,
}

fn unquote(raw: &str) -> String {
    let s = raw.trim();
    if let Some(inner) = s.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        inner.replace("\\\"", "\"").replace("\\\\", "\\")
    } else {
        s.to_string()
    }
}

fn parse_f64_array4(raw: &str) -> Result<[f64; 4], String> {
    let inner = raw
        .trim()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or_else(|| format!("expected 4-element array, got `{raw}`"))?;
    let vals: Result<Vec<f64>, _> = inner
        .split(',')
        .map(|p| p.trim().parse::<f64>().map_err(|e| e.to_string()))
        .collect();
    let vals = vals?;
    if vals.len() != 4 {
        return Err(format!("expected 4 elements, got {}", vals.len()));
    }
    Ok([vals[0], vals[1], vals[2], vals[3]])
}

fn parse_u32_array4(raw: &str) -> Result<[u32; 4], String> {
    let inner = raw
        .trim()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or_else(|| format!("expected 4-element integer array, got `{raw}`"))?;
    let vals: Result<Vec<u32>, _> = inner
        .split(',')
        .map(|p| p.trim().parse::<u32>().map_err(|e| e.to_string()))
        .collect();
    let vals = vals?;
    if vals.len() != 4 {
        return Err(format!("expected 4 elements, got {}", vals.len()));
    }
    Ok([vals[0], vals[1], vals[2], vals[3]])
}

/// Parses a `site/compare/pairs/<id>.toml` sidecar file.
pub fn parse_pair_sidecar(text: &str) -> Result<PairSidecar, String> {
    let mut section = String::new();
    let mut sidecar = PairSidecar {
        id: String::new(),
        title: String::new(),
        summary: String::new(),
        demo: String::new(),
        hash: String::new(),
        status: "photo-wanted".to_string(),
        local_photo: None,
        source_url: None,
        original_sha256: None,
        license: None,
        license_url: None,
        author: None,
        attribution: None,
        dedication: None,
        changes: None,
        crop: None,
        focal_35mm: None,
        f_number: None,
        shutter_s: None,
        iso: None,
        ev100_override: None,
        subject_region: [0.0, 0.0, 1.0, 1.0],
    };

    for raw_line in text.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(sec) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = sec.trim().to_string();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match (section.as_str(), key) {
            ("", "id") => sidecar.id = unquote(val),
            ("", "title") => sidecar.title = unquote(val),
            ("", "summary") => sidecar.summary = unquote(val),
            ("", "demo") => sidecar.demo = unquote(val),
            ("", "hash") => sidecar.hash = unquote(val),
            ("", "status") => sidecar.status = unquote(val),
            ("", "photo_path") => sidecar.local_photo = Some(unquote(val)),
            ("", "source_url") => sidecar.source_url = Some(unquote(val)),
            ("", "original_sha256") => sidecar.original_sha256 = Some(unquote(val)),
            ("", "license") => sidecar.license = Some(unquote(val)),
            ("", "license_url") => sidecar.license_url = Some(unquote(val)),
            ("", "author") => sidecar.author = Some(unquote(val)),
            ("", "attribution") => sidecar.attribution = Some(unquote(val)),
            ("", "dedication") => sidecar.dedication = Some(unquote(val)),
            ("", "changes") => sidecar.changes = Some(unquote(val)),
            ("", "crop") => sidecar.crop = Some(parse_u32_array4(val)?),
            ("camera", "focal_35mm") => {
                sidecar.focal_35mm = Some(val.parse::<f64>().map_err(|e| e.to_string())?);
            }
            ("camera", "f_number") => {
                sidecar.f_number = Some(val.parse::<f64>().map_err(|e| e.to_string())?);
            }
            ("camera", "shutter_s") => {
                sidecar.shutter_s = Some(val.parse::<f64>().map_err(|e| e.to_string())?);
            }
            ("camera", "iso") => {
                sidecar.iso = Some(val.parse::<f64>().map_err(|e| e.to_string())?);
            }
            ("camera", "ev100") => {
                sidecar.ev100_override = Some(val.parse::<f64>().map_err(|e| e.to_string())?);
            }
            ("subject", "region") => sidecar.subject_region = parse_f64_array4(val)?,
            _ => {}
        }
    }

    if sidecar.id.is_empty() || sidecar.demo.is_empty() {
        return Err("pair sidecar requires non-empty `id` and `demo`".into());
    }
    Ok(sidecar)
}

/// Resolves camera settings by letting explicit sidecar fields override EXIF.
pub fn resolve_camera(sidecar: &PairSidecar, exif: ExifCamera) -> ResolvedCamera {
    let focal_35mm = sidecar
        .focal_35mm
        .or(exif.focal_length_35mm)
        .or(exif.focal_length_mm)
        .unwrap_or(50.0);
    let f_number = sidecar.f_number.or(exif.f_number).unwrap_or(8.0);
    let shutter_s = sidecar
        .shutter_s
        .or(exif.exposure_time_s)
        .unwrap_or(1.0 / 60.0);
    let iso = sidecar.iso.or(exif.iso.map(f64::from)).unwrap_or(100.0);
    let computed_ev = ev100(f_number, shutter_s, iso);
    let resolved_ev = sidecar.ev100_override.unwrap_or(computed_ev);
    ResolvedCamera {
        focal_35mm,
        f_number,
        shutter_s,
        iso,
        ev100: resolved_ev,
    }
}

/// Loads and parses every `*.toml` sidecar file under `site/compare/pairs/`.
pub fn load_sidecars(root: &Path) -> Result<Vec<PairSidecar>, String> {
    let dir = root.join("site/compare/pairs");
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(|e| format!("reading {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()) == Some("toml"))
        .collect();
    files.sort();
    let mut out = Vec::with_capacity(files.len());
    for file in files {
        let text =
            fs::read_to_string(&file).map_err(|e| format!("reading {}: {e}", file.display()))?;
        out.push(parse_pair_sidecar(&text)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `parse_u32_array4` parses valid 4-element integer arrays and
    /// rejects malformed brackets, non-integers, and wrong element counts.
    #[test]
    fn parse_u32_array4_valid_and_invalid_inputs() {
        assert_eq!(parse_u32_array4("[10, 20, 30, 40]"), Ok([10, 20, 30, 40]));
        assert!(parse_u32_array4("10, 20, 30, 40").is_err());
        assert!(parse_u32_array4("[1, 2, 3]").is_err());
        assert!(parse_u32_array4("[1, 2, x, 4]").is_err());
    }
}
