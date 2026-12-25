//! Investigation tooling for the WebGPU compute path-tracer prototype.
//!
//! Exports the exact `TraceScene` geometry, 8-bin SAH BVH, materials, lights,
//! LUTs, and camera of any canonical demo (default: `flagship-room`) into a
//! compact 16-byte-aligned binary blob (`scene.bin`) plus `meta.json` consumed
//! directly by the plain-JS WebGPU prototype (`scripts/webgpu-prototype/`),
//! evaluates exact FLIP error against CPU [`PhotoRenderer`] via
//! `simbiguity_reference::flip`, and collects quantitative CPU throughput, BVH
//! traversal, Monte Carlo convergence, and dynamic-GI probe measurements.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use simbiguity_geometry::{Aabb, Ray};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_reference::{
    colorize_heatmap, flip, render_live, render_reference_trace_with_seed,
    render_reference_with_seed, RgbImage,
};
use simbiguity_render::brdf::exposure;
use simbiguity_render::camera::Camera;
use simbiguity_render::probes::{GiScene, ProbeGrid, ProbeSettings, Probes, EPSILON};
use simbiguity_render::scene::Scene;
use simbiguity_render::trace::{PhotoRenderer, SpectralMode, TraceScene};
use simbiguity_render_wasm::flagship::FlagshipView;
use simbiguity_render_wasm::flagship_scene::{FlagshipPreset, FlagshipViewMode, DEFAULT_SEED};
use simbiguity_render_wasm::materials::{MaterialsView, PRESET_PRISM, PRESET_SPECTROSCOPE};

use crate::realism_demos::{build_demo, DemoCamera};
use crate::webgpu_bvh::{build_gpu_bvh, measure_bvh_ray_stats, GpuBvhNode};
use crate::webgpu_pack::{pack_trace_scene, SceneExportStats};

/// Camera basis derived for exporting or ray-tracing a fixed resolution viewport.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CameraFrame {
    pub eye: Vec3,
    pub inv_vp: Mat4,
    pub fallback_dir: Vec3,
}

/// Computes `eye`, `inv_vp`, and central fallback ray direction for `camera`.
pub(crate) fn compute_camera_frame(camera: &DemoCamera, width: u32, height: u32) -> CameraFrame {
    let aspect = f64::from(width) / f64::from(height.max(1));
    let eye = camera.eye();
    let inv_vp = camera
        .view_projection(aspect)
        .inverse()
        .unwrap_or(Mat4::IDENTITY);
    let near = inv_vp.transform_point(Vec3::new(0.0, 0.0, -1.0));
    let far = inv_vp.transform_point(Vec3::new(0.0, 0.0, 1.0));
    let fallback_dir = (far - near).normalize().unwrap_or(-Vec3::Z);
    CameraFrame {
        eye,
        inv_vp,
        fallback_dir,
    }
}

/// Parses CLI options for `webgpu-prototype export-scene`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExportArgs {
    pub demo: String,
    pub preset: String,
    pub width: u32,
    pub height: u32,
    pub out_dir: PathBuf,
}

impl ExportArgs {
    pub(crate) fn parse(args: &[String]) -> Result<Self, String> {
        let mut out = Self {
            demo: "flagship-room".to_string(),
            preset: "noon".to_string(),
            width: 128,
            height: 80,
            out_dir: PathBuf::from(".codeyam/tmp/webgpu-scene"),
        };
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--demo" => {
                    i += 1;
                    out.demo = args.get(i).ok_or("--demo needs a value")?.clone();
                }
                "--preset" => {
                    i += 1;
                    out.preset = args.get(i).ok_or("--preset needs a value")?.clone();
                }
                "--width" => {
                    i += 1;
                    out.width = args
                        .get(i)
                        .ok_or("--width needs a value")?
                        .parse()
                        .map_err(|_| "invalid --width")?;
                }
                "--height" => {
                    i += 1;
                    out.height = args
                        .get(i)
                        .ok_or("--height needs a value")?
                        .parse()
                        .map_err(|_| "invalid --height")?;
                }
                "--out" => {
                    i += 1;
                    out.out_dir = PathBuf::from(args.get(i).ok_or("--out needs a path")?);
                }
                other => return Err(format!("unknown arg `{other}`")),
            }
            i += 1;
        }
        Ok(out)
    }
}

/// Parses CLI options for `webgpu-prototype compare-flip`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CompareArgs {
    pub demo: String,
    pub preset: String,
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub seed: u64,
    pub spectral: SpectralMode,
    pub gpu_path: PathBuf,
    pub out_dir: Option<PathBuf>,
}

impl CompareArgs {
    pub(crate) fn parse(args: &[String]) -> Result<Self, String> {
        let mut demo = "flagship-room".to_string();
        let mut preset = "noon".to_string();
        let mut width = 128u32;
        let mut height = 80u32;
        let mut samples = 64u32;
        let mut seed = 0u64;
        let mut spectral = SpectralMode::Rgb;
        let mut gpu_path: Option<PathBuf> = None;
        let mut out_dir: Option<PathBuf> = None;

        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--demo" => {
                    i += 1;
                    demo = args.get(i).ok_or("--demo needs a value")?.clone();
                }
                "--preset" => {
                    i += 1;
                    preset = args.get(i).ok_or("--preset needs a value")?.clone();
                }
                "--width" => {
                    i += 1;
                    width = args
                        .get(i)
                        .ok_or("--width needs a value")?
                        .parse()
                        .map_err(|_| "invalid --width")?;
                }
                "--height" => {
                    i += 1;
                    height = args
                        .get(i)
                        .ok_or("--height needs a value")?
                        .parse()
                        .map_err(|_| "invalid --height")?;
                }
                "--samples" => {
                    i += 1;
                    samples = args
                        .get(i)
                        .ok_or("--samples needs a value")?
                        .parse()
                        .map_err(|_| "invalid --samples")?;
                }
                "--seed" => {
                    i += 1;
                    seed = args
                        .get(i)
                        .ok_or("--seed needs a value")?
                        .parse()
                        .map_err(|_| "invalid --seed")?;
                }
                "--spectral" => {
                    i += 1;
                    spectral = match args.get(i).ok_or("--spectral needs a value")?.as_str() {
                        "hero" => SpectralMode::Hero,
                        "rgb" => SpectralMode::Rgb,
                        other => return Err(format!("unknown --spectral `{other}`")),
                    };
                }
                "--gpu" => {
                    i += 1;
                    gpu_path = Some(PathBuf::from(args.get(i).ok_or("--gpu needs a path")?));
                }
                "--out-dir" => {
                    i += 1;
                    out_dir = Some(PathBuf::from(args.get(i).ok_or("--out-dir needs a path")?));
                }
                other => return Err(format!("unknown arg `{other}`")),
            }
            i += 1;
        }

        let gpu_path = gpu_path.ok_or("--gpu <rgba8-file> is required")?;
        Ok(Self {
            demo,
            preset,
            width,
            height,
            samples,
            seed,
            spectral,
            gpu_path,
            out_dir,
        })
    }
}

/// Parses CLI options for `webgpu-prototype measure-report`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MeasureArgs {
    pub width: u32,
    pub height: u32,
    pub gi_only: bool,
}

impl MeasureArgs {
    pub(crate) fn parse(args: &[String]) -> Result<Self, String> {
        let mut width = 128u32;
        let mut height = 80u32;
        let mut gi_only = false;
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--width" => {
                    i += 1;
                    width = args
                        .get(i)
                        .ok_or("--width needs a value")?
                        .parse()
                        .map_err(|_| "invalid --width")?;
                }
                "--height" => {
                    i += 1;
                    height = args
                        .get(i)
                        .ok_or("--height needs a value")?
                        .parse()
                        .map_err(|_| "invalid --height")?;
                }
                "--gi-only" => {
                    gi_only = true;
                }
                other => return Err(format!("unknown arg `{other}`")),
            }
            i += 1;
        }
        Ok(Self {
            width,
            height,
            gi_only,
        })
    }
}

/// Builds a canonical demo scene and camera, supporting `flagship-room` lighting presets.
pub(crate) fn build_demo_with_preset(
    slug: &str,
    preset: Option<&str>,
) -> Result<(Scene, DemoCamera), String> {
    if slug == "flagship-room" {
        let p = match preset.unwrap_or("noon") {
            "noon" => FlagshipPreset::Noon,
            "golden" | "golden-hour" => FlagshipPreset::GoldenHour,
            "lamplight" => FlagshipPreset::Lamplight,
            "moonlight" => FlagshipPreset::Moonlight,
            other => return Err(format!("unknown flagship preset `{other}`")),
        };
        let v = FlagshipView::new(p, FlagshipViewMode::Room, DEFAULT_SEED);
        return Ok((v.room.scene, DemoCamera::FirstPerson(v.camera)));
    }
    if slug == "materials" {
        if let Some(p) = preset {
            let mut v = MaterialsView::new(1.0, 1);
            match p {
                "prism" => {
                    v.set_preset(PRESET_PRISM);
                    return Ok((v.scene, DemoCamera::Orbit(v.camera)));
                }
                "spectroscope" => {
                    v.set_preset(PRESET_SPECTROSCOPE);
                    return Ok((v.scene, DemoCamera::Orbit(v.camera)));
                }
                _ => {}
            }
        }
    }
    let d = build_demo(slug).ok_or_else(|| format!("unknown demo `{slug}`"))?;
    Ok((d.scene, d.camera))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn format_meta_json(
    demo: &str,
    preset: &str,
    width: u32,
    height: u32,
    frame: CameraFrame,
    trace: &TraceScene,
    stats: &SceneExportStats,
) -> String {
    let m: Vec<String> = frame.inv_vp.m.iter().map(|v| format!("{v:.9}")).collect();
    let exp = exposure(trace.ev100);
    format!(
        "{{\n  \"demo\": \"{demo}\",\n  \"preset\": \"{preset}\",\n  \"width\": {width},\n  \"height\": {height},\n  \"eye\": [{:.9}, {:.9}, {:.9}],\n  \"fallbackDir\": [{:.9}, {:.9}, {:.9}],\n  \"invVp\": [{}],\n  \"ev100\": {:.9},\n  \"exposureScale\": {:.9},\n  \"sky\": [{:.9}, {:.9}, {:.9}],\n  \"triCount\": {},\n  \"bvhNodeCount\": {},\n  \"bvhMaxDepth\": {},\n  \"matCount\": {},\n  \"lightCount\": {},\n  \"areaLightCount\": {},\n  \"fresnelLutCount\": {},\n  \"iesProfileCount\": {},\n  \"totalBytes\": {},\n  \"bsdfCounts\": {{\n    \"lambert\": {}, \"ggx\": {}, \"dielectric\": {}, \"clearcoat\": {}, \"sheen\": {}, \"anisoGgx\": {}, \"layered\": {}, \"spectral\": {}, \"subsurface\": {}\n  }}\n}}\n",
        frame.eye.x, frame.eye.y, frame.eye.z,
        frame.fallback_dir.x, frame.fallback_dir.y, frame.fallback_dir.z,
        m.join(", "),
        trace.ev100,
        exp,
        trace.sky[0], trace.sky[1], trace.sky[2],
        stats.tri_count,
        stats.bvh_node_count,
        stats.bvh_max_depth,
        stats.mat_count,
        stats.light_count,
        stats.area_light_count,
        stats.fresnel_lut_count,
        stats.ies_profile_count,
        stats.total_bytes,
        stats.bsdf_counts[0],
        stats.bsdf_counts[1],
        stats.bsdf_counts[2],
        stats.bsdf_counts[3],
        stats.bsdf_counts[4],
        stats.bsdf_counts[5],
        stats.bsdf_counts[6],
        stats.bsdf_counts[7],
        stats.bsdf_counts[8],
    )
}

/// Computes the mean RGB channel values across an `RgbImage`.
pub(crate) fn mean_srgb(img: &RgbImage) -> [f64; 3] {
    let n = img.pixels.len().max(1) as f64;
    let mut sum = [0.0; 3];
    for p in &img.pixels {
        sum[0] += p[0];
        sum[1] += p[1];
        sum[2] += p[2];
    }
    [sum[0] / n, sum[1] / n, sum[2] / n]
}

fn write_comparison_images(
    dir: &Path,
    gpu_img: &RgbImage,
    cpu_ref: &RgbImage,
    heatmap_vals: &[f64],
    width: u32,
    height: u32,
) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    let hm = colorize_heatmap(heatmap_vals, width, height);
    fs::write(dir.join("gpu.png"), gpu_img.encode_png()).map_err(|e| e.to_string())?;
    fs::write(dir.join("cpu-ref.png"), cpu_ref.encode_png()).map_err(|e| e.to_string())?;
    fs::write(dir.join("flip.png"), hm.encode_png()).map_err(|e| e.to_string())?;
    Ok(())
}

fn export_scene_cmd(args: &[String]) -> Result<(), String> {
    let opts = ExportArgs::parse(args)?;
    let (scene, camera) = build_demo_with_preset(&opts.demo, Some(&opts.preset))?;
    let trace = TraceScene::from_scene(&scene);
    let frame = compute_camera_frame(&camera, opts.width, opts.height);

    let (bin, stats) = pack_trace_scene(&scene, &trace);
    fs::create_dir_all(&opts.out_dir)
        .map_err(|e| format!("mkdir {}: {e}", opts.out_dir.display()))?;
    fs::write(opts.out_dir.join("scene.bin"), &bin).map_err(|e| format!("write scene.bin: {e}"))?;
    let meta = format_meta_json(
        &opts.demo,
        &opts.preset,
        opts.width,
        opts.height,
        frame,
        &trace,
        &stats,
    );
    fs::write(opts.out_dir.join("meta.json"), &meta)
        .map_err(|e| format!("write meta.json: {e}"))?;
    println!("{meta}");
    Ok(())
}

fn compare_flip_cmd(args: &[String]) -> Result<(), String> {
    let opts = CompareArgs::parse(args)?;
    let gpu_rgba = fs::read(&opts.gpu_path)
        .map_err(|e| format!("reading {}: {e}", opts.gpu_path.display()))?;
    let expected_len = (opts.width as usize) * (opts.height as usize) * 4;
    if gpu_rgba.len() != expected_len {
        return Err(format!(
            "expected {} RGBA8 bytes ({}x{}x4), got {}",
            expected_len,
            opts.width,
            opts.height,
            gpu_rgba.len()
        ));
    }
    let gpu_img = RgbImage::from_rgba8(opts.width, opts.height, &gpu_rgba);

    let (scene, camera) = build_demo_with_preset(&opts.demo, Some(&opts.preset))?;
    let t0 = Instant::now();
    let cpu_ref = if opts.spectral == SpectralMode::Hero {
        let mut trace = TraceScene::from_scene(&scene);
        trace.spectral = SpectralMode::Hero;
        render_reference_trace_with_seed(
            trace,
            &camera,
            opts.width,
            opts.height,
            opts.samples,
            opts.seed,
        )
    } else {
        render_reference_with_seed(
            &scene,
            &camera,
            opts.width,
            opts.height,
            opts.samples,
            opts.seed,
        )
    };
    let cpu_sec = t0.elapsed().as_secs_f64();

    let (flip_mean, heatmap_vals) = flip(&cpu_ref, &gpu_img);
    let flip_max = heatmap_vals.iter().copied().fold(0.0f64, f64::max);
    let gpu_rgb = mean_srgb(&gpu_img);
    let ref_rgb = mean_srgb(&cpu_ref);

    if let Some(dir) = opts.out_dir.as_deref() {
        write_comparison_images(
            dir,
            &gpu_img,
            &cpu_ref,
            &heatmap_vals,
            opts.width,
            opts.height,
        )?;
    }

    println!(
        "{{\n  \"demo\": \"{}\",\n  \"preset\": \"{}\",\n  \"width\": {},\n  \"height\": {},\n  \"cpuSamples\": {},\n  \"cpuSeed\": {},\n  \"cpuRenderSec\": {:.6},\n  \"flipMean\": {:.6},\n  \"flipMax\": {:.6},\n  \"gpuMeanSrgb\": [{:.6}, {:.6}, {:.6}],\n  \"refMeanSrgb\": [{:.6}, {:.6}, {:.6}]\n}}",
        opts.demo,
        opts.preset,
        opts.width,
        opts.height,
        opts.samples,
        opts.seed,
        cpu_sec,
        flip_mean,
        flip_max,
        gpu_rgb[0], gpu_rgb[1], gpu_rgb[2],
        ref_rgb[0], ref_rgb[1], ref_rgb[2],
    );
    Ok(())
}

fn print_scene_inventory(scene: &Scene, stats: &SceneExportStats, max_depth: usize) {
    println!("=== 1. Flagship Room TraceScene Inventory (Noon) ===");
    println!(
        "nodes={} meshes={} triangles={} bvh_nodes={} bvh_max_depth={} materials={} analytic_lights={} area_lights={} ies_profiles={} fresnel_luts={} scene_bin_bytes={} ({:.2} MiB)",
        scene.nodes.len(),
        scene.meshes.len(),
        stats.tri_count,
        stats.bvh_node_count,
        max_depth,
        stats.mat_count,
        stats.light_count,
        stats.area_light_count,
        stats.ies_profile_count,
        stats.fresnel_lut_count,
        stats.total_bytes,
        stats.total_bytes as f64 / (1024.0 * 1024.0),
    );
    println!(
        "bsdfs: lambert={} ggx={} dielectric={} clearcoat={} sheen={} aniso={} layered={} spectral={} sss={}",
        stats.bsdf_counts[0],
        stats.bsdf_counts[1],
        stats.bsdf_counts[2],
        stats.bsdf_counts[3],
        stats.bsdf_counts[4],
        stats.bsdf_counts[5],
        stats.bsdf_counts[6],
        stats.bsdf_counts[7],
        stats.bsdf_counts[8],
    );
    if let Some(p) = scene.probes.as_ref() {
        println!(
            "live_probes: counts={:?} total={} spacing=({:.3},{:.3},{:.3}) rays_per_probe={} rays_per_frame={} hysteresis={:.2}",
            p.grid.counts,
            p.grid.len(),
            p.grid.spacing.x,
            p.grid.spacing.y,
            p.grid.spacing.z,
            p.settings.rays_per_probe,
            p.settings.rays_per_frame,
            p.settings.hysteresis,
        );
    }
}

fn measure_primary_and_shadow_bvh(
    nodes: &[GpuBvhNode],
    trace: &TraceScene,
    order: &[u32],
    camera: &DemoCamera,
    width: u32,
    height: u32,
) {
    println!(
        "\n=== 2. BVH Traversal Cost (Primary Rays, {}x{}) ===",
        width, height
    );
    let frame = compute_camera_frame(camera, width, height);
    let mut total_aabb = 0u64;
    let mut total_tri = 0u64;
    let mut hits = 0u64;
    let mut total_shadow_aabb = 0u64;
    let mut total_shadow_tri = 0u64;
    let mut shadow_rays = 0u64;
    let sun_dir = Vec3::new(0.74, 0.56, -0.37).normalize().unwrap_or(Vec3::Y);

    for y in 0..height {
        for x in 0..width {
            let ndc_x = 2.0 * (f64::from(x) + 0.5) / f64::from(width) - 1.0;
            let ndc_y = 1.0 - 2.0 * (f64::from(y) + 0.5) / f64::from(height);
            let near = frame.inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, -1.0));
            let far = frame.inv_vp.transform_point(Vec3::new(ndc_x, ndc_y, 1.0));
            let dir = (far - near).normalize().unwrap_or(frame.fallback_dir);
            let ray = Ray::new(frame.eye, dir);
            let (a, tr, hit_t) = measure_bvh_ray_stats(nodes, &trace.triangles, order, &ray);
            total_aabb += a;
            total_tri += tr;
            if let Some(d) = hit_t {
                hits += 1;
                let hp = ray.at(d) + sun_dir * EPSILON;
                let sray = Ray::new(hp, sun_dir);
                let (sa, st, _) = measure_bvh_ray_stats(nodes, &trace.triangles, order, &sray);
                total_shadow_aabb += sa;
                total_shadow_tri += st;
                shadow_rays += 1;
            }
        }
    }

    let n_px = f64::from(width * height);
    println!(
        "primary: rays={} hits={} ({:.1}%) avg_aabb={:.2} avg_tri={:.2}",
        width * height,
        hits,
        100.0 * hits as f64 / n_px,
        total_aabb as f64 / n_px,
        total_tri as f64 / n_px,
    );
    println!(
        "shadow_sun: rays={} avg_aabb={:.2} avg_tri={:.2}",
        shadow_rays,
        total_shadow_aabb as f64 / shadow_rays.max(1) as f64,
        total_shadow_tri as f64 / shadow_rays.max(1) as f64,
    );
}

fn measure_cpu_convergence(
    trace: &TraceScene,
    camera: &DemoCamera,
    gt_ref: &RgbImage,
    gt_samples: u32,
    gt_sec: f64,
    width: u32,
    height: u32,
) {
    println!(
        "\n=== 3. CPU PhotoRenderer Throughput & Convergence ({}x{}) ===",
        width, height
    );
    let t_st = Instant::now();
    let mut pr = PhotoRenderer::with_seed(trace.clone(), camera, width, height, 0);
    let total_tiles = pr.total_tiles();
    pr.step_tiles(total_tiles * 4);
    let st_sec = t_st.elapsed().as_secs_f64();
    let st_sps = (f64::from(width * height) * 4.0) / st_sec;
    println!(
        "cpu_single_thread: 4 spp in {:.3}s -> {:.0} samples/sec ({:.2} s/pass at 1440p)",
        st_sec,
        st_sps,
        (2560.0 * 1440.0) / st_sps,
    );

    let mt_sps = (f64::from(width * height) * f64::from(gt_samples)) / gt_sec;
    println!(
        "cpu_multi_thread (4 vCPU): {} spp ground truth in {:.2}s -> {:.0} samples/sec ({:.2} s/pass at 1440p)",
        gt_samples,
        gt_sec,
        mt_sps,
        (2560.0 * 1440.0) / mt_sps,
    );

    let mut conv_pr = PhotoRenderer::with_seed(trace.clone(), camera, width, height, 0);
    let mut prev_spp = 0u32;
    for &spp in &[1u32, 2, 4, 8, 16, 32, 64, 128, 256] {
        let delta = spp - prev_spp;
        conv_pr.step_tiles(total_tiles * delta as usize);
        prev_spp = spp;
        let img = RgbImage::from_rgba8(width, height, conv_pr.pixels());
        let (f, _) = flip(gt_ref, &img);
        println!(
            "convergence: spp={:4} flip_vs_{}_seed999={:.5} est_cpu_mt_1440p_s={:.1}",
            spp,
            gt_samples,
            f,
            (2560.0 * 1440.0 * f64::from(spp)) / mt_sps,
        );
    }
}

fn run_gi_probe_density_sweep(
    scene: &Scene,
    camera: &DemoCamera,
    gt_ref: &RgbImage,
    width: u32,
    height: u32,
) -> Aabb {
    println!(
        "\n=== 4. Dynamic GI Probe Density & Geometry Experiment ({}x{}) ===",
        width, height
    );
    let (live_base, _) = render_live(scene, camera, width, height);
    let (flip_base, _) = flip(gt_ref, &live_base);
    println!("flagship_noon live_current_probes: flip={:.5}", flip_base);

    let gi_full = GiScene::from_scene(scene);
    let bounds = scene.probes.as_ref().map_or_else(
        || Aabb {
            min: Vec3::new(-2.4, 0.0, -2.2),
            max: Vec3::new(2.4, 3.0, 2.2),
        },
        |p| p.grid.coverage(),
    );
    for (label, spacing, rays_per_probe, passes) in [
        ("gpu_probes_6x4x6_128r", 0.90, 128usize, 16usize),
        ("gpu_probes_8x5x8_256r", 0.65, 256usize, 20usize),
        ("gpu_probes_10x6x10_256r", 0.50, 256usize, 20usize),
    ] {
        let grid = ProbeGrid::spanning(&bounds, spacing, 0.12);
        let settings = ProbeSettings {
            rays_per_probe,
            rays_per_frame: grid.len() * rays_per_probe,
            hysteresis: 0.25,
            normal_bias: 0.10,
            ..ProbeSettings::default()
        };
        let mut dense_probes = Probes::new(grid, settings);
        let tb = Instant::now();
        for _ in 0..passes {
            dense_probes.update(&gi_full);
        }
        let cpu_bake_ms = tb.elapsed().as_secs_f64() * 1000.0;
        let mut mod_scene = scene.clone();
        mod_scene.probes = Some(dense_probes);
        let (live_dense, _) = render_live(&mod_scene, camera, width, height);
        let (flip_dense, _) = flip(gt_ref, &live_dense);
        println!(
            "flagship_noon {}: grid={:?} ({} probes, {} rays/pass) cpu_update_ms_per_pass={:.1} flip={:.5} (delta={:+.5})",
            label,
            grid.counts,
            grid.len(),
            grid.len() * rays_per_probe,
            cpu_bake_ms / passes as f64,
            flip_dense,
            flip_dense - flip_base,
        );
    }
    bounds
}

fn run_lamplight_gi_experiment(
    fallback_bounds: Aabb,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let (lamp_scene, lamp_cam) = build_demo_with_preset("flagship-room", Some("lamplight"))?;
    let lamp_ref = render_reference_with_seed(&lamp_scene, &lamp_cam, width, height, 256, 999);
    let (lamp_base, _) = render_live(&lamp_scene, &lamp_cam, width, height);
    let (lamp_flip_base, _) = flip(&lamp_ref, &lamp_base);
    let lamp_gi = GiScene::from_scene(&lamp_scene);
    let lamp_bounds = lamp_scene
        .probes
        .as_ref()
        .map_or(fallback_bounds, |p| p.grid.coverage());
    let lamp_grid = ProbeGrid::spanning(&lamp_bounds, 0.65, 0.12);
    let mut lamp_dense = Probes::new(
        lamp_grid,
        ProbeSettings {
            rays_per_probe: 256,
            rays_per_frame: lamp_grid.len() * 256,
            hysteresis: 0.25,
            normal_bias: 0.10,
            ..ProbeSettings::default()
        },
    );
    for _ in 0..20 {
        lamp_dense.update(&lamp_gi);
    }
    let mut lamp_mod = lamp_scene.clone();
    lamp_mod.probes = Some(lamp_dense);
    let (lamp_live_dense, _) = render_live(&lamp_mod, &lamp_cam, width, height);
    let (lamp_flip_dense, _) = flip(&lamp_ref, &lamp_live_dense);
    println!(
        "flagship_lamplight: live_current={:.5} gpu_probes_8x5x8_256r={:.5} (delta={:+.5})",
        lamp_flip_base,
        lamp_flip_dense,
        lamp_flip_dense - lamp_flip_base,
    );
    Ok(())
}

fn measure_report_cmd(args: &[String]) -> Result<(), String> {
    let opts = MeasureArgs::parse(args)?;
    let (scene, camera) = build_demo_with_preset("flagship-room", Some("noon"))?;
    let trace = TraceScene::from_scene(&scene);
    let (nodes, order, max_depth) = build_gpu_bvh(&trace.triangles);
    let (_bin, stats) = pack_trace_scene(&scene, &trace);

    if !opts.gi_only {
        print_scene_inventory(&scene, &stats, max_depth);
        measure_primary_and_shadow_bvh(&nodes, &trace, &order, &camera, opts.width, opts.height);
    }

    let gt_samples = if opts.gi_only { 128 } else { 1024 };
    let t_mt = Instant::now();
    let gt_ref =
        render_reference_with_seed(&scene, &camera, opts.width, opts.height, gt_samples, 999);
    let gt_sec = t_mt.elapsed().as_secs_f64();

    if !opts.gi_only {
        measure_cpu_convergence(
            &trace,
            &camera,
            &gt_ref,
            gt_samples,
            gt_sec,
            opts.width,
            opts.height,
        );
    }

    let bounds = run_gi_probe_density_sweep(&scene, &camera, &gt_ref, opts.width, opts.height);
    run_lamplight_gi_experiment(bounds, opts.width, opts.height)?;
    Ok(())
}

/// CLI entrypoint for `cargo run -p xtask -- webgpu-prototype <export-scene|compare-flip|measure-report>`.
pub fn run(_root: &Path, args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("export-scene") => export_scene_cmd(&args[1..]),
        Some("compare-flip") => compare_flip_cmd(&args[1..]),
        Some("measure-report") => measure_report_cmd(&args[1..]),
        _ => Err(
            "usage: webgpu-prototype <export-scene|compare-flip|measure-report> [options]".into(),
        ),
    }
}
