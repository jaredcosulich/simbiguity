//! Ground-truth physical validation benchmarks against published measurements
//! made outside simbiguity:
//!
//! 1. **Cornell Box** ([`evaluate_cornell_box`]): built from the Cornell
//!    University Program of Computer Graphics' published geometry, light
//!    emission spectrum, and 4 nm surface reflectances (`data.html` / `box.mdla`)
//!    and evaluated with simbiguity's path tracer (`TraceScene`) using
//!    next-event estimation on the rectangular ceiling luminaire across 8-band
//!    spectral, full 76-wavelength (4 nm) spectral, and plain linear-sRGB
//!    transport, compared against both full 4 nm measured-spectrum transport
//!    and Cornell's published `box.rgbe` synthetic HDR reference. Reports
//!    mean/max ΔE2000 colour error, radiance error on walls, floor, and
//!    ceiling, and colour bleeding on the white walls next to the red and green
//!    walls.
//! 2. **Macbeth ColorChecker Classic** ([`evaluate_colorchecker`]): built from
//!    the published 24-patch spectral reflectances of Ohta (1997) / ISO
//!    17321-1:2012 under CIE Illuminant A (tungsten) and CIE Illuminant D65
//!    (daylight). Renders every patch with both the path tracer and the live
//!    renderer (`trace_live_ray_linear`), comparing plain linear-sRGB shading,
//!    shader-compatible `Scene::shade_spectral` 8-band shading, and full 8-band
//!    spectral transport against exact CIE 1931 ground truth in ΔE2000, and
//!    quantifying the improvement on saturated patches.

mod colorchecker;
mod colorchecker_xrite;
mod cornell;
mod lamp_wall;
mod measured_brdf;
mod measured_brdf_fit;

use simbiguity_colour::{cie::surface_xyz, Lab, Spectrum, Xyz};

pub use colorchecker::{
    build_colorchecker_scene, evaluate_colorchecker, evaluate_colorchecker_vs_xrite_2014,
    ohta_vs_xrite_2014_spread, ColorCheckerPatchResult, ColorCheckerReport, ColorCheckerRun,
    Illuminant, XriteColorCheckerReport,
};
pub use cornell::{
    build_cornell_scene, cornell_camera_ray, evaluate_cornell_box, CornellBoxReport,
    CornellColorBleed, CornellRegionResult,
};
pub use lamp_wall::{
    build_lamp_wall_scene, evaluate_lamp_wall, lamp_wall_camera, LampWallReport,
    LAMP_WALL_BULB_HEIGHT_M, LAMP_WALL_DISTANCE_M, LAMP_WALL_EXPECTED_CUTOFF_DROP_M,
};
pub use measured_brdf::{
    delta_e_at_45_0, evaluate_measured_brdf, evaluate_model_grid, fit_ggx_material, grid_log_rmse,
    in_plane_dir, measured_brdf_index_by_name, peak_outgoing_angle_deg,
    score_material_against_measured, MeasuredBrdfReport, LOG_RMSE_EPS,
};

/// Converts a CIE XYZ tristimulus to CIELAB relative to `ref_white`, dividing
/// by `y_scale` so a surface at `y_scale` maps to `L* = 100`.
pub(crate) fn xyz_to_lab_scaled(xyz: Xyz, y_scale: f64, ref_white: Xyz) -> Lab {
    let inv = if y_scale > 0.0 { 1.0 / y_scale } else { 1.0 };
    Lab::from_xyz(
        Xyz::new(
            (xyz.x * inv).max(0.0),
            (xyz.y * inv).max(0.0),
            (xyz.z * inv).max(0.0),
        ),
        ref_white,
    )
}

/// Converts a linear sRGB radiance triple to CIELAB relative to `ref_white`,
/// dividing by `y_scale` so a surface at `y_scale` maps to `L* = 100`.
pub(crate) fn linear_rgb_to_lab(rgb: [f64; 3], y_scale: f64, ref_white: Xyz) -> Lab {
    xyz_to_lab_scaled(Xyz::from_linear_srgb(rgb), y_scale, ref_white)
}

/// Computes a surface spectrum's clamped linear-sRGB albedo under CIE D65.
pub(crate) fn d65_surface_linear_rgb(spec: &Spectrum) -> [f64; 3] {
    let d65 = Spectrum::d65();
    surface_xyz(spec, &d65)
        .map(|x| x.to_linear_srgb().map(|c| c.clamp(0.0, 1.0)))
        .unwrap_or([0.0; 3])
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;
    use std::fs;
    use std::path::Path;

    /// Shared colorimetric helpers convert reference white to `L* = 100, a* = 0, b* = 0`,
    /// clamp negative channels safely, and compute bounded D65 linear-sRGB albedos.
    #[test]
    fn shared_colorimetric_helpers_convert_white_and_d65_albedo() {
        let d65_wp = Xyz::new(0.95047, 1.0, 1.08883);
        let white_lab = xyz_to_lab_scaled(
            Xyz::new(d65_wp.x * 2.5, d65_wp.y * 2.5, d65_wp.z * 2.5),
            2.5,
            d65_wp,
        );
        assert!((white_lab.l - 100.0).abs() < 1e-6);
        assert!(white_lab.a.abs() < 1e-6);
        assert!(white_lab.b.abs() < 1e-6);

        let rgb_white = linear_rgb_to_lab([1.0, 1.0, 1.0], 1.0, d65_wp);
        assert!((rgb_white.l - 100.0).abs() < 1e-3);
        let zero_scale = xyz_to_lab_scaled(Xyz::new(-1.0, 0.0, -0.5), 0.0, d65_wp);
        assert!(zero_scale.l.is_finite() && zero_scale.l >= 0.0);

        let flat = d65_surface_linear_rgb(&Spectrum::constant(0.5));
        for c in flat {
            assert!((c - 0.5).abs() < 0.01, "expected ~0.5 linear sRGB, got {c}");
        }
    }

    /// Required acceptance test (`sources_cited`): every external published
    /// dataset used by the Cornell box and ColorChecker ground-truth benchmarks
    /// has a cited source URL in both `crates/simbiguity-render/capabilities.toml`
    /// and `crates/simbiguity-reference/capabilities.toml` (0 uncited datasets),
    /// and `site/realism-floor.txt` pins their `deltaE` regression floors.
    #[test]
    fn sources_cited() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root");

        let required_datasets: &[(&str, &str)] = &[
            (
                "Cornell Box data.html (archived 20240128054929)",
                "https://web.archive.org/web/20240128054929/https://www.graphics.cornell.edu/online/box/data.html",
            ),
            (
                "Cornell Box box.rgbe (archived 20240128054929)",
                "https://web.archive.org/web/20240128054929/https://www.graphics.cornell.edu/online/box/box.rgbe",
            ),
            (
                "ColorChecker Classic Ohta 1997 / ISO 17321-1 (colour-science/colour)",
                "https://github.com/colour-science/colour/blob/develop/colour/characterisation/datasets/colour_checkers/sds.py",
            ),
            (
                "X-Rite ColorChecker Classic post-Nov 2014 CIELAB D50",
                "https://www.xrite.com/service-support/new_color_specifications_for_colorchecker_sg_and_classic_charts",
            ),
            (
                "EPFL RGL Material Database (CC0-1.0)",
                "https://rgl.epfl.ch/materials",
            ),
            (
                "CIE 15:2004 Colorimetry (CIE 1931 2° CMFs and Illuminants A / D50 / D65)",
                "https://cie.co.at/publications/colorimetry-3rd-edition",
            ),
            (
                "Sharma, Wu & Dalal CIEDE2000",
                "https://doi.org/10.1002/col.20070",
            ),
        ];

        let mut uncited = Vec::new();
        for crate_rel in ["crates/simbiguity-render", "crates/simbiguity-reference"] {
            let crate_dir = root.join(crate_rel);
            let mut text = std::string::String::new();
            let caps_dir = crate_dir.join("capabilities");
            if caps_dir.is_dir() {
                let mut files: Vec<_> = fs::read_dir(&caps_dir)
                    .unwrap_or_else(|e| panic!("failed to read {}: {e}", caps_dir.display()))
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("toml"))
                    .collect();
                files.sort();
                for path in files {
                    let body = fs::read_to_string(&path)
                        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
                    text.push_str(&body);
                    text.push('\n');
                }
            }
            let legacy = crate_dir.join("capabilities.toml");
            if legacy.is_file() {
                let body = fs::read_to_string(&legacy)
                    .unwrap_or_else(|e| panic!("failed to read {}: {e}", legacy.display()));
                text.push_str(&body);
            }
            for &(dataset, url) in required_datasets {
                if !text.contains(url) {
                    uncited.push(std::format!(
                        "{crate_rel}/capabilities missing citation for {dataset} ({url})"
                    ));
                }
            }
        }

        assert_eq!(
            uncited.len(),
            0,
            "uncited ground-truth datasets found: {uncited:?}"
        );

        let floors = fs::read_to_string(root.join("site/realism-floor.txt"))
            .expect("read site/realism-floor.txt");
        for target in [
            "cornell-box deltaE",
            "cornell-box-rgbe deltaE",
            "colorchecker-A deltaE",
            "colorchecker-D65 deltaE",
            "colorchecker-D50-xrite2014 deltaE",
            "measured-brdf-ilm-l3-37-dark-green log_rmse",
            "measured-brdf-ilm-l3-37-dark-green deltaE",
            "measured-brdf-laika-ceiling-paint log_rmse",
            "measured-brdf-laika-ceiling-paint deltaE",
            "measured-brdf-cc-ibiza-sunset log_rmse",
            "measured-brdf-cc-ibiza-sunset deltaE",
            "measured-brdf-satin-white log_rmse",
            "measured-brdf-satin-white deltaE",
        ] {
            assert!(
                floors.contains(target),
                "site/realism-floor.txt must pin `{target}`"
            );
        }
    }
}
