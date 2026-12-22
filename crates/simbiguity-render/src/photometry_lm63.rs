//! ANSI/IES LM-63-2002 photometric text parser and writer for [`IesProfile`].

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::photometry::{IesError, IesProfile};

/// Parses an ANSI/IES LM-63 (1995 / 2002 / 2019) photometric text file.
pub(crate) fn parse_lm63(text: &str) -> Result<IesProfile, IesError> {
    let mut name = String::new();
    let mut tilt_found = false;
    let mut tilt_include = false;
    let mut data_start = 0usize;

    let mut offset = 0usize;
    for line in text.split('\n') {
        let line_len = line.len();
        let trimmed = line.trim();
        if !tilt_found {
            if let Some(rest) = trimmed.strip_prefix("[LUMINAIRE]") {
                name = rest.trim().to_string();
            } else if let Some(rest) = trimmed.strip_prefix("TILT=") {
                tilt_found = true;
                tilt_include = rest.trim().eq_ignore_ascii_case("INCLUDE");
                data_start = (offset + line_len + 1).min(text.len());
                break;
            }
        }
        offset += line_len + 1;
    }
    if !tilt_found {
        return Err(IesError::MissingTilt);
    }

    let mut tokens = text[data_start..].split_whitespace();
    let mut next_f64 = || -> Result<f64, IesError> {
        let tok = tokens.next().ok_or(IesError::Truncated)?;
        let v: f64 = tok.parse().map_err(|_| IesError::BadNumber)?;
        if v.is_finite() {
            Ok(v)
        } else {
            Err(IesError::BadNumber)
        }
    };

    if tilt_include {
        let _geom = next_f64()?;
        let n_pairs = next_f64()? as usize;
        for _ in 0..n_pairs.saturating_mul(2) {
            let _ = next_f64()?;
        }
    }

    let num_lamps = next_f64()?;
    let lumens_per_lamp = next_f64()?;
    let multiplier = next_f64()?;
    let nv = next_f64()? as usize;
    let nh = next_f64()? as usize;
    let _photo_type = next_f64()?;
    let _units_type = next_f64()?;
    let _width = next_f64()?;
    let _length = next_f64()?;
    let _height = next_f64()?;
    let ballast_factor = next_f64()?;
    let _future_use = next_f64()?;
    let _input_watts = next_f64()?;

    if nv == 0 || nh == 0 || nv > 2048 || nh > 2048 {
        return Err(IesError::InvalidAngles);
    }

    let mut vertical_angles_deg = Vec::with_capacity(nv);
    for _ in 0..nv {
        let a = next_f64()?;
        if !(0.0..=180.0).contains(&a) {
            return Err(IesError::InvalidAngles);
        }
        if let Some(&prev) = vertical_angles_deg.last() {
            if a < prev {
                return Err(IesError::InvalidAngles);
            }
        }
        vertical_angles_deg.push(a);
    }

    let mut horizontal_angles_deg = Vec::with_capacity(nh);
    for _ in 0..nh {
        let a = next_f64()?;
        if !(0.0..=360.0).contains(&a) {
            return Err(IesError::InvalidAngles);
        }
        if let Some(&prev) = horizontal_angles_deg.last() {
            if a < prev {
                return Err(IesError::InvalidAngles);
            }
        }
        horizontal_angles_deg.push(a);
    }

    let scale = (multiplier * ballast_factor).max(0.0);
    let mut candela = Vec::with_capacity(nh * nv);
    for _ in 0..(nh * nv) {
        candela.push((next_f64()? * scale).max(0.0));
    }

    let mut profile = IesProfile {
        name,
        nominal_lumens: 0.0,
        vertical_angles_deg,
        horizontal_angles_deg,
        candela,
    };
    let integrated = profile.total_lumens();
    profile.nominal_lumens = if num_lamps > 0.0 && lumens_per_lamp > 0.0 {
        num_lamps * lumens_per_lamp
    } else {
        integrated
    };
    Ok(profile)
}

/// Serialises an [`IesProfile`] as ANSI/IES LM-63-2002 text with
/// `[_LICENSE] CC0-1.0` and `TILT=NONE`, writing candela to four significant
/// figures so it round-trips through [`parse_lm63`].
pub(crate) fn to_lm63(profile: &IesProfile) -> String {
    use core::fmt::Write;
    let mut out = String::new();
    let _ = writeln!(out, "IESNA:LM-63-2002");
    let _ = writeln!(
        out,
        "[TEST] Derived by crates/simbiguity-render/src/luminaire.rs"
    );
    let _ = writeln!(out, "[MANUFAC] simbiguity");
    let name = if profile.name.trim().is_empty() {
        "Unnamed Luminaire"
    } else {
        profile.name.trim()
    };
    let _ = writeln!(out, "[LUMINAIRE] {name}");
    let _ = writeln!(out, "[_LICENSE] CC0-1.0");
    let _ = writeln!(out, "TILT=NONE");
    let nv = profile.vertical_angles_deg.len();
    let nh = profile.horizontal_angles_deg.len();
    let _ = writeln!(
        out,
        "1 {} 1.0 {} {} 1 2 0 0 0",
        format_sig4(profile.nominal_lumens),
        nv,
        nh
    );
    let _ = writeln!(out, "1.0 1.0 0.0");

    write_wrapped_numbers(&mut out, &profile.vertical_angles_deg, format_angle_deg);
    write_wrapped_numbers(&mut out, &profile.horizontal_angles_deg, format_angle_deg);
    for row in 0..nh {
        let start = row * nv;
        let end = (start + nv).min(profile.candela.len());
        write_wrapped_numbers(&mut out, &profile.candela[start..end], format_sig4);
    }
    out
}

fn format_angle_deg(a: f64) -> String {
    use core::fmt::Write;
    let clamped = a.clamp(0.0, 360.0);
    let rounded = float::round(clamped * 100.0) / 100.0;
    let mut s = String::new();
    let _ = write!(s, "{rounded:.2}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

fn format_sig4(v: f64) -> String {
    use core::fmt::Write;
    if !v.is_finite() || v <= 0.0 {
        return String::from("0");
    }
    let exp = float::floor(float::ln(v) / core::f64::consts::LN_10) as i32;
    let decimals = (3 - exp).clamp(0, 8) as usize;
    let factor = float::exp((decimals as f64) * core::f64::consts::LN_10);
    let rounded = float::round(v * factor) / factor;
    let mut s = String::new();
    let _ = write!(s, "{rounded:.*}", decimals);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

fn write_wrapped_numbers(out: &mut String, values: &[f64], fmt: fn(f64) -> String) {
    const PER_LINE: usize = 10;
    for (idx, &v) in values.iter().enumerate() {
        if idx % PER_LINE > 0 {
            out.push(' ');
        }
        out.push_str(&fmt(v));
        if idx % PER_LINE == PER_LINE - 1 || idx + 1 == values.len() {
            out.push('\n');
        }
    }
}
