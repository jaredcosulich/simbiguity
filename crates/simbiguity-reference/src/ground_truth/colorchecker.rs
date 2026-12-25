//! Macbeth ColorChecker Classic physical ground-truth validation benchmark
//! against the 24-patch spectral reflectances of Ohta (1997) / ISO 17321-1:2012
//! under CIE Standard Illuminants A (tungsten) and D65 (daylight).

use alloc::vec::Vec;

use simbiguity_colour::{
    cie::{light_xyz, white_point},
    lab_under, Bands, Lab, Spectrum, Xyz, BANDS,
};
use simbiguity_core::Rng;
use simbiguity_geometry::Ray;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::pathtrace::trace_radiance;
use simbiguity_render::scene::{LightSource, Material, Scene};
use simbiguity_render::{Mesh, TraceScene};

use crate::colorchecker_data::{COLORCHECKER_PATCHES, COLORCHECKER_PATCH_COUNT};
use crate::ground_truth::colorchecker_xrite::aggregate_against_reference;
pub use crate::ground_truth::colorchecker_xrite::{
    evaluate_colorchecker_vs_xrite_2014, ohta_vs_xrite_2014_spread, XriteColorCheckerReport,
};
use crate::ground_truth::{d65_surface_linear_rgb, xyz_to_lab_scaled};
use crate::render::trace_live_ray_linear;

/// Standard CIE illuminant supported by the ColorChecker benchmark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Illuminant {
    /// CIE Standard Illuminant A (gas-filled tungsten filament, 2856 K).
    A,
    /// CIE Standard Illuminant D50 (horizon daylight, 5003 K, ICC PCS white).
    D50,
    /// CIE Standard Illuminant D65 (average north-sky daylight, 6504 K).
    D65,
}

impl Illuminant {
    /// Short name (`"A"`, `"D50"`, or `"D65"`).
    pub const fn name(self) -> &'static str {
        match self {
            Illuminant::A => "A",
            Illuminant::D50 => "D50",
            Illuminant::D65 => "D65",
        }
    }

    /// Relative spectral power distribution (`380..=780 nm`, 5 nm step).
    pub fn spectrum(self) -> Spectrum {
        match self {
            Illuminant::A => Spectrum::illuminant_a(),
            Illuminant::D50 => Spectrum::d50(),
            Illuminant::D65 => Spectrum::d65(),
        }
    }
}

/// Per-patch colorimetric comparison on the 24-patch Macbeth ColorChecker.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorCheckerPatchResult {
    /// 1-based standard patch index (`1..=24`).
    pub index: usize,
    /// Patch name.
    pub name: &'static str,
    /// `true` for the 12 saturated primary/secondary patches (`7..=18`).
    pub saturated: bool,
    /// Ground-truth CIELAB computed directly from `reflectance × illuminant × CMF`.
    pub reference_lab: Lab,
    /// Rendered CIELAB.
    pub rendered_lab: Lab,
    /// CIEDE2000 colour error between `reference_lab` and `rendered_lab`.
    pub delta_e: f64,
}

/// Aggregate ΔE₀₀ metrics for one ColorChecker rendering pipeline.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorCheckerRun {
    /// Per-patch results (`24` entries).
    pub patches: Vec<ColorCheckerPatchResult>,
    /// Mean ΔE₀₀ across all 24 patches.
    pub mean_delta_e: f64,
    /// Maximum ΔE₀₀ across all 24 patches.
    pub max_delta_e: f64,
    /// Name of the patch with the largest ΔE₀₀.
    pub worst_patch: &'static str,
    /// Mean ΔE₀₀ across the 18 chromatic patches (`1..=18`).
    pub chromatic_mean_delta_e: f64,
    /// Mean ΔE₀₀ across the 12 saturated primary/secondary patches (`7..=18`).
    pub saturated_mean_delta_e: f64,
    /// Mean ΔE₀₀ across the 6 neutral greyscale patches (`19..=24`).
    pub neutral_mean_delta_e: f64,
}

/// Complete Macbeth ColorChecker ground-truth benchmark report under one
/// CIE standard illuminant, comparing path tracer vs live renderer and
/// 8-band spectral shading vs plain linear-sRGB shading.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorCheckerReport {
    /// Illuminant used (`A` or `D65`).
    pub illuminant: Illuminant,
    /// Path tracer with 8-band spectral transport (`Bands::xyz()` at the eye,
    /// no mid-pipeline sRGB gamut clipping).
    pub pathtrace_spectral: ColorCheckerRun,
    /// Path tracer with `Scene::shade_spectral()` (8-band effective albedo
    /// clamped to non-negative linear sRGB `[0, 1]`, matching the GPU shader).
    pub pathtrace_shade_spectral: ColorCheckerRun,
    /// Path tracer (`TraceScene` + `trace_radiance`) with plain linear-sRGB shading.
    pub pathtrace_linear_srgb: ColorCheckerRun,
    /// Live renderer (`trace_live_ray_linear`, PBR BRDF) with `Scene::shade_spectral()`.
    pub live_spectral: ColorCheckerRun,
    /// Live renderer (`trace_live_ray_linear`, PBR BRDF) with plain linear-sRGB shading.
    pub live_linear_srgb: ColorCheckerRun,
    /// Reduction in mean ΔE₀₀ on the 12 saturated patches from enabling 8-band
    /// spectral transport in the path tracer (`linear_srgb − spectral`;
    /// positive means spectral is more accurate).
    pub pathtrace_saturated_improvement: f64,
    /// Reduction in mean ΔE₀₀ on the 12 saturated patches from enabling
    /// `Scene::shade_spectral()` in the path tracer.
    pub pathtrace_shade_saturated_improvement: f64,
    /// Reduction in mean ΔE₀₀ on the 12 saturated patches from enabling 8-band
    /// `Scene::shade_spectral()` in the live renderer (`linear_srgb − spectral`).
    pub live_saturated_improvement: f64,
}

/// Center position `(x, y)` of patch `i` (`0..24`) on the 4 × 6 ColorChecker
/// chart (and `i == 24` for the 100% white reference diffuser tile).
fn colorchecker_patch_center(i: usize) -> Vec3 {
    if i == COLORCHECKER_PATCH_COUNT {
        return Vec3::new(1.0, 0.0, 0.0);
    }
    let col = (i % 6) as f64;
    let row = (i / 6) as f64;
    let x = -0.50 + col * 0.20;
    let y = 0.30 - row * 0.20;
    Vec3::new(x, y, 0.0)
}

/// Builds the 24-patch Macbeth ColorChecker Classic [`Scene`] (plus a 25th
/// 100% white reference diffuser tile) illuminated under CIE 45°/0° geometry
/// by `illuminant`.
pub fn build_colorchecker_scene(
    illuminant: Illuminant,
    use_spectral: bool,
    use_pbr: bool,
) -> Scene {
    let mut scene = Scene::new();
    scene.ambient_lux = 0.0;
    let light_spec = illuminant.spectrum();

    let light_dir = Vec3::new(1.0, 0.0, 1.0).normalize().unwrap_or(Vec3::Z);
    let light_rgb = light_xyz(&light_spec)
        .normalised()
        .to_linear_srgb()
        .map(|c| c.max(0.0) as f32);
    scene.lights.push(LightSource::Sun {
        direction: light_dir,
        lux: 1000.0,
        color: light_rgb,
    });
    if use_spectral {
        scene.set_light_spectrum(0, &light_spec);
    }

    let tile = scene.add_mesh(Mesh::cuboid(Vec3::new(0.16, 0.16, 0.02)));
    for i in 0..=COLORCHECKER_PATCH_COUNT {
        let spec = COLORCHECKER_PATCHES
            .get(i)
            .map_or(Spectrum::constant(1.0), |p| p.spectrum());
        let d65_rgb = d65_surface_linear_rgb(&spec).map(|c| c as f32);
        let mat = if use_pbr {
            Material::pbr(d65_rgb, 1.0, 0.0)
        } else {
            Material::lit(d65_rgb)
        };
        let center = colorchecker_patch_center(i);
        let node = scene.add_node(tile, Mat4::translation(center), mat);
        if use_spectral {
            scene.set_surface_reflectance(node, &spec);
        }
    }
    if use_spectral {
        let _ = scene.shade_spectral();
    }
    scene
}

/// Builds a 3-channel [`TraceScene`] batch encoding spectral bands `(b0, b1, b2)`
/// of the ColorChecker chart under `light_bands` and `light_dir`.
pub(crate) fn build_colorchecker_band_batch(
    light_bands: &[f64; BANDS],
    light_dir: Vec3,
    b0: usize,
    b1: usize,
    b2: Option<usize>,
) -> TraceScene {
    let mut s = Scene::new();
    s.ambient_lux = 0.0;
    let lc = [
        light_bands[b0] as f32,
        light_bands[b1] as f32,
        b2.map_or(0.0, |b| light_bands[b] as f32),
    ];
    s.lights.push(LightSource::Sun {
        direction: light_dir,
        lux: 1000.0,
        color: lc,
    });
    let tile = s.add_mesh(Mesh::cuboid(Vec3::new(0.16, 0.16, 0.02)));
    for i in 0..=COLORCHECKER_PATCH_COUNT {
        let spec = COLORCHECKER_PATCHES
            .get(i)
            .map_or(Spectrum::constant(1.0), |p| p.spectrum());
        let rb = Bands::from_spectrum(&spec).0;
        let mat = Material::lit([
            rb[b0] as f32,
            rb[b1] as f32,
            b2.map_or(0.0, |b| rb[b] as f32),
        ]);
        s.add_node(tile, Mat4::translation(colorchecker_patch_center(i)), mat);
    }
    TraceScene::from_scene(&s)
}

/// Traces one ColorChecker patch across all three 3-band batches and integrates
/// the resulting 8-band spectrum to CIE XYZ via `Bands::xyz()`.
pub(crate) fn sample_colorchecker_8band_patch(
    batches: &[TraceScene; 3],
    patch_idx: usize,
    n_samples: usize,
    seed: u64,
) -> Xyz {
    let center = colorchecker_patch_center(patch_idx);
    let ray = Ray::new(Vec3::new(center.x, center.y, 1.5), -Vec3::Z);
    let mut out = [0.0; BANDS];
    for (bi, ts) in batches.iter().enumerate() {
        let mut rng = Rng::new(seed.wrapping_add((patch_idx as u64) * 31 + bi as u64));
        let mut sum = [0.0; 3];
        for _ in 0..n_samples {
            let rad = trace_radiance(ts, ray, 4, &mut rng);
            sum[0] += rad[0];
            sum[1] += rad[1];
            sum[2] += rad[2];
        }
        let inv = 1.0 / n_samples as f64;
        let base = bi * 3;
        for k in 0..3 {
            if base + k < BANDS {
                out[base + k] = sum[k] * inv;
            }
        }
    }
    Bands(out).xyz()
}

/// Evaluates the 24-patch ColorChecker through `TraceScene` (`trace_radiance`)
/// in true 8-band spectral transport (3 channel-batched passes covering all 8
/// bands of `simbiguity_colour::Bands`, converted to XYZ via `Bands::xyz()`
/// without mid-pipeline sRGB gamut clipping).
fn run_colorchecker_8band_pathtrace(
    illuminant: Illuminant,
    samples_per_patch: usize,
    seed: u64,
) -> ColorCheckerRun {
    let light_spec = illuminant.spectrum();
    let light_bands = Bands::from_spectrum(&light_spec).0;
    let light_dir = Vec3::new(1.0, 0.0, 1.0).normalize().unwrap_or(Vec3::Z);
    let n_samples = samples_per_patch.max(1);

    let batches = [
        build_colorchecker_band_batch(&light_bands, light_dir, 0, 1, Some(2)),
        build_colorchecker_band_batch(&light_bands, light_dir, 3, 4, Some(5)),
        build_colorchecker_band_batch(&light_bands, light_dir, 6, 7, None),
    ];

    let white_xyz_raw =
        sample_colorchecker_8band_patch(&batches, COLORCHECKER_PATCH_COUNT, n_samples, seed);
    let white_y = white_xyz_raw.y.max(1e-12);
    let white_wp = white_xyz_raw.normalised();

    aggregate_colorchecker_run(illuminant, |i| {
        let xyz = sample_colorchecker_8band_patch(&batches, i, n_samples, seed);
        xyz_to_lab_scaled(xyz, white_y, white_wp)
    })
}

/// Samples one ColorChecker patch through either the path tracer (`trace_scene`
/// is `Some`) or the live CPU renderer (`trace_scene` is `None`).
fn sample_colorchecker_rgb_patch(
    scene: &Scene,
    trace_scene: Option<&TraceScene>,
    patch_idx: usize,
    n_samples: usize,
    rng: &mut Rng,
) -> [f64; 3] {
    let center = colorchecker_patch_center(patch_idx);
    let ray = Ray::new(Vec3::new(center.x, center.y, 1.5), -Vec3::Z);
    if let Some(ts) = trace_scene {
        let mut sum = [0.0; 3];
        for _ in 0..n_samples {
            let rad = trace_radiance(ts, ray, 4, rng);
            sum[0] += rad[0];
            sum[1] += rad[1];
            sum[2] += rad[2];
        }
        let inv = 1.0 / n_samples as f64;
        [sum[0] * inv, sum[1] * inv, sum[2] * inv]
    } else {
        trace_live_ray_linear(scene, &ray)
    }
}

/// Evaluates one RGB ColorChecker scene either via the path tracer
/// (`use_pathtrace == true`) or the live CPU renderer (`use_pathtrace == false`)
/// against exact CIE 1931 ground truth under `illuminant`.
fn run_colorchecker_rgb_pipeline(
    scene: &Scene,
    illuminant: Illuminant,
    use_pathtrace: bool,
    samples_per_patch: usize,
    seed: u64,
) -> ColorCheckerRun {
    let trace_scene = use_pathtrace.then(|| TraceScene::from_scene(scene));
    let n_samples = samples_per_patch.max(1);
    let mut rng = Rng::new(seed);

    let white_rad = sample_colorchecker_rgb_patch(
        scene,
        trace_scene.as_ref(),
        COLORCHECKER_PATCH_COUNT,
        n_samples,
        &mut rng,
    );
    let white_xyz_raw = Xyz::from_linear_srgb(white_rad);
    let white_y = white_xyz_raw.y.max(1e-12);
    let white_wp = white_xyz_raw.normalised();

    aggregate_colorchecker_run(illuminant, |i| {
        let rad =
            sample_colorchecker_rgb_patch(scene, trace_scene.as_ref(), i, n_samples, &mut rng);
        xyz_to_lab_scaled(Xyz::from_linear_srgb(rad), white_y, white_wp)
    })
}

/// Computes per-patch and aggregate ΔE₀₀ statistics for all 24 ColorChecker
/// patches under `illuminant` against exact CIE 1931 ground truth.
fn aggregate_colorchecker_run(
    illuminant: Illuminant,
    rendered_lab_for: impl FnMut(usize) -> Lab,
) -> ColorCheckerRun {
    let light_spec = illuminant.spectrum();
    let gt_wp = white_point(&light_spec).unwrap_or(Xyz::new(0.95047, 1.0, 1.08883));
    aggregate_against_reference(
        |i| {
            lab_under(&COLORCHECKER_PATCHES[i].spectrum(), &light_spec)
                .unwrap_or_else(|_| Lab::from_xyz(Xyz::new(0.0, 0.0, 0.0), gt_wp))
        },
        rendered_lab_for,
    )
}

/// Evaluates all 24 Macbeth ColorChecker Classic patches under `illuminant`
/// (`Illuminant::A` or `Illuminant::D65`) across both the path tracer and the
/// live renderer, comparing opt-in 8-band `spectral` shading against plain
/// linear-sRGB shading in CIEDE2000 (ΔE₀₀).
pub fn evaluate_colorchecker(
    illuminant: Illuminant,
    samples_per_patch: usize,
    seed: u64,
) -> ColorCheckerReport {
    let pt_shade_scene = build_colorchecker_scene(illuminant, true, false);
    let pt_rgb_scene = build_colorchecker_scene(illuminant, false, false);
    let live_spec_scene = build_colorchecker_scene(illuminant, true, true);
    let live_rgb_scene = build_colorchecker_scene(illuminant, false, true);

    let pathtrace_spectral = run_colorchecker_8band_pathtrace(illuminant, samples_per_patch, seed);
    let pathtrace_shade_spectral =
        run_colorchecker_rgb_pipeline(&pt_shade_scene, illuminant, true, samples_per_patch, seed);
    let pathtrace_linear_srgb = run_colorchecker_rgb_pipeline(
        &pt_rgb_scene,
        illuminant,
        true,
        samples_per_patch,
        seed.wrapping_add(1),
    );
    let live_spectral = run_colorchecker_rgb_pipeline(&live_spec_scene, illuminant, false, 1, seed);
    let live_linear_srgb =
        run_colorchecker_rgb_pipeline(&live_rgb_scene, illuminant, false, 1, seed);

    let pathtrace_saturated_improvement =
        pathtrace_linear_srgb.saturated_mean_delta_e - pathtrace_spectral.saturated_mean_delta_e;
    let pathtrace_shade_saturated_improvement = pathtrace_linear_srgb.saturated_mean_delta_e
        - pathtrace_shade_spectral.saturated_mean_delta_e;
    let live_saturated_improvement =
        live_linear_srgb.saturated_mean_delta_e - live_spectral.saturated_mean_delta_e;

    ColorCheckerReport {
        illuminant,
        pathtrace_spectral,
        pathtrace_shade_spectral,
        pathtrace_linear_srgb,
        live_spectral,
        live_linear_srgb,
        pathtrace_saturated_improvement,
        pathtrace_shade_saturated_improvement,
        live_saturated_improvement,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Illuminant::name` and `Illuminant::spectrum` distinguish warm tungsten
    /// CIE A from daylight CIE D65.
    #[test]
    fn illuminant_metadata_and_spectra() {
        assert_eq!(Illuminant::A.name(), "A");
        assert_eq!(Illuminant::D50.name(), "D50");
        assert_eq!(Illuminant::D65.name(), "D65");
        let a = Illuminant::A.spectrum();
        let d50 = Illuminant::D50.spectrum();
        let d65 = Illuminant::D65.spectrum();
        // CIE A rises strongly from blue (450 nm) to red (700 nm); D65 does not;
        // D50 sits warmer than D65 and cooler than A.
        assert!(a.at(700.0) > a.at(450.0) * 4.0);
        assert!(d65.at(450.0) > d65.at(700.0));
        assert!(d50.at(700.0) / d50.at(450.0) > d65.at(700.0) / d65.at(450.0));
        assert!(d50.at(700.0) / d50.at(450.0) < a.at(700.0) / a.at(450.0));
    }

    /// `colorchecker_patch_center` places the 24 chart patches on a distinct
    /// 4 × 6 grid and puts the 100% white reference tile off to `+X = 1.0`.
    #[test]
    fn colorchecker_patch_centers_form_grid_plus_white_tile() {
        let p0 = colorchecker_patch_center(0);
        let p5 = colorchecker_patch_center(5);
        let p23 = colorchecker_patch_center(23);
        let white = colorchecker_patch_center(COLORCHECKER_PATCH_COUNT);
        assert!((p0.x + 0.50).abs() <= 1e-12);
        assert!((p5.x - 0.50).abs() <= 1e-12);
        assert!((p0.y - 0.30).abs() <= 1e-12);
        assert!((p23.y + 0.30).abs() <= 1e-12);
        assert!((white.x - 1.0).abs() <= 1e-12);
    }

    /// `build_colorchecker_scene` builds all 25 tiles (24 patches + white tile)
    /// and populates spectral reflectance / light spectrum entries when enabled.
    #[test]
    fn build_colorchecker_scene_configures_spectral_and_pbr_modes() {
        let spec_scene = build_colorchecker_scene(Illuminant::A, true, true);
        let rgb_scene = build_colorchecker_scene(Illuminant::D65, false, false);
        assert_eq!(spec_scene.nodes.len(), COLORCHECKER_PATCH_COUNT + 1);
        assert_eq!(rgb_scene.nodes.len(), COLORCHECKER_PATCH_COUNT + 1);
        assert_eq!(
            spec_scene.spectral.surfaces.len(),
            COLORCHECKER_PATCH_COUNT + 1
        );
        assert_eq!(spec_scene.spectral.lights.len(), 1);
        assert!(rgb_scene.spectral.surfaces.is_empty());
        assert!(rgb_scene.spectral.lights.is_empty());
    }

    /// `aggregate_colorchecker_run` reports zero error for exact ground truth
    /// and identifies a single perturbed patch as `worst_patch`.
    #[test]
    fn aggregate_colorchecker_run_reports_zero_and_detects_worst_patch() {
        let light = Illuminant::D65.spectrum();
        let exact = aggregate_colorchecker_run(Illuminant::D65, |i| {
            lab_under(&COLORCHECKER_PATCHES[i].spectrum(), &light).expect("valid lab")
        });
        assert_eq!(exact.patches.len(), COLORCHECKER_PATCH_COUNT);
        assert!(exact.mean_delta_e <= 1e-12);
        assert!(exact.max_delta_e <= 1e-12);

        let perturbed = aggregate_colorchecker_run(Illuminant::D65, |i| {
            let mut lab =
                lab_under(&COLORCHECKER_PATCHES[i].spectrum(), &light).expect("valid lab");
            if i == 14 {
                lab.a += 15.0;
            }
            lab
        });
        assert_eq!(perturbed.worst_patch, "red");
        assert!(perturbed.max_delta_e > 4.0);
        assert!(perturbed.saturated_mean_delta_e > perturbed.neutral_mean_delta_e);
    }

    /// Target acceptance test: Macbeth ColorChecker Classic under tungsten CIE A
    /// achieves mean ΔE₀₀ <= 2.0 (pinned <= 1.50 in `site/realism-floor.txt`) with
    /// 8-band spectral path tracing, and demonstrates substantial improvement on
    /// the 12 saturated patches over plain linear-sRGB shading in both the path
    /// tracer and the live PBR renderer.
    #[test]
    fn colorchecker_under_a_delta_e() {
        let report = evaluate_colorchecker(Illuminant::A, 8, 1);
        assert_eq!(report.illuminant, Illuminant::A);
        assert_eq!(report.pathtrace_spectral.patches.len(), 24);
        assert!(
            report.pathtrace_spectral.mean_delta_e <= 2.0,
            "CIE A 8-band path tracer mean ΔE00 {:.3} exceeds 2.0 target (floor 1.50)",
            report.pathtrace_spectral.mean_delta_e
        );
        assert!(
            report.pathtrace_spectral.mean_delta_e <= 1.50,
            "CIE A 8-band path tracer mean ΔE00 {:.3} exceeds 1.50 floor",
            report.pathtrace_spectral.mean_delta_e
        );
        assert!(
            report.pathtrace_saturated_improvement > 3.0,
            "expected 8-band spectral to improve CIE A saturated patches by > 3 ΔE00, got {:+.3}",
            report.pathtrace_saturated_improvement
        );
        assert!(
            report.live_saturated_improvement > 1.0,
            "expected live PBR shade_spectral to improve CIE A saturated patches by > 1 ΔE00, got {:+.3}",
            report.live_saturated_improvement
        );
        assert!(
            report.live_spectral.mean_delta_e < report.live_linear_srgb.mean_delta_e,
            "live spectral ({:.3}) should beat live linear sRGB ({:.3}) under CIE A",
            report.live_spectral.mean_delta_e,
            report.live_linear_srgb.mean_delta_e
        );
    }

    /// Target acceptance test: Macbeth ColorChecker Classic under daylight CIE D65
    /// achieves mean ΔE₀₀ <= 2.0 (pinned <= 1.50 in `site/realism-floor.txt`) with
    /// 8-band spectral path tracing, and keeps live PBR shading tightly bounded.
    #[test]
    fn colorchecker_under_d65_delta_e() {
        let report = evaluate_colorchecker(Illuminant::D65, 8, 1);
        assert_eq!(report.illuminant, Illuminant::D65);
        assert_eq!(report.pathtrace_spectral.patches.len(), 24);
        assert!(
            report.pathtrace_spectral.mean_delta_e <= 2.0,
            "CIE D65 8-band path tracer mean ΔE00 {:.3} exceeds 2.0 target",
            report.pathtrace_spectral.mean_delta_e
        );
        assert!(
            report.pathtrace_spectral.mean_delta_e <= 1.50,
            "CIE D65 8-band path tracer mean ΔE00 {:.3} exceeds 1.50 floor",
            report.pathtrace_spectral.mean_delta_e
        );
        assert!(
            report.pathtrace_shade_spectral.mean_delta_e <= 2.0,
            "CIE D65 shade_spectral path tracer mean ΔE00 {:.3} exceeds 2.0",
            report.pathtrace_shade_spectral.mean_delta_e
        );
        assert!(
            report.live_spectral.mean_delta_e <= 2.5,
            "CIE D65 live PBR spectral mean ΔE00 {:.3} exceeds 2.5",
            report.live_spectral.mean_delta_e
        );
    }

    /// Target acceptance test: path-traced 8-band ColorChecker under CIE D50
    /// against X-Rite's post-November 2014 CIELAB specification stays within
    /// 4.0 (±10%) mean ΔE₀₀ (pinned <= 2.00 in `site/realism-floor.txt`).
    #[test]
    fn colorchecker_d50_vs_xrite_2014() {
        let target_max = 4.0_f64;
        let rel_tol = 0.10_f64;
        let report = evaluate_colorchecker_vs_xrite_2014(8, 1);
        assert_eq!(
            report.pathtrace_vs_xrite_2014.patches.len(),
            COLORCHECKER_PATCH_COUNT
        );
        assert_eq!(
            crate::colorchecker_data::XRITE_2014_LAB_D50.len(),
            COLORCHECKER_PATCH_COUNT
        );
        assert!(
            report.pathtrace_vs_xrite_2014.mean_delta_e <= target_max,
            "CIE D50 8-band path tracer vs X-Rite 2014 mean ΔE00 {:.3} exceeds {target_max:.1} target",
            report.pathtrace_vs_xrite_2014.mean_delta_e
        );
        assert!(
            report.pathtrace_vs_xrite_2014.mean_delta_e <= target_max * (1.0 + rel_tol),
            "CIE D50 8-band path tracer vs X-Rite 2014 mean ΔE00 {:.3} exceeds target + 10%",
            report.pathtrace_vs_xrite_2014.mean_delta_e
        );
        assert!(
            report.pathtrace_vs_xrite_2014.mean_delta_e <= 2.00,
            "CIE D50 8-band path tracer vs X-Rite 2014 mean ΔE00 {:.3} exceeds 2.00 floor",
            report.pathtrace_vs_xrite_2014.mean_delta_e
        );
        assert!(
            report.ohta_vs_xrite_2014_spread >= 0.5,
            "expected non-zero inter-instrument spread, got {:.3}",
            report.ohta_vs_xrite_2014_spread
        );
    }

    /// Advisory acceptance test: documents the real inter-instrument spread
    /// (≥ 0.5 ± 0.5 mean ΔE₀₀) between Ohta (1997) / ISO 17321-1 and X-Rite's
    /// post-November 2014 pigment formulation under CIE D50.
    #[test]
    fn ohta_vs_xrite_2014_spread() {
        let target_min = 0.5_f64;
        let tol = 0.5_f64;
        assert_eq!(COLORCHECKER_PATCHES.len(), COLORCHECKER_PATCH_COUNT);
        assert_eq!(
            crate::colorchecker_data::XRITE_2014_LAB_D50.len(),
            COLORCHECKER_PATCH_COUNT
        );
        let spread = super::ohta_vs_xrite_2014_spread();
        assert!(
            spread.is_finite() && spread >= target_min && spread >= target_min - tol,
            "expected Ohta 1997 vs X-Rite 2014 D50 spread >= {target_min} ΔE00, got {:.3}",
            spread
        );
        assert!(
            spread <= 4.0,
            "Ohta 1997 vs X-Rite 2014 D50 spread {:.3} unexpectedly large",
            spread
        );
    }
}
