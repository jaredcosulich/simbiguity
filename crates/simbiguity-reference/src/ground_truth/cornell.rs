//! Cornell Box physical ground-truth validation benchmark against the
//! published Cornell University Program of Computer Graphics dataset
//! (`data.html` / `box.mdla` / `box.rgbe`).
//!
//! All transport passes execute directly through `simbiguity_render`'s real
//! path tracer ([`trace_radiance`] on [`TraceScene::from_scene`]) and
//! [`Scene::shade_spectral`], with the published rectangular ceiling luminaire
//! represented as a [`LightSource::Area`] with [`LightShape::Rect`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_colour::{
    cie::{cmf_at, colour_matching, light_xyz},
    delta_e_2000,
    spectrum::SAMPLES,
    Bands, Lab, Spectrum, Xyz, BANDS,
};
use simbiguity_core::Rng;
use simbiguity_geometry::Ray;
use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::pathtrace::trace_radiance;
use simbiguity_render::scene::{LightShape, LightSource, Material, Scene};
use simbiguity_render::trace::integrator::{trace_radiance_qmc, BounceQmc};
use simbiguity_render::{Mesh, SpectralMode, TraceScene};

use crate::cornell_data::{
    cornell_green_spectrum, cornell_light_exitance, cornell_light_radiance_spectrum,
    cornell_red_spectrum, cornell_white_spectrum, sample_cornell_4nm, CornellSurfaceKind,
    CORNELL_CAMERA_EYE_M, CORNELL_CAMERA_FOCAL_M, CORNELL_CAMERA_SENSOR_M, CORNELL_GREEN_4NM,
    CORNELL_LIGHT_REFLECTANCE, CORNELL_QUADS, CORNELL_RED_4NM, CORNELL_RGBE_REGIONS,
    CORNELL_RGBE_SIZE, CORNELL_SAMPLES, CORNELL_START_NM, CORNELL_STEP_NM, CORNELL_WHITE_4NM,
};
use crate::ground_truth::{d65_surface_linear_rgb, linear_rgb_to_lab, xyz_to_lab_scaled};

/// Published rectangular ceiling luminaire geometry (metres, from `CORNELL_QUADS[1]`).
const LIGHT_CENTER: Vec3 = Vec3::new(0.278, 0.5488 - 2e-3, 0.2795);
const LIGHT_WIDTH: f64 = 0.130;
const LIGHT_HEIGHT: f64 = 0.105;
/// Unit-radiance flux (`π · W · H`) so `LightSource::Area::color` carries
/// direct Lambertian radiance per channel in `ltc_rect_irradiance`.
const LIGHT_UNIT_RADIANCE_LUMENS: f64 = core::f64::consts::PI * LIGHT_WIDTH * LIGHT_HEIGHT;

/// Per-region comparison for the Cornell box benchmark.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CornellRegionResult {
    /// Region identifier (matching `CORNELL_RGBE_REGIONS`).
    pub name: &'static str,
    /// Path-traced 8-band spectral linear sRGB radiance (`trace_radiance`).
    pub spectral_8band_rgb: [f64; 3],
    /// Path-traced `Scene::shade_spectral()` linear sRGB radiance (`trace_radiance`).
    pub shade_spectral_rgb: [f64; 3],
    /// Path-traced 76-wavelength (4 nm) spectral linear sRGB radiance (`trace_radiance`).
    pub spectral_full_rgb: [f64; 3],
    /// Path-traced single-pass Hero-wavelength spectral linear sRGB radiance.
    pub hero_rgb: [f64; 3],
    /// Path-traced plain linear-sRGB radiance (D65 albedos × light RGB tint).
    pub linear_srgb_rgb: [f64; 3],
    /// Cornell PCG published `box.rgbe` region mean.
    pub published_rgbe: [f64; 3],
    /// CIEDE2000 colour error of 8-band spectral vs full 4 nm spectral truth.
    pub delta_e_8band_vs_full: f64,
    /// CIEDE2000 colour error of single-pass Hero mode vs full 4 nm spectral truth.
    pub delta_e_hero_vs_full: f64,
    /// CIEDE2000 colour error of `Scene::shade_spectral()` vs full 4 nm spectral truth.
    pub delta_e_shade_vs_full: f64,
    /// CIEDE2000 colour error of plain linear-sRGB vs full 4 nm spectral truth.
    pub delta_e_rgb_vs_full: f64,
    /// CIEDE2000 colour error of 8-band spectral directly vs published `box.rgbe`.
    pub delta_e_8band_vs_rgbe: f64,
    /// Relative luminance (`Y`) error of 8-band spectral vs full 4 nm spectral truth.
    pub radiance_rel_err_8band: f64,
    /// Relative luminance (`Y`) error of 8-band spectral vs published `box.rgbe`
    /// (both normalised to the back-wall white centre).
    pub radiance_rel_err_vs_rgbe: f64,
    /// CIELAB coordinates of the 8-band spectral render (adapted to light white).
    pub lab_8band: Lab,
    /// CIELAB coordinates of the full 4 nm spectral render.
    pub lab_full: Lab,
    /// CIELAB coordinates of Cornell PCG's published `box.rgbe` region.
    pub lab_rgbe: Lab,
}

/// Quantified colour bleeding on the Cornell box white surfaces next to the
/// red and green walls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CornellColorBleed {
    /// Perceptual shift (ΔE₀₀) on the white back wall next to the red wall vs
    /// the white back-wall centre (8-band spectral path tracer).
    pub back_wall_red_delta_e: f64,
    /// Perceptual shift (ΔE₀₀) on the white back wall next to the green wall
    /// vs the white back-wall centre (8-band spectral path tracer).
    pub back_wall_green_delta_e: f64,
    /// CIELAB `Δa*` shift on the back wall near the red wall (positive = red/pink).
    pub back_wall_red_da: f64,
    /// CIELAB `Δa*` shift on the back wall near the green wall (negative = green).
    pub back_wall_green_da: f64,
    /// Full-spectrum (4 nm) `Δa*` on the back wall near the red wall.
    pub full_back_wall_red_da: f64,
    /// Full-spectrum (4 nm) `Δa*` on the back wall near the green wall.
    pub full_back_wall_green_da: f64,
    /// Published `box.rgbe` `Δa*` on the back wall near the red wall.
    pub rgbe_back_wall_red_da: f64,
    /// Published `box.rgbe` `Δa*` on the back wall near the green wall.
    pub rgbe_back_wall_green_da: f64,
    /// CIELAB `Δa*` on the white ceiling near the red wall.
    pub ceiling_red_da: f64,
    /// CIELAB `Δa*` on the white ceiling near the green wall.
    pub ceiling_green_da: f64,
    /// CIELAB `Δa*` on the white floor near the red wall.
    pub floor_red_da: f64,
    /// CIELAB `Δa*` on the white floor near the green wall.
    pub floor_green_da: f64,
}

/// Summary report of the Cornell box ground-truth benchmark.
#[derive(Debug, Clone, PartialEq)]
pub struct CornellBoxReport {
    /// Samples traced per camera ray in each region's 3 × 3 probe grid.
    pub samples_per_ray: usize,
    /// Per-region results (all 11 non-light surfaces: left red wall, right
    /// green wall, back wall, ceiling, floor, and 6 bleed zones).
    pub regions: Vec<CornellRegionResult>,
    /// Mean ΔE₀₀ across the 5 primary surfaces (left red wall, right green
    /// wall, back wall centre, ceiling front, floor front) for 8-band spectral
    /// vs full 4 nm measured-spectrum transport.
    pub walls_mean_delta_e: f64,
    /// Maximum ΔE₀₀ across the 5 primary surfaces (8-band spectral vs full 4 nm).
    pub walls_max_delta_e: f64,
    /// Mean ΔE₀₀ across the 5 primary surfaces for `Scene::shade_spectral()`
    /// vs full 4 nm measured-spectrum transport.
    pub walls_shade_spectral_mean_delta_e: f64,
    /// Maximum ΔE₀₀ across the 5 primary surfaces for `Scene::shade_spectral()`
    /// vs full 4 nm measured-spectrum transport.
    pub walls_shade_spectral_max_delta_e: f64,
    /// Mean ΔE₀₀ across all 11 lit regions (8-band spectral vs full 4 nm).
    pub all_mean_delta_e: f64,
    /// Maximum ΔE₀₀ across all 11 lit regions (8-band spectral vs full 4 nm).
    pub all_max_delta_e: f64,
    /// Mean ΔE₀₀ across the 5 primary surfaces for plain linear-sRGB vs full 4 nm.
    pub walls_linear_srgb_mean_delta_e: f64,
    /// Maximum ΔE₀₀ across the 5 primary surfaces for plain linear-sRGB vs full 4 nm.
    pub walls_linear_srgb_max_delta_e: f64,
    /// Mean ΔE₀₀ across the 5 primary surfaces for single-pass Hero mode vs full 4 nm.
    pub walls_hero_mean_delta_e_vs_4nm: f64,
    /// Mean ΔE₀₀ across the 5 primary surfaces for plain RGB mode vs full 4 nm.
    pub walls_rgb_mean_delta_e_vs_4nm: f64,
    /// Mean ΔE₀₀ across all 5 primary surfaces (including red and green walls)
    /// directly vs Cornell PCG's published `box.rgbe`.
    pub walls_mean_delta_e_vs_rgbe: f64,
    /// Maximum ΔE₀₀ across all 5 primary surfaces directly vs published `box.rgbe`.
    pub walls_max_delta_e_vs_rgbe: f64,
    /// Mean ΔE₀₀ across the 3 primary white surfaces (back wall, ceiling, floor)
    /// directly vs Cornell PCG's published `box.rgbe`.
    pub white_surfaces_mean_delta_e_vs_rgbe: f64,
    /// Maximum ΔE₀₀ across the 3 primary white surfaces vs published `box.rgbe`.
    pub white_surfaces_max_delta_e_vs_rgbe: f64,
    /// Mean relative luminance error across the 5 primary surfaces (8-band vs full 4 nm).
    pub walls_mean_radiance_rel_err: f64,
    /// Maximum relative luminance error across the 5 primary surfaces (8-band vs full 4 nm).
    pub walls_max_radiance_rel_err: f64,
    /// Mean relative luminance error on the 3 white primary surfaces (back wall,
    /// ceiling, floor) against Cornell PCG's published `box.rgbe`.
    pub white_surfaces_rgbe_rel_err: f64,
    /// Colour bleeding measurements on white surfaces adjacent to red/green walls.
    pub color_bleed: CornellColorBleed,
}

/// Generates a primary camera ray matching Cornell's published pinhole camera
/// (`data.html` / `box.mdla`) for pixel `(px, py)` in the `512 × 512` frame.
pub fn cornell_camera_ray(px: f64, py: f64) -> Ray {
    let size = f64::from(CORNELL_RGBE_SIZE);
    // Right-handed camera at (0.278, 0.273, -0.800) looking along +Z with +Y up:
    // screen-left is +X (left red wall at x ≈ 0.553 m), screen-right is -X
    // (right green wall at x = 0 m).
    let u = (0.5 - px / size) * CORNELL_CAMERA_SENSOR_M;
    let v = (0.5 - py / size) * CORNELL_CAMERA_SENSOR_M;
    let dir = Vec3::new(u, v, CORNELL_CAMERA_FOCAL_M)
        .normalize()
        .unwrap_or(Vec3::Z);
    Ray::new(CORNELL_CAMERA_EYE_M, dir)
}

/// Builds a Cornell box [`Scene`] with the 19 published quads (`Material::lit`)
/// and the rectangular ceiling luminaire (`LightSource::Area` with
/// `LightShape::Rect`) configured with `albedos` (`[white, red, green, light]`)
/// and per-channel luminaire radiance `light_color`.
fn build_cornell_channel_scene(albedos: [[f32; 3]; 4], light_color: [f32; 3]) -> Scene {
    let mut scene = Scene::new();
    scene.ambient_lux = 0.0;
    scene.lights.push(LightSource::Area {
        position: LIGHT_CENTER,
        shape: LightShape::Rect {
            right: Vec3::X,
            up: Vec3::Z,
            width: LIGHT_WIDTH,
            height: LIGHT_HEIGHT,
        },
        lumens: LIGHT_UNIT_RADIANCE_LUMENS,
        range: 0.0,
        color: light_color,
        axis: -Vec3::Y,
        ies: None,
    });

    for quad in &CORNELL_QUADS {
        let v: [Vec3; 4] = quad
            .vertices_mm
            .map(|p| Vec3::new(p[0] * 1e-3, p[1] * 1e-3, p[2] * 1e-3));
        let face_normal = (v[1] - v[0])
            .cross(v[2] - v[0])
            .normalize()
            .unwrap_or(Vec3::Y);
        let mut vertices = Vec::with_capacity(4 * 6);
        for p in v {
            vertices.push(p.x as f32);
            vertices.push(p.y as f32);
            vertices.push(p.z as f32);
            vertices.push(face_normal.x as f32);
            vertices.push(face_normal.y as f32);
            vertices.push(face_normal.z as f32);
        }
        let mesh = scene.add_mesh(Mesh {
            vertices,
            indices: vec![0, 1, 2, 0, 2, 3],
            surface: Vec::new(),
        });
        let mat_idx = match quad.kind {
            CornellSurfaceKind::White => 0,
            CornellSurfaceKind::Red => 1,
            CornellSurfaceKind::Green => 2,
            CornellSurfaceKind::Light => 3,
        };
        scene.add_node(mesh, Mat4::IDENTITY, Material::lit(albedos[mat_idx]));
    }
    scene
}

/// Builds a [`Scene`] for the published Cornell box using `simbiguity_render`'s
/// `spectral` API (`set_light_spectrum`, `set_surface_reflectance`, and
/// `shade_spectral`) and the rectangular ceiling luminaire (`LightSource::Area`).
pub fn build_cornell_scene() -> Scene {
    let white_spec = cornell_white_spectrum();
    let red_spec = cornell_red_spectrum();
    let green_spec = cornell_green_spectrum();
    let light_spec = cornell_light_radiance_spectrum();

    let y_cmf_sum: f64 = (0..SAMPLES).map(|i| colour_matching(i)[1]).sum();
    let light_xyz_raw = light_xyz(&light_spec);
    let light_rgb = Xyz::new(
        light_xyz_raw.x / y_cmf_sum,
        light_xyz_raw.y / y_cmf_sum,
        light_xyz_raw.z / y_cmf_sum,
    )
    .to_linear_srgb()
    .map(|c| c.max(0.0) as f32);

    let albedos = [
        d65_surface_linear_rgb(&white_spec).map(|c| c as f32),
        d65_surface_linear_rgb(&red_spec).map(|c| c as f32),
        d65_surface_linear_rgb(&green_spec).map(|c| c as f32),
        [CORNELL_LIGHT_REFLECTANCE as f32; 3],
    ];
    let mut scene = build_cornell_channel_scene(albedos, light_rgb);
    scene.set_light_spectrum(0, &light_spec);
    for (idx, quad) in CORNELL_QUADS.iter().enumerate() {
        let node = simbiguity_render::NodeId(idx);
        match quad.kind {
            CornellSurfaceKind::White => scene.set_surface_reflectance(node, &white_spec),
            CornellSurfaceKind::Red => scene.set_surface_reflectance(node, &red_spec),
            CornellSurfaceKind::Green => scene.set_surface_reflectance(node, &green_spec),
            CornellSurfaceKind::Light => {
                scene.set_surface_reflectance(
                    node,
                    &simbiguity_colour::Spectrum::constant(CORNELL_LIGHT_REFLECTANCE),
                );
            }
        }
    }
    let _ = scene.shade_spectral();
    scene
}

/// Channel-batched `TraceScene` suite executing all five Cornell transport
/// pipelines through `simbiguity_render::pathtrace::trace_radiance`.
struct CornellTracePipelines {
    batches_8: Vec<TraceScene>,
    batches_4nm: Vec<TraceScene>,
    hero: TraceScene,
    shade_spectral: TraceScene,
    linear_srgb: TraceScene,
    emit_8: [f64; BANDS],
    emit_4nm: [f64; CORNELL_SAMPLES],
    emit_rgb: [f64; 3],
    shade_light_rgb: [f64; 3],
}

/// Precomputed CIE 1931 4 nm CMF weights and illuminant white points for all
/// Cornell transport pipelines.
struct CornellWhitePoints {
    cmf_4nm: [[f64; 3]; CORNELL_SAMPLES],
    y_cmf_4nm: f64,
    y_cmf_8band: f64,
    light_wp_full: Xyz,
    light_wp_8: Xyz,
    light_wp_shade: Xyz,
    light_wp_rgb: Xyz,
}

/// Raw per-region mean radiances returned by [`sample_cornell_region`].
struct RawRegionRadiances {
    xyz_8: Xyz,
    xyz_full: Xyz,
    rgb_hero: [f64; 3],
    rgb_shade: [f64; 3],
    rgb_linear: [f64; 3],
}

/// Packs 3 scalar wavelength/band channels into one `TraceScene` built via
/// `TraceScene::from_scene` so `simbiguity_render::pathtrace::trace_radiance`
/// traces them directly.
fn build_spectral_batch_scene<const N: usize>(
    albedos: &[[f64; N]; 4],
    emit: &[f64; N],
    base: usize,
) -> TraceScene {
    let pick = |arr: &[f64; N], k: usize| -> f32 {
        if base + k < N {
            arr[base + k] as f32
        } else {
            0.0
        }
    };
    let mat_albedos = [
        [
            pick(&albedos[0], 0),
            pick(&albedos[0], 1),
            pick(&albedos[0], 2),
        ],
        [
            pick(&albedos[1], 0),
            pick(&albedos[1], 1),
            pick(&albedos[1], 2),
        ],
        [
            pick(&albedos[2], 0),
            pick(&albedos[2], 1),
            pick(&albedos[2], 2),
        ],
        [
            pick(&albedos[3], 0),
            pick(&albedos[3], 1),
            pick(&albedos[3], 2),
        ],
    ];
    let light_rgb = [pick(emit, 0), pick(emit, 1), pick(emit, 2)];
    let scene = build_cornell_channel_scene(mat_albedos, light_rgb);
    TraceScene::from_scene(&scene)
}

/// Builds all `TraceScene` batches for 8-band spectral, `Scene::shade_spectral`,
/// plain linear-sRGB, and full 76-wavelength 4 nm Cornell transport.
fn build_cornell_pipelines() -> CornellTracePipelines {
    let white_spec = cornell_white_spectrum();
    let red_spec = cornell_red_spectrum();
    let green_spec = cornell_green_spectrum();
    let light_spec = cornell_light_radiance_spectrum();
    let inv_pi = core::f64::consts::FRAC_1_PI;

    let y_cmf_sum: f64 = (0..SAMPLES).map(|i| colour_matching(i)[1]).sum();
    let light_xyz_raw = light_xyz(&light_spec);
    let emit_rgb = Xyz::new(
        light_xyz_raw.x / y_cmf_sum,
        light_xyz_raw.y / y_cmf_sum,
        light_xyz_raw.z / y_cmf_sum,
    )
    .to_linear_srgb()
    .map(|c| c.max(0.0));

    let albedo_8 = [
        Bands::from_spectrum(&white_spec).0,
        Bands::from_spectrum(&red_spec).0,
        Bands::from_spectrum(&green_spec).0,
        [CORNELL_LIGHT_REFLECTANCE; BANDS],
    ];
    let emit_8 = Bands::from_spectrum(&light_spec).0;
    let batches_8: Vec<TraceScene> = (0..BANDS)
        .step_by(3)
        .map(|base| build_spectral_batch_scene(&albedo_8, &emit_8, base))
        .collect();

    let mut emit_4nm = [0.0; CORNELL_SAMPLES];
    for (i, slot) in emit_4nm.iter_mut().enumerate() {
        let nm = CORNELL_START_NM + CORNELL_STEP_NM * i as f64;
        *slot = cornell_light_exitance(nm) * inv_pi;
    }
    let albedo_4nm = [
        CORNELL_WHITE_4NM,
        CORNELL_RED_4NM,
        CORNELL_GREEN_4NM,
        [CORNELL_LIGHT_REFLECTANCE; CORNELL_SAMPLES],
    ];
    let batches_4nm: Vec<TraceScene> = (0..CORNELL_SAMPLES)
        .step_by(3)
        .map(|base| build_spectral_batch_scene(&albedo_4nm, &emit_4nm, base))
        .collect();

    let shade_scene = build_cornell_scene();
    let shade_light_rgb = match shade_scene.lights.first() {
        Some(LightSource::Area { color, .. }) => color.map(f64::from),
        _ => emit_rgb,
    };
    let shade_spectral = TraceScene::from_scene(&shade_scene);

    let rgb_albedos = [
        d65_surface_linear_rgb(&white_spec).map(|c| c as f32),
        d65_surface_linear_rgb(&red_spec).map(|c| c as f32),
        d65_surface_linear_rgb(&green_spec).map(|c| c as f32),
        [CORNELL_LIGHT_REFLECTANCE as f32; 3],
    ];
    let linear_scene = build_cornell_channel_scene(rgb_albedos, emit_rgb.map(|c| c as f32));
    let linear_srgb = TraceScene::from_scene(&linear_scene);

    let mut hero = TraceScene::from_scene(&linear_scene);
    hero.spectral = SpectralMode::Hero;
    hero.light_spectra = vec![Some(light_spec)];
    let light_refl_spec = Spectrum::constant(CORNELL_LIGHT_REFLECTANCE);
    for (mat, quad) in hero.materials.iter_mut().zip(CORNELL_QUADS.iter()) {
        mat.measured = Some(alloc::boxed::Box::new(match quad.kind {
            CornellSurfaceKind::White => white_spec,
            CornellSurfaceKind::Red => red_spec,
            CornellSurfaceKind::Green => green_spec,
            CornellSurfaceKind::Light => light_refl_spec,
        }));
    }

    CornellTracePipelines {
        batches_8,
        batches_4nm,
        hero,
        shade_spectral,
        linear_srgb,
        emit_8,
        emit_4nm,
        emit_rgb,
        shade_light_rgb,
    }
}

/// Computes CIE 1931 4 nm CMF samples, luminance normalisers, and illuminant
/// white points for CIELAB adaptation across all pipelines.
fn compute_cornell_white_points(pipelines: &CornellTracePipelines) -> CornellWhitePoints {
    let mut cmf_4nm = [[0.0; 3]; CORNELL_SAMPLES];
    let mut light_xyz_4nm = [0.0; 3];
    let mut y_cmf_4nm = 0.0;
    for (i, (slot, &emit)) in cmf_4nm.iter_mut().zip(&pipelines.emit_4nm).enumerate() {
        let nm = CORNELL_START_NM + CORNELL_STEP_NM * i as f64;
        let bar = cmf_at(nm);
        *slot = bar;
        y_cmf_4nm += bar[1] * CORNELL_STEP_NM;
        for (dst, &b) in light_xyz_4nm.iter_mut().zip(&bar) {
            *dst += emit * b * CORNELL_STEP_NM;
        }
    }
    CornellWhitePoints {
        cmf_4nm,
        y_cmf_4nm,
        y_cmf_8band: Bands([1.0; BANDS]).xyz().y,
        light_wp_full: Xyz::new(light_xyz_4nm[0], light_xyz_4nm[1], light_xyz_4nm[2]).normalised(),
        light_wp_8: Bands(pipelines.emit_8).xyz().normalised(),
        light_wp_shade: Xyz::from_linear_srgb(pipelines.shade_light_rgb).normalised(),
        light_wp_rgb: Xyz::from_linear_srgb(pipelines.emit_rgb).normalised(),
    }
}

/// Traces `n_samples` paths along `ray` through one `TraceScene` via
/// `simbiguity_render::pathtrace::trace_radiance` and returns the sum across
/// samples.
fn trace_batch_sum(scene: &TraceScene, ray: Ray, n_samples: usize, rng_seed: u64) -> [f64; 3] {
    let mut rng = Rng::new(rng_seed);
    let mut sum = [0.0; 3];
    for _ in 0..n_samples {
        let rad = trace_radiance(scene, ray, 12, &mut rng);
        sum[0] += rad[0];
        sum[1] += rad[1];
        sum[2] += rad[2];
    }
    sum
}

/// Samples a 3 × 3 probe grid inside one Cornell region pixel rectangle through
/// `simbiguity_render::pathtrace::trace_radiance` across all four pipelines
/// (using shared per-ray seeds for correlated low-variance comparison).
fn sample_cornell_region(
    pipelines: &CornellTracePipelines,
    wp: &CornellWhitePoints,
    pixel_rect: (u32, u32, u32, u32),
    n_samples: usize,
    region_seed: u64,
) -> RawRegionRadiances {
    let (x0, x1, y0, y1) = pixel_rect;
    let dx = f64::from(x1.saturating_sub(x0).max(1));
    let dy = f64::from(y1.saturating_sub(y0).max(1));

    let mut sum_8 = [0.0; BANDS];
    let mut sum_4nm = [0.0; CORNELL_SAMPLES];
    let mut sum_hero = [0.0; 3];
    let mut sum_shade = [0.0; 3];
    let mut sum_rgb = [0.0; 3];
    let mut ray_count = 0usize;

    for gy in 0..3 {
        let py = f64::from(y0) + dy * (gy as f64 + 0.5) / 3.0;
        for gx in 0..3 {
            let px = f64::from(x0) + dx * (gx as f64 + 0.5) / 3.0;
            let ray = cornell_camera_ray(px, py);
            let ray_seed =
                region_seed.wrapping_add(((gy * 3 + gx) as u64).wrapping_mul(0x9E37_79B9));

            for (bi, ts) in pipelines.batches_8.iter().enumerate() {
                let s = trace_batch_sum(ts, ray, n_samples, ray_seed);
                let base = bi * 3;
                for k in 0..3 {
                    if base + k < BANDS {
                        sum_8[base + k] += s[k];
                    }
                }
            }
            for (bi, ts) in pipelines.batches_4nm.iter().enumerate() {
                let s = trace_batch_sum(ts, ray, n_samples, ray_seed);
                let base = bi * 3;
                for k in 0..3 {
                    if base + k < CORNELL_SAMPLES {
                        sum_4nm[base + k] += s[k];
                    }
                }
            }
            {
                let mut rng = Rng::new(ray_seed);
                let ray_idx = gy * 3 + gx;
                let fract = |v: f64| v - float::floor(v);
                let radical_inverse = |mut n: u32, base: u32| -> f64 {
                    let inv_b = 1.0 / f64::from(base);
                    let mut f = inv_b;
                    let mut r = 0.0;
                    while n > 0 {
                        r += f * f64::from(n % base);
                        n /= base;
                        f *= inv_b;
                    }
                    r
                };
                let mut base_rng = Rng::new(ray_seed ^ 0xA24B_AED4_963E_E407);
                let ob0_u = base_rng.next_f64();
                let ob0_v = base_rng.next_f64();
                let ob0_l = base_rng.next_f64();
                let ob1_u = base_rng.next_f64();
                let ob1_v = base_rng.next_f64();
                let ob1_l = base_rng.next_f64();
                let ow = base_rng.next_f64();
                for si in 0..n_samples {
                    let s = (si as u32) + 1;
                    let qmc = BounceQmc {
                        bounce0: (
                            (
                                fract(ob0_u + radical_inverse(s, 2)),
                                fract(ob0_v + radical_inverse(s, 3)),
                            ),
                            fract(ob0_l + radical_inverse(s, 5)),
                        ),
                        bounce1: (
                            (
                                fract(ob1_u + radical_inverse(s, 7)),
                                fract(ob1_v + radical_inverse(s, 11)),
                            ),
                            fract(ob1_l + radical_inverse(s, 13)),
                        ),
                    };
                    // Cranley-Patterson shifted Halton base 17 for hero wavelength
                    // so bounce directions and wavelengths are mutually stratified.
                    let wave_u = fract(ow + (ray_idx as f64 + 0.5) / 9.0 + radical_inverse(s, 17));
                    let rad = trace_radiance_qmc(&pipelines.hero, ray, 12, wave_u, qmc, &mut rng);
                    sum_hero[0] += rad[0];
                    sum_hero[1] += rad[1];
                    sum_hero[2] += rad[2];
                }
            }
            let s_shade = trace_batch_sum(&pipelines.shade_spectral, ray, n_samples, ray_seed);
            let s_rgb = trace_batch_sum(&pipelines.linear_srgb, ray, n_samples, ray_seed);
            for c in 0..3 {
                sum_shade[c] += s_shade[c];
                sum_rgb[c] += s_rgb[c];
            }
            ray_count += n_samples;
        }
    }

    let inv = 1.0 / (ray_count.max(1) as f64);
    let xyz8_raw = Bands(sum_8.map(|v| v * inv)).xyz();
    let xyz_8 = Xyz::new(
        xyz8_raw.x / wp.y_cmf_8band,
        xyz8_raw.y / wp.y_cmf_8band,
        xyz8_raw.z / wp.y_cmf_8band,
    );

    let mut xyz_f = [0.0; 3];
    for (&tot, &bar) in sum_4nm.iter().zip(&wp.cmf_4nm) {
        let l_w = tot * inv;
        for (dst, &b) in xyz_f.iter_mut().zip(&bar) {
            *dst += l_w * b * CORNELL_STEP_NM;
        }
    }
    let xyz_full = Xyz::new(
        xyz_f[0] / wp.y_cmf_4nm,
        xyz_f[1] / wp.y_cmf_4nm,
        xyz_f[2] / wp.y_cmf_4nm,
    );

    RawRegionRadiances {
        xyz_8,
        xyz_full,
        rgb_hero: sum_hero.map(|v| v * inv),
        rgb_shade: sum_shade.map(|v| v * inv),
        rgb_linear: sum_rgb.map(|v| v * inv),
    }
}

/// Converts raw per-region radiances into normalised CIELAB coordinates and
/// ΔE₀₀ / relative luminance errors against BOTH full 4 nm measured-spectrum
/// transport and Cornell PCG's published `box.rgbe`.
fn score_cornell_regions(
    raw: &[RawRegionRadiances],
    wp: &CornellWhitePoints,
) -> Vec<CornellRegionResult> {
    // Normalise CIELAB luminance to the brightest white surface (`back_wall_center`,
    // index 2 after skipping light_center) at its measured reflectance (~0.73).
    let back_idx = 2usize;
    let back_white_y_reflectance = sample_cornell_4nm(&CORNELL_WHITE_4NM, 555.0);
    let y_scale_full = raw[back_idx].xyz_full.y / back_white_y_reflectance;
    let y_scale_8 = raw[back_idx].xyz_8.y / back_white_y_reflectance;
    let y_scale_hero = Xyz::from_linear_srgb(raw[back_idx].rgb_hero).y / back_white_y_reflectance;
    let y_scale_shade = Xyz::from_linear_srgb(raw[back_idx].rgb_shade).y / back_white_y_reflectance;
    let y_scale_rgb = Xyz::from_linear_srgb(raw[back_idx].rgb_linear).y / back_white_y_reflectance;
    let rgbe_back_y = Xyz::from_linear_srgb(CORNELL_RGBE_REGIONS[1 + back_idx].rgbe_mean).y;
    let rgbe_wp = Xyz::from_linear_srgb(CORNELL_RGBE_REGIONS[0].rgbe_mean).normalised();
    let rgbe_y_scale = rgbe_back_y / back_white_y_reflectance;

    let mut regions = Vec::with_capacity(raw.len());
    for (i, item) in raw.iter().enumerate() {
        let reg = &CORNELL_RGBE_REGIONS[1 + i];
        let xyz8 = item.xyz_8;
        let xyzf = item.xyz_full;
        let rgb8 = xyz8.to_linear_srgb().map(|c| c.max(0.0));
        let rgbf = xyzf.to_linear_srgb().map(|c| c.max(0.0));

        let lab_8 = xyz_to_lab_scaled(xyz8, y_scale_8, wp.light_wp_8);
        let lab_f = xyz_to_lab_scaled(xyzf, y_scale_full, wp.light_wp_full);
        let lab_hero = linear_rgb_to_lab(item.rgb_hero, y_scale_hero, wp.light_wp_full);
        let lab_shade = linear_rgb_to_lab(item.rgb_shade, y_scale_shade, wp.light_wp_shade);
        let lab_rgb = linear_rgb_to_lab(item.rgb_linear, y_scale_rgb, wp.light_wp_rgb);
        let lab_rgbe = linear_rgb_to_lab(reg.rgbe_mean, rgbe_y_scale, rgbe_wp);

        let de_8 = delta_e_2000(lab_f, lab_8);
        let de_hero = delta_e_2000(lab_f, lab_hero);
        let de_shade = delta_e_2000(lab_f, lab_shade);
        let de_rgb = delta_e_2000(lab_f, lab_rgb);
        let de_rgbe = delta_e_2000(lab_rgbe, lab_8);

        let rad_err_8 = if xyzf.y > 0.0 {
            float::abs(xyz8.y - xyzf.y) / xyzf.y
        } else {
            0.0
        };
        let norm_8 = if raw[back_idx].xyz_8.y > 0.0 {
            xyz8.y / raw[back_idx].xyz_8.y
        } else {
            0.0
        };
        let norm_rgbe = if rgbe_back_y > 0.0 {
            Xyz::from_linear_srgb(reg.rgbe_mean).y / rgbe_back_y
        } else {
            0.0
        };
        let rad_err_rgbe = if norm_rgbe > 0.0 {
            float::abs(norm_8 - norm_rgbe) / norm_rgbe
        } else {
            0.0
        };

        regions.push(CornellRegionResult {
            name: reg.name,
            spectral_8band_rgb: rgb8,
            shade_spectral_rgb: item.rgb_shade,
            spectral_full_rgb: rgbf,
            hero_rgb: item.rgb_hero,
            linear_srgb_rgb: item.rgb_linear,
            published_rgbe: reg.rgbe_mean,
            delta_e_8band_vs_full: de_8,
            delta_e_hero_vs_full: de_hero,
            delta_e_shade_vs_full: de_shade,
            delta_e_rgb_vs_full: de_rgb,
            delta_e_8band_vs_rgbe: de_rgbe,
            radiance_rel_err_8band: rad_err_8,
            radiance_rel_err_vs_rgbe: rad_err_rgbe,
            lab_8band: lab_8,
            lab_full: lab_f,
            lab_rgbe,
        });
    }

    regions
}

/// Computes `(mean, max)` of a scalar projection over a slice (or `(0.0, 0.0)`
/// when empty).
fn mean_and_max<T>(items: &[T], mut value: impl FnMut(&T) -> f64) -> (f64, f64) {
    if items.is_empty() {
        return (0.0, 0.0);
    }
    let mut sum = 0.0;
    let mut max_v = 0.0_f64;
    for item in items {
        let v = value(item);
        sum += v;
        if v > max_v {
            max_v = v;
        }
    }
    (sum / items.len() as f64, max_v)
}

/// Quantifies chromatic colour bleeding on the white back wall, ceiling, and
/// floor zones adjacent to the red and green walls, alongside full 4 nm and
/// published `box.rgbe` references.
fn compute_cornell_color_bleed(regions: &[CornellRegionResult]) -> CornellColorBleed {
    let chromatic_shift = |center: Lab, edge: Lab| -> f64 {
        delta_e_2000(center, Lab::new(center.l, edge.a, edge.b))
    };

    CornellColorBleed {
        back_wall_red_delta_e: chromatic_shift(regions[2].lab_8band, regions[5].lab_8band),
        back_wall_green_delta_e: chromatic_shift(regions[2].lab_8band, regions[6].lab_8band),
        back_wall_red_da: regions[5].lab_8band.a - regions[2].lab_8band.a,
        back_wall_green_da: regions[6].lab_8band.a - regions[2].lab_8band.a,
        full_back_wall_red_da: regions[5].lab_full.a - regions[2].lab_full.a,
        full_back_wall_green_da: regions[6].lab_full.a - regions[2].lab_full.a,
        rgbe_back_wall_red_da: regions[5].lab_rgbe.a - regions[2].lab_rgbe.a,
        rgbe_back_wall_green_da: regions[6].lab_rgbe.a - regions[2].lab_rgbe.a,
        ceiling_red_da: regions[7].lab_8band.a - regions[3].lab_8band.a,
        ceiling_green_da: regions[8].lab_8band.a - regions[3].lab_8band.a,
        floor_red_da: regions[9].lab_8band.a - regions[4].lab_8band.a,
        floor_green_da: regions[10].lab_8band.a - regions[4].lab_8band.a,
    }
}

/// Evaluates `simbiguity_render`'s path tracer (`trace_radiance` on
/// `TraceScene::from_scene`) and `Scene::shade_spectral()` on the published
/// Cornell box dataset (`data.html` / `box.mdla` / `box.rgbe`).
///
/// Traces four correlated pipelines through `trace_radiance`:
/// - **8-band spectral**: 3 channel-batched `TraceScene`s covering all 8 bands
///   of `simbiguity_colour::Bands`, converted via `Bands::xyz()`.
/// - **`Scene::shade_spectral()`**: [`build_cornell_scene`] shaded via
///   `simbiguity_render`'s spectral API.
/// - **Full 4 nm spectral**: 26 channel-batched `TraceScene`s covering all 76
///   measured Cornell wavelengths (`400..=700 nm`, 4 nm step).
/// - **Plain linear-sRGB**: D65 linear-sRGB albedos multiplied by the light's
///   linear-sRGB emission.
///
/// Reports CIEDE2000 (ΔE₀₀) and relative luminance error against BOTH full 4 nm
/// `data.html` transport and Cornell PCG's published `box.rgbe` across all 11
/// lit regions (including red and green walls), plus colour bleeding on white
/// surfaces.
pub fn evaluate_cornell_box(samples_per_ray: usize, seed: u64) -> CornellBoxReport {
    let pipelines = build_cornell_pipelines();
    let wp = compute_cornell_white_points(&pipelines);
    let n_samples = samples_per_ray.max(1);

    let mut raw = Vec::with_capacity(CORNELL_RGBE_REGIONS.len() - 1);
    for (r_idx, region) in CORNELL_RGBE_REGIONS.iter().enumerate().skip(1) {
        let region_seed = seed.wrapping_add((r_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        raw.push(sample_cornell_region(
            &pipelines,
            &wp,
            region.pixel_rect,
            n_samples,
            region_seed,
        ));
    }

    let regions = score_cornell_regions(&raw, &wp);

    let primary = &regions[0..5];
    let primary_white = &regions[2..5];
    let (walls_mean_delta_e, walls_max_delta_e) =
        mean_and_max(primary, |r| r.delta_e_8band_vs_full);
    let (walls_shade_spectral_mean_delta_e, walls_shade_spectral_max_delta_e) =
        mean_and_max(primary, |r| r.delta_e_shade_vs_full);
    let (all_mean_delta_e, all_max_delta_e) = mean_and_max(&regions, |r| r.delta_e_8band_vs_full);
    let (walls_linear_srgb_mean_delta_e, walls_linear_srgb_max_delta_e) =
        mean_and_max(primary, |r| r.delta_e_rgb_vs_full);
    let (walls_hero_mean_delta_e_vs_4nm, _) = mean_and_max(primary, |r| r.delta_e_hero_vs_full);
    let walls_rgb_mean_delta_e_vs_4nm = walls_linear_srgb_mean_delta_e;
    let (walls_mean_delta_e_vs_rgbe, walls_max_delta_e_vs_rgbe) =
        mean_and_max(primary, |r| r.delta_e_8band_vs_rgbe);
    let (white_surfaces_mean_delta_e_vs_rgbe, white_surfaces_max_delta_e_vs_rgbe) =
        mean_and_max(primary_white, |r| r.delta_e_8band_vs_rgbe);
    let (walls_mean_radiance_rel_err, walls_max_radiance_rel_err) =
        mean_and_max(primary, |r| r.radiance_rel_err_8band);
    let (white_surfaces_rgbe_rel_err, _) =
        mean_and_max(primary_white, |r| r.radiance_rel_err_vs_rgbe);
    let color_bleed = compute_cornell_color_bleed(&regions);

    CornellBoxReport {
        samples_per_ray: n_samples,
        regions,
        walls_mean_delta_e,
        walls_max_delta_e,
        walls_shade_spectral_mean_delta_e,
        walls_shade_spectral_max_delta_e,
        all_mean_delta_e,
        all_max_delta_e,
        walls_linear_srgb_mean_delta_e,
        walls_linear_srgb_max_delta_e,
        walls_hero_mean_delta_e_vs_4nm,
        walls_rgb_mean_delta_e_vs_4nm,
        walls_mean_delta_e_vs_rgbe,
        walls_max_delta_e_vs_rgbe,
        white_surfaces_mean_delta_e_vs_rgbe,
        white_surfaces_max_delta_e_vs_rgbe,
        walls_mean_radiance_rel_err,
        walls_max_radiance_rel_err,
        white_surfaces_rgbe_rel_err,
        color_bleed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::pathtrace::MAX_DISTANCE;

    /// `cornell_camera_ray` produces unit rays pointing down `+Z` at the frame
    /// centre, with screen-left aimed at the `+X` red wall and screen-right
    /// aimed at the `x = 0` green wall.
    #[test]
    fn cornell_camera_ray_hits_expected_walls() {
        let center = cornell_camera_ray(256.0, 256.0);
        assert!((center.dir.length() - 1.0).abs() <= 1e-12);
        assert!((center.dir.z - 1.0).abs() <= 1e-12);
        assert!(center.dir.x.abs() <= 1e-12);
        assert!(center.dir.y.abs() <= 1e-12);

        let left = cornell_camera_ray(60.0, 230.0);
        let right = cornell_camera_ray(455.0, 230.0);
        assert!(left.dir.x > 0.0, "screen-left must look toward +X red wall");
        assert!(
            right.dir.x < 0.0,
            "screen-right must look toward x=0 green wall"
        );

        let scene = TraceScene::from_scene(&build_cornell_scene());
        let hit_left = scene.intersect(&left, MAX_DISTANCE).expect("hit red wall");
        let hit_right = scene
            .intersect(&right, MAX_DISTANCE)
            .expect("hit green wall");
        // Left red wall is quad index 8; right green wall is quad index 7.
        assert_eq!(hit_left.material, 8, "left wall must hit left_wall_red");
        assert_eq!(
            hit_right.material, 7,
            "right wall must hit right_wall_green"
        );
    }

    /// `build_cornell_scene` populates all 19 published quads, configures the
    /// rectangular ceiling area luminaire, and attaches spectral reflectances
    /// and light spectrum via `Scene::shade_spectral()`.
    #[test]
    fn build_cornell_scene_populates_all_quads_and_spectra() {
        let scene = build_cornell_scene();
        assert_eq!(scene.nodes.len(), CORNELL_QUADS.len());
        assert_eq!(scene.meshes.len(), CORNELL_QUADS.len());
        assert_eq!(scene.lights.len(), 1);
        assert_eq!(scene.spectral.lights.len(), 1);
        assert_eq!(
            scene.spectral.surfaces.len(),
            CORNELL_QUADS.len(),
            "all 19 quads must carry surface reflectance spectra"
        );
    }

    /// `cmf_at` clamps outside `380..=780 nm` (and on NaN), reproduces exact
    /// 5 nm nodes, and linearly interpolates between adjacent nodes.
    #[test]
    fn cmf_at_interpolates_and_clamps_edges() {
        assert_eq!(cmf_at(300.0), colour_matching(0));
        assert_eq!(cmf_at(f64::NAN), colour_matching(0));
        assert_eq!(cmf_at(900.0), colour_matching(SAMPLES - 1));
        assert_eq!(cmf_at(555.0), colour_matching(35));

        let mid = cmf_at(552.5);
        let a = colour_matching(34);
        let b = colour_matching(35);
        for c in 0..3 {
            let expected = 0.5 * (a[c] + b[c]);
            assert!((mid[c] - expected).abs() <= 1e-12);
        }
    }

    /// `mean_and_max` handles empty slices, single elements, and typical series.
    #[test]
    fn mean_and_max_handles_empty_and_typical_slices() {
        assert_eq!(mean_and_max::<f64>(&[], |&v| v), (0.0, 0.0));
        assert_eq!(mean_and_max(&[3.5], |&v| v), (3.5, 3.5));
        let (m, mx) = mean_and_max(&[1.0, 2.0, 6.0], |&v| v);
        assert!((m - 3.0).abs() <= 1e-12);
        assert!((mx - 6.0).abs() <= 1e-12);
    }

    /// Required acceptance test: `simbiguity_render::pathtrace::trace_radiance`
    /// and `Scene::shade_spectral()` on the published Cornell box match both
    /// full 4 nm `data.html` transport and published `box.rgbe` (white surfaces
    /// and colour bleeding), within the committed `cornell-box deltaE` floor,
    /// and 8-band spectral outperforms plain linear sRGB on primary walls.
    #[test]
    fn cornell_box_matches_measurement() {
        let report = evaluate_cornell_box(64, 1);
        assert_eq!(report.regions.len(), CORNELL_RGBE_REGIONS.len() - 1);
        assert!(
            report.walls_mean_delta_e <= 2.80,
            "Cornell primary walls mean ΔE00 {:.3} exceeds 2.80 bound (256 spp floor: 2.50)",
            report.walls_mean_delta_e
        );
        assert!(
            report.walls_shade_spectral_mean_delta_e <= 2.80,
            "Cornell Scene::shade_spectral primary walls mean ΔE00 {:.3} exceeds 2.80 bound",
            report.walls_shade_spectral_mean_delta_e
        );
        assert!(
            report.walls_max_delta_e <= 3.60,
            "Cornell primary walls max ΔE00 {:.3} exceeds 3.60 bound",
            report.walls_max_delta_e
        );
        assert!(
            report.walls_mean_radiance_rel_err <= 0.05,
            "Cornell primary walls mean radiance rel err {:.4} exceeds 5%",
            report.walls_mean_radiance_rel_err
        );
        assert!(
            report.walls_max_delta_e < report.walls_linear_srgb_max_delta_e,
            "8-band spectral max ({:.3}) should beat plain linear sRGB max ({:.3}) on Cornell walls",
            report.walls_max_delta_e,
            report.walls_linear_srgb_max_delta_e
        );
        // Every region (including red & green walls) reports finite ΔE00 vs published box.rgbe.
        assert!(report
            .regions
            .iter()
            .all(|r| r.delta_e_8band_vs_rgbe.is_finite() && r.delta_e_8band_vs_rgbe >= 0.0));
        assert!(
            report.walls_mean_delta_e_vs_rgbe <= 9.0,
            "Cornell all 5 primary walls mean ΔE00 vs published box.rgbe {:.3} exceeds 9.0 bound (256 spp floor: 8.50)",
            report.walls_mean_delta_e_vs_rgbe
        );
        assert!(
            report.white_surfaces_mean_delta_e_vs_rgbe <= 6.5,
            "Cornell white surfaces mean ΔE00 vs published box.rgbe {:.3} exceeds 6.5 bound",
            report.white_surfaces_mean_delta_e_vs_rgbe
        );
        // Colour bleeding on white back wall next to red (+a*) and green (-a*) walls.
        assert!(
            report.color_bleed.back_wall_red_delta_e > 4.0
                && report.color_bleed.back_wall_red_da > 3.5,
            "expected measurable red colour bleed on back wall, got ΔE={:.2}, Δa*={:+.2}",
            report.color_bleed.back_wall_red_delta_e,
            report.color_bleed.back_wall_red_da
        );
        assert!(
            report.color_bleed.back_wall_green_delta_e > 4.0
                && report.color_bleed.back_wall_green_da < -3.0,
            "expected measurable green colour bleed on back wall, got ΔE={:.2}, Δa*={:+.2}",
            report.color_bleed.back_wall_green_delta_e,
            report.color_bleed.back_wall_green_da
        );
    }

    /// Acceptance test (`hero_cornell_walls_delta_e_vs_4nm <= 1.5`): single-pass
    /// Hero-wavelength path tracing with measured Cornell spectra matches the
    /// 76-wavelength 4 nm transport within mean ΔE00 `<= 1.5` at 64 spp.
    #[test]
    fn hero_cornell_walls_delta_e_vs_4nm() {
        let report = evaluate_cornell_box(64, 1);
        assert!(
            report.walls_hero_mean_delta_e_vs_4nm <= 1.5,
            "Hero Cornell walls mean ΔE00 vs 4 nm = {:.3} > 1.5",
            report.walls_hero_mean_delta_e_vs_4nm
        );
    }

    /// Acceptance test (`hero_beats_rgb_on_cornell == 1`): Hero-wavelength path
    /// tracing lands strictly closer to 76-wavelength 4 nm Cornell transport
    /// than plain linear-sRGB path tracing on the primary walls.
    #[test]
    fn hero_beats_rgb_on_cornell() {
        let report = evaluate_cornell_box(64, 1);
        assert!(
            report.walls_hero_mean_delta_e_vs_4nm < report.walls_rgb_mean_delta_e_vs_4nm,
            "Hero mean ΔE00 ({:.3}) must beat RGB mean ΔE00 ({:.3}) vs 4 nm Cornell transport",
            report.walls_hero_mean_delta_e_vs_4nm,
            report.walls_rgb_mean_delta_e_vs_4nm
        );
    }
}
