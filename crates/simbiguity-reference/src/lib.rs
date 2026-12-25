//! # simbiguity-reference
//!
//! Perceptual image comparison and deterministic reference rendering for
//! `simbiguity-render` scenes, with zero external dependencies and `#![no_std]`
//! support (`alloc` required; parallel path-tracing and disk caching enabled
//! under the `std` feature).
//!
//! - [`mod@flip`] — the **FLIP** perceptual colour-and-feature difference metric
//!   (Andersson et al. 2020), computing a mean error in `[0, 1]` and a
//!   per-pixel error map from two sRGB [`RgbImage`]s.
//! - [`detail`] — high-frequency **detail-energy** (Difference-of-Gaussians
//!   band-pass difference between frame and reference), **temporal stability**
//!   (mean per-pixel change across `N` still frames), and **texture repetition**
//!   scoring for full-resolution WebGPU reference checks.
//! - [`image`] — [`RgbImage`] sRGB and [`FloatImage`] linear HDR image buffers,
//!   RGBA8 conversion, zero-dependency PNG and `SBF3` float-image codecs, and
//!   Magma-palette heatmap colourisation ([`colorize_heatmap`]).
//! - [`render`] — [`render_live`] (CPU shading matching `simbiguity-render`'s
//!   BRDF, shadows, probes, and filmic tonemap, returning both [`RgbImage`]
//!   and [`GBuffer`]), [`render_live_linear`] / [`trace_live_ray_linear`]
//!   (pre-tonemap linear scene radiance for colorimetric checks),
//!   [`render_reference_with_seed`] (deterministic path-traced reference via
//!   `PhotoRenderer`), [`scene_cache_hash`], and (under `std`)
//!   [`render_reference_cached`].
//! - [`cornell_data`], [`colorchecker_data`], and [`ground_truth`] — physical
//!   ground-truth validation benchmarks comparing the path tracer and live
//!   renderer against external published measurements (the Cornell University
//!   Program of Computer Graphics Cornell box dataset and the 24-patch Macbeth
//!   ColorChecker Classic spectra of Ohta 1997 / ISO 17321-1:2012 under CIE A
//!   and CIE D65).
//!
//! ## Architecture layer
//!
//! `simbiguity-reference` sits in **Layer 4 (Presentation)** alongside
//! `simbiguity-render`: it depends only on `simbiguity-math`,
//! `simbiguity-core`, `simbiguity-colour`, `simbiguity-geometry`, and
//! `simbiguity-render`, never on any simulation engine, and stays opt-in so
//! WASM bridges keep their minimal binary budgets.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod colorchecker_data;
mod colorchecker_xrite_data;
pub mod cornell_data;
pub mod detail;
pub mod flip;
pub mod ground_truth;
pub mod image;
pub mod measured_brdf_data;
pub mod photo_match;
mod photo_match_ops;
pub mod render;

pub use colorchecker_data::{
    ColorCheckerPatch, COLORCHECKER_PATCHES, COLORCHECKER_PATCH_COUNT, XRITE_2014_LAB_D50,
};
pub use cornell_data::{
    cornell_camera_fov_y, cornell_green_spectrum, cornell_light_exitance,
    cornell_light_radiance_spectrum, cornell_red_spectrum, cornell_reflectance_spectrum,
    cornell_white_spectrum, sample_cornell_4nm, CornellQuad, CornellReferenceRegion,
    CornellSurfaceKind, CORNELL_CAMERA_DIR, CORNELL_CAMERA_EYE_M, CORNELL_CAMERA_FOCAL_M,
    CORNELL_CAMERA_SENSOR_M, CORNELL_CAMERA_UP, CORNELL_GREEN_4NM, CORNELL_LIGHT_EMISSION_POINTS,
    CORNELL_LIGHT_REFLECTANCE, CORNELL_QUADS, CORNELL_RED_4NM, CORNELL_RGBE_REGIONS,
    CORNELL_RGBE_SIZE, CORNELL_SAMPLES, CORNELL_START_NM, CORNELL_STEP_NM, CORNELL_WHITE_4NM,
};
pub use detail::{
    detail_energy, detail_energy_report, temporal_stability, temporal_stability_report,
    texture_repetition_score, DetailEnergyReport, TemporalStabilityReport, REFERENCE_HEIGHT,
    REFERENCE_SAMPLES, REFERENCE_WIDTH,
};
pub use flip::{
    flip, flip_with_ppd, srgb_to_linear, DEFAULT_HEIGHT, DEFAULT_PPD, DEFAULT_SAMPLES,
    DEFAULT_WIDTH,
};
pub use ground_truth::{
    build_colorchecker_scene, build_cornell_scene, build_lamp_wall_scene, cornell_camera_ray,
    delta_e_at_45_0, evaluate_colorchecker, evaluate_colorchecker_vs_xrite_2014,
    evaluate_cornell_box, evaluate_lamp_wall, evaluate_measured_brdf, evaluate_model_grid,
    fit_ggx_material, grid_log_rmse, in_plane_dir, lamp_wall_camera, measured_brdf_index_by_name,
    ohta_vs_xrite_2014_spread, peak_outgoing_angle_deg, score_material_against_measured,
    ColorCheckerPatchResult, ColorCheckerReport, ColorCheckerRun, CornellBoxReport,
    CornellColorBleed, CornellRegionResult, Illuminant, LampWallReport, MeasuredBrdfReport,
    XriteColorCheckerReport, LAMP_WALL_BULB_HEIGHT_M, LAMP_WALL_DISTANCE_M,
    LAMP_WALL_EXPECTED_CUTOFF_DROP_M, LOG_RMSE_EPS,
};
pub use image::{colorize_heatmap, FloatImage, RgbImage, FLOAT_IMAGE_MAGIC};
pub use measured_brdf_data::{
    MeasuredBrdf, MEASURED_BRDFS, MEASURED_BRDF_COUNT, MEASURED_THETA_I_COUNT,
    MEASURED_THETA_O_COUNT,
};
pub use photo_match::{
    colour_stats, crop_rgb, exposure_gap_stops, log_lum_emd, match_exposure, resize_rgb,
    score_pair, ColourStats, PhotoPairScore, Rect, GLANCE_FLIP_PPD, GLANCE_FLIP_WIDTH,
    LOG_LUM_BINS, LOG_LUM_BIN_WIDTH, LOG_LUM_MIN,
};
#[cfg(feature = "std")]
pub use render::render_reference_cached;
pub use render::{
    render_live, render_live_linear, render_reference_trace_with_seed, render_reference_with_seed,
    scene_cache_hash, trace_live_ray_linear, GBuffer, GBufferPixel,
};
