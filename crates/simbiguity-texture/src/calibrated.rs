//! Photograph-calibrated presets, source citations and recorded target
//! statistics for the first-room procedural materials.
//!
//! Each entry in [`ALL_CALIBRATED`] records the CC0 Poly Haven material set
//! used to calibrate the generator (source URL, licence and calibration date),
//! the `simbiguity-materials` reflectance anchor, the measured statistics of
//! the real photograph, and the generator parameters found by
//! `cargo run -p xtask -- fit-material`.
//!
//! No photographs are committed to the repository: only the compact parameter
//! values, target statistics and citations live here and in
//! `crates/simbiguity-texture/calibration.toml`.

use crate::library::Preset;
use crate::stats::{MaterialStats, HIST_BINS, ORIENT_BINS, SLOPE_BINS, SPECTRUM_BINS};

mod calibrated_data;

pub use calibrated_data::{
    AGED_BRASS_PARAMS, ALL_CALIBRATED, CALIBRATION_VERSION, CANVAS_PARAMS, DAMASK_PARAMS,
    LINEN_PARAMS, OAK_PARAMS, PINE_FLOORBOARDS_PARAMS, PLASTER_PARAMS, WALNUT_PARAMS, WOOL_PARAMS,
};

/// Provenance citation for the CC0 photograph set used to calibrate a preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Citation {
    /// Poly Haven (or other CC0 repository) asset identifier.
    pub asset_id: &'static str,
    /// Permanent public URL of the cited material scan.
    pub source_url: &'static str,
    /// SPDX licence identifier (must be `"CC0-1.0"`).
    pub licence: &'static str,
    /// ISO-8601 UTC date (`YYYY-MM-DD`) when the calibration ran.
    pub calibrated_date: &'static str,
}

/// Recorded photograph statistics and metadata for one calibrated material.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalibratedMaterial {
    /// Stable identifier matching `crates/simbiguity-texture/calibration.toml`.
    pub id: &'static str,
    /// Procedural preset baked by this calibration.
    pub preset: Preset,
    /// Corresponding `simbiguity-materials` catalog id, when one exists.
    pub catalog_material: Option<&'static str>,
    /// Anchored linear RGB mean albedo (`simbiguity-materials` reflectance, or
    /// the preset's own physical reflectance when not a single catalog entry).
    pub target_albedo: [f64; 3],
    /// Whether `mean_albedo` of the baked tile must stay within `±0.02` of
    /// `target_albedo` (true for every single-material catalog preset; false
    /// only for multi-material patinated/patterned mixes like tarnished brass
    /// whose base metal is anchored instead).
    pub enforce_mean_albedo: bool,
    /// Seed used during fitting and verification.
    pub fit_seed: u64,
    /// Citation for the CC0 photograph scan.
    pub citation: Citation,
    /// Measured radial amplitude spectrum of the CC0 photograph.
    pub target_spectrum: [f64; SPECTRUM_BINS],
    /// Measured mean-normalised RGB histograms of the CC0 photograph.
    pub target_albedo_hist: [[f64; HIST_BINS]; 3],
    /// Measured mean-centred roughness variation histogram of the CC0 photograph.
    pub target_roughness_hist: [f64; HIST_BINS],
    /// Measured gradient orientation histogram of the CC0 photograph.
    pub target_orientation_hist: [f64; ORIENT_BINS],
    /// Measured structure-tensor orientation coherence of the CC0 photograph.
    pub target_orientation_coherence: f64,
    /// Measured dominant gradient angle (radians) of the CC0 photograph.
    pub target_dominant_angle: f64,
    /// Measured normal-map slope histogram of the CC0 photograph.
    pub target_slope_hist: [f64; SLOPE_BINS],
    /// Measured mean tangent-space slope of the CC0 photograph.
    pub target_mean_slope: f64,
    /// Measured RMS tangent-space slope of the CC0 photograph.
    pub target_rms_slope: f64,
    /// Measured mean linear albedo of the raw photograph (informational only).
    pub photo_mean_albedo: [f64; 3],
    /// Measured mean roughness of the raw photograph (informational only).
    pub photo_mean_roughness: f64,
}

impl CalibratedMaterial {
    /// Reconstructs the recorded photograph [`MaterialStats`] for distance
    /// checks without touching any image files.
    pub fn target_stats(&self) -> MaterialStats {
        MaterialStats {
            spectrum: self.target_spectrum,
            albedo_hist: self.target_albedo_hist,
            roughness_hist: self.target_roughness_hist,
            orientation_hist: self.target_orientation_hist,
            orientation_coherence: self.target_orientation_coherence,
            dominant_angle: self.target_dominant_angle,
            slope_hist: self.target_slope_hist,
            mean_slope: self.target_mean_slope,
            rms_slope: self.target_rms_slope,
            mean_albedo: self.photo_mean_albedo,
            mean_roughness: self.photo_mean_roughness,
        }
    }
}

/// Looks up a calibrated material by its stable `id` (e.g. `"walnut"`,
/// `"lime-plaster"`, `"pine-floorboards"`).
pub fn find(id: &str) -> Option<&'static CalibratedMaterial> {
    ALL_CALIBRATED.iter().find(|c| c.id == id)
}

/// Looks up the calibration record for a [`Preset`], if it is calibrated.
pub fn for_preset(preset: Preset) -> Option<&'static CalibratedMaterial> {
    ALL_CALIBRATED.iter().find(|c| c.preset == preset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::ANALYSIS_SIZE;

    fn max_albedo_shift(a: [f64; 3], b: [f64; 3]) -> f64 {
        (a[0] - b[0])
            .abs()
            .max((a[1] - b[1]).abs())
            .max((a[2] - b[2]).abs())
    }

    /// Acceptance value (`fitted_spectrum_distance` <= 0.10): every calibrated
    /// first-room preset matches its cited CC0 photograph's radial power
    /// spectrum within the 0.10 target distance.
    #[test]
    fn fitted_spectrum_distance() {
        assert_eq!(ALL_CALIBRATED.len(), 9);
        for cal in ALL_CALIBRATED {
            let Ok(maps) = cal.preset.bake(cal.fit_seed, ANALYSIS_SIZE) else {
                panic!("bake failed for {}", cal.id)
            };
            let gen = MaterialStats::from_maps(&maps);
            let dist = gen.distance(&cal.target_stats());
            assert!(
                dist.spectrum <= 0.10,
                "{}: spectrum distance {:.4} > 0.10",
                cal.id,
                dist.spectrum
            );
        }
    }

    /// Acceptance value (`fitted_histogram_distance` <= 0.05): every calibrated
    /// first-room preset matches its cited CC0 photograph's per-channel albedo
    /// and roughness histograms within the 0.05 target distance.
    #[test]
    fn fitted_histogram_distance() {
        for cal in ALL_CALIBRATED {
            let Ok(maps) = cal.preset.bake(cal.fit_seed, ANALYSIS_SIZE) else {
                panic!("bake failed for {}", cal.id)
            };
            let gen = MaterialStats::from_maps(&maps);
            let dist = gen.distance(&cal.target_stats());
            assert!(
                dist.max_channel_hist() <= 0.05,
                "{}: max channel histogram distance {:.4} > 0.05 (albedo={:?}, rough={:.4})",
                cal.id,
                dist.max_channel_hist(),
                dist.albedo_hist,
                dist.roughness_hist
            );
        }
    }

    /// Acceptance value (`albedo_stays_on_measured_value`, 0 ± 0.02): every
    /// single-material calibrated preset (plus polished bare brass) stays
    /// within ±0.02 linear RGB of its `simbiguity-materials` reflectance.
    #[test]
    fn albedo_stays_on_measured_value() {
        let expected_shift = 0.0_f64;
        for cal in ALL_CALIBRATED {
            if !cal.enforce_mean_albedo {
                continue;
            }
            let Ok(maps) = cal.preset.bake(cal.fit_seed, ANALYSIS_SIZE) else {
                panic!("bake failed for {}", cal.id)
            };
            let gen = MaterialStats::from_maps(&maps);
            let shift = max_albedo_shift(gen.mean_albedo, cal.target_albedo);
            assert!(
                (shift - expected_shift).abs() <= 0.02,
                "{}: mean albedo {:?} drifted by {:.4} from {:?} (expected {expected_shift} ±0.02)",
                cal.id,
                gen.mean_albedo,
                shift,
                cal.target_albedo
            );
        }
        // Bare polished brass must also remain anchored to simbiguity-materials' "brass".
        let Ok(brass_maps) = Preset::Brass.bake(1, ANALYSIS_SIZE) else {
            panic!("bare brass bake failed")
        };
        let brass_stats = MaterialStats::from_maps(&brass_maps);
        let brass_shift = max_albedo_shift(brass_stats.mean_albedo, crate::metal::BRASS);
        assert!(
            (brass_shift - expected_shift).abs() <= 0.02,
            "bare brass mean albedo {:?} drifted by {:.4} from {:?} (expected {expected_shift} ±0.02)",
            brass_stats.mean_albedo,
            brass_shift,
            crate::metal::BRASS
        );
    }

    /// Acceptance value (`sources_cited_with_licence` == 0 missing): every
    /// fitted preset records a public `https://` source URL, `"CC0-1.0"`
    /// licence, ISO date, and is mirrored in `calibration.toml`.
    #[test]
    fn sources_cited_with_licence() {
        let mut uncited = 0usize;
        for cal in ALL_CALIBRATED {
            let ok = !cal.citation.asset_id.is_empty()
                && cal.citation.source_url.starts_with("https://")
                && cal.citation.licence == "CC0-1.0"
                && cal.citation.calibrated_date.len() == 10;
            if !ok {
                uncited += 1;
            }
        }
        assert_eq!(uncited, 0);

        let toml_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("calibration.toml");
        let Ok(toml) = std::fs::read_to_string(&toml_path) else {
            panic!("missing {}", toml_path.display())
        };
        for cal in ALL_CALIBRATED {
            assert!(
                toml.contains(&std::format!("id = \"{}\"", cal.id)),
                "calibration.toml missing {}",
                cal.id
            );
            assert!(
                toml.contains(&std::format!(
                    "source_url = \"{}\"",
                    cal.citation.source_url
                )),
                "calibration.toml missing source_url for {}",
                cal.id
            );
            assert!(
                toml.contains("licence = \"CC0-1.0\""),
                "calibration.toml missing CC0-1.0 licence"
            );
        }
    }

    /// Acceptance value (`scans_committed` == 0): zero photograph scan files
    /// (`.png`, `.jpg`, `.jpeg`, `.exr`, `.tif`, `.tiff`, `.webp`) exist
    /// anywhere inside `crates/simbiguity-texture/`.
    #[test]
    fn scans_committed() {
        fn count_images(dir: &std::path::Path) -> usize {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return 0;
            };
            let mut n = 0usize;
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    n += count_images(&p);
                } else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                    let low = ext.to_ascii_lowercase();
                    if matches!(
                        low.as_str(),
                        "png" | "jpg" | "jpeg" | "exr" | "tif" | "tiff" | "webp"
                    ) {
                        n += 1;
                    }
                }
            }
            n
        }
        let crate_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        assert_eq!(count_images(crate_dir), 0);
    }

    /// Acceptance value (`generation_is_deterministic` == 0 differing bytes):
    /// baking every calibrated preset twice with the same seed and size yields
    /// zero differing bytes across all maps, while a different seed produces
    /// a distinct texture.
    #[test]
    fn generation_is_deterministic() {
        let mut diff_bytes = 0usize;
        for cal in ALL_CALIBRATED {
            let (Ok(a), Ok(b), Ok(other)) = (
                cal.preset.bake(cal.fit_seed, 32),
                cal.preset.bake(cal.fit_seed, 32),
                cal.preset.bake(cal.fit_seed + 99, 32),
            ) else {
                panic!("bake failed for {}", cal.id)
            };
            for (ia, ib) in [
                (&a.albedo, &b.albedo),
                (&a.metal_rough, &b.metal_rough),
                (&a.normal, &b.normal),
                (&a.height, &b.height),
                (&a.ao, &b.ao),
            ] {
                diff_bytes += ia
                    .pixels
                    .iter()
                    .zip(&ib.pixels)
                    .filter(|(x, y)| x != y)
                    .count();
            }
            assert_ne!(a.hash(), other.hash(), "{} seed invariance bug", cal.id);
        }
        assert_eq!(diff_bytes, 0);
    }

    /// `find` and `for_preset` resolve every calibrated first-room material
    /// and return `None` for unknown ids or uncalibrated presets.
    #[test]
    fn find_and_for_preset_lookup_all_calibrated_materials() {
        for cal in ALL_CALIBRATED {
            assert_eq!(find(cal.id).map(|c| c.id), Some(cal.id));
            assert_eq!(for_preset(cal.preset).map(|c| c.id), Some(cal.id));
        }
        assert!(find("nonexistent-material").is_none());
        assert!(for_preset(Preset::Marble).is_none());
    }
}
