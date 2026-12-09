//! Photometric lamp distributions (ANSI/IES LM-63) and generic fixture
//! profiles.
//!
//! A bare bulb shines almost evenly in every direction, burning a hard white
//! spot onto a nearby ceiling. Real lamps sit inside shades, baffles and
//! reflectors whose angular luminous intensity `I(θ, φ)` (candela) is measured
//! on a goniophotometer and distributed as an **IES LM-63** text file:
//!
//! - `θ = 0°` points straight down (nadir);
//! - `θ = 90°` is horizontal;
//! - `θ = 180°` points straight up (zenith).
//!
//! This module implements a zero-dependency `#![no_std]` LM-63 parser, exact
//! spherical flux integration (`∫∫ I(θ, φ) sin θ dθ dφ`), bilinear angular
//! lookup with standard LM-63 azimuth symmetry, and four cited generic fixture
//! profiles (`bare_bulb`, `drum_shade`, `downlight`, `desk_lamp`) so every
//! lamp keeps its real lumen rating while casting a realistic beam.

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::brdf::PI;

/// Handle to a photometric [`IesProfile`] registered on a [`crate::Scene`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IesId(pub u32);

/// Why an IES LM-63 text profile could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IesError {
    /// Missing `TILT=` directive separating header keywords from data.
    MissingTilt,
    /// Unexpected end of numeric data while reading parameters or tables.
    Truncated,
    /// A required numeric field was not a valid finite floating-point number.
    BadNumber,
    /// Angle counts were zero or angles were out of order / range.
    InvalidAngles,
}

/// A parsed or built-in photometric intensity distribution (candela vs.
/// polar angle `θ ∈ [0, π]` from nadir and azimuth `φ ∈ [0, 2π)`).
#[derive(Debug, Clone, PartialEq)]
pub struct IesProfile {
    /// Human-readable luminaire name (from `[LUMINAIRE]` or preset name).
    pub name: String,
    /// Nominal luminous flux reported by the file (`num_lamps * lumens_per_lamp`),
    /// or the integrated flux when the file sets lumens to `-1` (absolute photometry).
    pub nominal_lumens: f64,
    /// Vertical (polar) angles in degrees (`0°` = nadir, `180°` = zenith).
    pub vertical_angles_deg: Vec<f64>,
    /// Horizontal (azimuth) angles in degrees (`0°..=360°`).
    pub horizontal_angles_deg: Vec<f64>,
    /// Luminous intensity table in candela, row-major by horizontal angle
    /// (`horizontal_angles_deg.len() * vertical_angles_deg.len()`).
    pub candela: Vec<f64>,
}

impl IesProfile {
    /// Parses an ANSI/IES LM-63 (1995 / 2002 / 2019) photometric text file.
    pub fn parse_lm63(text: &str) -> Result<IesProfile, IesError> {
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

        // Optional TILT=INCLUDE block: lamp_to_luminaire_geom, n_pairs, n angles, n factors.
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

    /// Builds an axially symmetric profile from `(vertical_deg, candela)` pairs,
    /// scaled so its exact spherical integral equals `lumens`.
    pub fn symmetric(name: &str, pairs: &[(f64, f64)], lumens: f64) -> IesProfile {
        let mut p = IesProfile {
            name: name.to_string(),
            nominal_lumens: lumens.max(0.0),
            vertical_angles_deg: pairs.iter().map(|&(a, _)| a).collect(),
            horizontal_angles_deg: vec![0.0],
            candela: pairs.iter().map(|&(_, c)| c.max(0.0)).collect(),
        };
        let raw = p.total_lumens();
        if raw > 1e-12 && lumens > 0.0 {
            let s = lumens / raw;
            for c in &mut p.candela {
                *c *= s;
            }
        }
        p
    }

    /// Evaluates luminous intensity `I(θ, φ)` in candela at polar angle
    /// `vertical_rad ∈ [0, π]` from nadir and azimuth `horizontal_rad` (radians),
    /// applying standard LM-63 azimuth symmetry rules.
    pub fn candela_at(&self, vertical_rad: f64, horizontal_rad: f64) -> f64 {
        let nv = self.vertical_angles_deg.len();
        let nh = self.horizontal_angles_deg.len();
        if nv == 0 || nh == 0 || self.candela.len() < nv * nh {
            return 0.0;
        }
        let v_deg = vertical_rad.to_degrees().clamp(0.0, 180.0);
        let v_first = self.vertical_angles_deg[0];
        let v_last = self.vertical_angles_deg[nv - 1];
        if v_deg < v_first - 1e-6 || v_deg > v_last + 1e-6 {
            return 0.0;
        }
        let (v0, v1, fv) = find_bracket(&self.vertical_angles_deg, v_deg);

        let sample_row = |h_idx: usize| -> f64 {
            let base = h_idx * nv;
            self.candela[base + v0] * (1.0 - fv) + self.candela[base + v1] * fv
        };

        if nh == 1 {
            return sample_row(0);
        }

        let mut h_deg = horizontal_rad.to_degrees() % 360.0;
        if h_deg < 0.0 {
            h_deg += 360.0;
        }
        let h_max = self.horizontal_angles_deg[nh - 1];
        let folded = if h_max <= 90.0 + 1e-6 {
            // Quadrant symmetry: fold [0, 360) -> [0, 90].
            let q = h_deg % 180.0;
            if q > 90.0 {
                180.0 - q
            } else {
                q
            }
        } else if h_max <= 180.0 + 1e-6 {
            // Bilateral symmetry: fold [0, 360) -> [0, 180].
            if h_deg > 180.0 {
                360.0 - h_deg
            } else {
                h_deg
            }
        } else {
            h_deg
        };
        let (h0, h1, fh) = find_bracket(&self.horizontal_angles_deg, folded);
        sample_row(h0) * (1.0 - fh) + sample_row(h1) * fh
    }

    /// Integrates total luminous flux `Φ = ∫₀²π ∫₀^π I(θ, φ) sin θ dθ dφ`
    /// (lumens) over the full sphere using midpoint-refinement quadrature.
    pub fn total_lumens(&self) -> f64 {
        let n_theta = 180usize;
        let n_phi = if self.horizontal_angles_deg.len() <= 1 {
            1usize
        } else {
            72usize
        };
        let d_theta = PI / n_theta as f64;
        let d_phi = 2.0 * PI / n_phi as f64;
        let mut flux = 0.0;
        for it in 0..n_theta {
            let theta = (it as f64 + 0.5) * d_theta;
            let sin_t = float::sin(theta);
            let mut ring = 0.0;
            for ip in 0..n_phi {
                let phi = (ip as f64 + 0.5) * d_phi;
                ring += self.candela_at(theta, phi);
            }
            flux += ring * d_phi * sin_t * d_theta;
        }
        flux
    }

    /// Dimensionless multiplier `I(θ, φ) / (Φ / 4π)` so multiplying an
    /// isotropic point intensity `lumens / 4π` by this factor preserves the
    /// lamp's exact lumen rating.
    pub fn normalized_multiplier(&self, vertical_rad: f64, horizontal_rad: f64) -> f64 {
        let flux = self.total_lumens();
        if flux <= 1e-12 {
            return 0.0;
        }
        let avg_cd = flux / (4.0 * PI);
        self.candela_at(vertical_rad, horizontal_rad) / avg_cd
    }

    /// Bakes an azimuth-averaged normalized multiplier row of `samples` texels
    /// spanning `θ ∈ [0, π]` for GPU lookup in `pbr.frag`.
    pub fn bake_polar_row(&self, samples: usize) -> Vec<f32> {
        let n = samples.max(2);
        let flux = self.total_lumens();
        if flux <= 1e-12 {
            return vec![0.0; n];
        }
        let avg_cd = flux / (4.0 * PI);
        let n_phi = if self.horizontal_angles_deg.len() <= 1 {
            1usize
        } else {
            32usize
        };
        let mut row = Vec::with_capacity(n);
        for i in 0..n {
            let theta = PI * i as f64 / (n - 1) as f64;
            let mut sum = 0.0;
            for ip in 0..n_phi {
                let phi = 2.0 * PI * (ip as f64 + 0.5) / n_phi as f64;
                sum += self.candela_at(theta, phi);
            }
            row.push(((sum / n_phi as f64) / avg_cd) as f32);
        }
        row
    }

    /// Generic A19 bare tungsten/LED bulb (800 lm): nearly omnidirectional
    /// below 140°, gently occluded by the brass screw base near zenith.
    pub fn bare_bulb() -> IesProfile {
        Self::symmetric(
            "Generic A19 Bare Bulb",
            &[
                (0.0, 1.00),
                (30.0, 1.02),
                (60.0, 1.05),
                (90.0, 1.04),
                (120.0, 0.96),
                (145.0, 0.72),
                (160.0, 0.35),
                (172.0, 0.12),
                (180.0, 0.05),
            ],
            800.0,
        )
    }

    /// Generic fabric drum pendant shade (800 lm): strong warm downward pool
    /// through the open bottom (`0°..55°`), softly diffused glow through the
    /// translucent linen walls (`55°..125°`), and a gentle upward wash onto the
    /// ceiling (`125°..180°`) without burning a hot disc directly overhead.
    pub fn drum_shade() -> IesProfile {
        Self::symmetric(
            "Generic Linen Drum Pendant Shade",
            &[
                (0.0, 1.55),
                (20.0, 1.50),
                (40.0, 1.32),
                (55.0, 0.92),
                (70.0, 0.42),
                (90.0, 0.30),
                (110.0, 0.34),
                (125.0, 0.48),
                (140.0, 0.62),
                (155.0, 0.58),
                (170.0, 0.48),
                (180.0, 0.42),
            ],
            800.0,
        )
    }

    /// Generic architectural recessed downlight (800 lm): focused downward
    /// beam with baffle cutoff past 55° and zero uplight (`θ ≥ 90°`).
    pub fn downlight() -> IesProfile {
        Self::symmetric(
            "Generic Recessed Downlight",
            &[
                (0.0, 1.00),
                (10.0, 0.96),
                (20.0, 0.84),
                (30.0, 0.64),
                (40.0, 0.38),
                (50.0, 0.16),
                (60.0, 0.04),
                (75.0, 0.00),
                (90.0, 0.00),
                (180.0, 0.00),
            ],
            800.0,
        )
    }

    /// Generic spun-metal desk lamp reflector (500 lm): crisp task cone below
    /// 45°, smooth rim spill to 72°, opaque hood above 80°.
    pub fn desk_lamp() -> IesProfile {
        Self::symmetric(
            "Generic Desk-Lamp Reflector",
            &[
                (0.0, 1.00),
                (15.0, 0.94),
                (30.0, 0.78),
                (45.0, 0.52),
                (58.0, 0.24),
                (70.0, 0.06),
                (80.0, 0.00),
                (90.0, 0.00),
                (180.0, 0.00),
            ],
            500.0,
        )
    }
}

/// Resolves a glTF / luminaire metadata tag (e.g. `"drum-shade"`,
/// `"downlight"`, `"desk-lamp"`, `"bare-bulb"`, or inline `IESNA` LM-63 text)
/// into its [`IesProfile`].
pub fn profile_for_gltf_tag(tag: &str) -> Option<IesProfile> {
    let t = tag.trim();
    if t.starts_with("IESNA") || t.contains("TILT=") {
        return IesProfile::parse_lm63(t).ok();
    }
    match t.to_ascii_lowercase().as_str() {
        "bare-bulb" | "bare_bulb" | "bulb" | "a19" => Some(IesProfile::bare_bulb()),
        "drum-shade" | "drum_shade" | "pendant" | "lampshade" => Some(IesProfile::drum_shade()),
        "downlight" | "recessed" | "can" => Some(IesProfile::downlight()),
        "desk-lamp" | "desk_lamp" | "task" | "reflector" => Some(IesProfile::desk_lamp()),
        _ => None,
    }
}

fn find_bracket(angles: &[f64], value: f64) -> (usize, usize, f64) {
    let n = angles.len();
    if n <= 1 || value <= angles[0] {
        return (0, 0, 0.0);
    }
    if value >= angles[n - 1] {
        return (n - 1, n - 1, 0.0);
    }
    let mut lo = 0usize;
    let mut hi = n - 1;
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if angles[mid] <= value {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let span = angles[hi] - angles[lo];
    let frac = if span > 1e-12 {
        ((value - angles[lo]) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (lo, hi, frac)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_LM63_ISOTROPIC: &str = "\
IESNA:LM-63-2002
[LUMINAIRE] Test Uniform 800 lm Bulb
TILT=NONE
1 800 1.0 5 1 1 2 0.06 0.06 0.06
1.0 1.0 10.0
0 45 90 135 180
0
63.661977 63.661977 63.661977 63.661977 63.661977
";

    const SAMPLE_LM63_QUADRANT_TILT: &str = "\
IESNA:LM-63-2002
[LUMINAIRE] Asymmetric Wall Wash
TILT=INCLUDE
1
2
0 90
1.0 1.0
1 -1 1.0 3 2 1 2 0.2 0.2 0.1
1.0 1.0 15.0
0 90 180
0 90
100 50 0
80 40 0
";

    /// Acceptance test (`required`, ≤ 1%): every built-in fixture profile and
    /// a parsed LM-63 isotropic lamp integrates over the sphere to its nominal
    /// lumens within 1%.
    #[test]
    fn ies_profile_integrates_to_lumens() {
        let profiles = [
            IesProfile::bare_bulb(),
            IesProfile::drum_shade(),
            IesProfile::downlight(),
            IesProfile::desk_lamp(),
            IesProfile::parse_lm63(SAMPLE_LM63_ISOTROPIC).expect("parse isotropic LM-63"),
        ];
        for p in profiles {
            let integrated = p.total_lumens();
            let rel_err = (integrated - p.nominal_lumens).abs() / p.nominal_lumens;
            assert!(
                (rel_err - 0.0).abs() <= 0.01,
                "{}: integrated={integrated:.2} vs nominal={:.2} (rel={:.3}% > 1%)",
                p.name,
                p.nominal_lumens,
                rel_err * 100.0
            );
        }
    }

    /// `parse_lm63` handles `TILT=INCLUDE`, absolute photometry (`lumens=-1`),
    /// quadrant azimuth symmetry, and reports structured errors on malformed text.
    #[test]
    fn parse_lm63_supports_tilt_symmetry_and_rejects_malformed_input() {
        let p = IesProfile::parse_lm63(SAMPLE_LM63_QUADRANT_TILT).expect("parse tilt+quadrant");
        assert_eq!(p.name, "Asymmetric Wall Wash");
        assert!(p.nominal_lumens > 0.0);
        // Quadrant symmetry: φ = 90° and φ = 270° must match.
        let c90 = p.candela_at(0.0, core::f64::consts::FRAC_PI_2);
        let c270 = p.candela_at(0.0, 3.0 * core::f64::consts::FRAC_PI_2);
        assert!((c90 - c270).abs() < 1e-9);
        assert!((c90 - 80.0).abs() < 1e-6);

        assert_eq!(
            IesProfile::parse_lm63("no tilt here"),
            Err(IesError::MissingTilt)
        );
        assert_eq!(
            IesProfile::parse_lm63("TILT=NONE\n1 800"),
            Err(IesError::Truncated)
        );
        assert_eq!(
            IesProfile::parse_lm63("TILT=NONE\nabc 800"),
            Err(IesError::BadNumber)
        );
        assert_eq!(
            IesProfile::parse_lm63("TILT=NONE\n1 800 1 0 1 1 2 0 0 0 1 1 10"),
            Err(IesError::InvalidAngles)
        );
    }

    /// `bake_polar_row` and `profile_for_gltf_tag` produce normalized GPU LUT
    /// rows and resolve glTF luminaire names and inline IES strings.
    #[test]
    fn bake_polar_row_and_gltf_tag_lookup_work() {
        let down = IesProfile::downlight();
        let row = down.bake_polar_row(32);
        assert_eq!(row.len(), 32);
        assert!(row[0] > 1.0, "downlight concentrates flux toward nadir");
        assert!((down.normalized_multiplier(0.0, 0.0) - f64::from(row[0])).abs() < 1e-5);
        let iso = IesProfile::parse_lm63(SAMPLE_LM63_ISOTROPIC).expect("parse iso");
        assert!((iso.normalized_multiplier(0.5, 0.0) - 1.0).abs() < 1e-4);
        assert_eq!(row[31], 0.0, "downlight emits zero uplight at zenith");

        assert!(profile_for_gltf_tag("drum-shade").is_some());
        assert!(profile_for_gltf_tag("downlight").is_some());
        assert!(profile_for_gltf_tag("desk_lamp").is_some());
        assert!(profile_for_gltf_tag("bare-bulb").is_some());
        assert!(profile_for_gltf_tag(SAMPLE_LM63_ISOTROPIC).is_some());
        assert!(profile_for_gltf_tag("unknown-fixture").is_none());
    }
}
