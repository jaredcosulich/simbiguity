//! Headless Chromium GPU capture + WebGPU full-resolution reference bridge
//! driving `scripts/realism/capture-demo.js`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use simbiguity_reference::{
    detail_energy, flip, render_live, temporal_stability, FloatImage, RgbImage, REFERENCE_HEIGHT,
    REFERENCE_SAMPLES, REFERENCE_WIDTH,
};
use simbiguity_render::camera::Camera;
use simbiguity_render::scene::Scene;
use simbiguity_render::trace::TraceScene;

use crate::realism_builders::{
    build_demo, demo_capture_spec, CanonicalDemo, DemoCamera, DemoCaptureSpec,
};
use crate::realism_checks::{
    clipped_fraction, crushed_fraction, floating_objects, lights_without_shadow, luminance_stats,
    untextured_area_fraction,
};
use crate::realism_demos::RealismScore;
use crate::realism_image::colorize_heatmap;
use crate::realism_plausibility::evaluate_cg_plausibility;
use crate::realism_render::render_reference_cached;
use crate::webgpu_pack::pack_trace_scene;
use crate::webgpu_prototype::{compute_camera_frame, format_meta_json};

/// Advisory FLIP threshold between captured WebGL2 GPU frames and the CPU
/// reference-model live renderer.
pub const GPU_CPU_PARITY_ADVISORY_FLIP: f64 = 0.03;

/// Configuration for headless browser GPU frame capture and WebGPU references.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuCaptureOptions {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub seed: u64,
    pub settle_frames: u32,
    pub stability_frames: u32,
    pub demo: Option<String>,
    pub out_dir: Option<PathBuf>,
}

impl Default for GpuCaptureOptions {
    fn default() -> Self {
        Self {
            width: REFERENCE_WIDTH,
            height: REFERENCE_HEIGHT,
            samples: REFERENCE_SAMPLES,
            seed: 0,
            settle_frames: 12,
            stability_frames: 8,
            demo: None,
            out_dir: None,
        }
    }
}

/// Captured headless browser WebGL2 frames for one demo.
#[derive(Debug, Clone)]
pub struct GpuCaptureResult {
    pub slug: String,
    pub width: u32,
    pub height: u32,
    pub hdr_float: Option<FloatImage>,
    pub tonemapped: RgbImage,
    pub still_frames: Vec<RgbImage>,
    pub temporal_stability: f64,
    pub backend: String,
}

/// Quantitative comparison of a captured GPU frame against reference and CPU models.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuScoreSummary {
    pub slug: String,
    pub gpu_vs_ref_flip: f64,
    pub gpu_vs_cpu_flip: f64,
    pub detail_energy: f64,
    pub temporal_stability: f64,
    pub reference_width: u32,
    pub reference_height: u32,
    pub reference_samples: u32,
    pub advisory_cpu_parity_ok: bool,
}

fn parse_pos_u32(val: Option<&String>, flag: &str) -> Result<u32, String> {
    let n = val
        .ok_or_else(|| format!("{flag} needs a positive integer"))?
        .parse::<u32>()
        .map_err(|_| format!("invalid {flag} value"))?;
    if n == 0 {
        return Err(format!("invalid {flag} value"));
    }
    Ok(n)
}

/// Parses GPU capture / full-resolution reference CLI flags.
pub fn parse_gpu_args(args: &[String]) -> Result<GpuCaptureOptions, String> {
    let mut opts = GpuCaptureOptions::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--gpu" => {}
            "--width" => {
                i += 1;
                opts.width = parse_pos_u32(args.get(i), "--width")?;
            }
            "--height" => {
                i += 1;
                opts.height = parse_pos_u32(args.get(i), "--height")?;
            }
            "--samples" => {
                i += 1;
                opts.samples = parse_pos_u32(args.get(i), "--samples")?;
            }
            "--seed" => {
                i += 1;
                opts.seed = args
                    .get(i)
                    .ok_or("--seed needs an integer")?
                    .parse::<u64>()
                    .map_err(|_| "invalid --seed value")?;
            }
            "--settle-frames" => {
                i += 1;
                opts.settle_frames = parse_pos_u32(args.get(i), "--settle-frames")?;
            }
            "--stability-frames" => {
                i += 1;
                opts.stability_frames = parse_pos_u32(args.get(i), "--stability-frames")?;
            }
            "--demo" => {
                i += 1;
                opts.demo = Some(args.get(i).ok_or("--demo needs a slug")?.clone());
            }
            "--out-dir" | "--images-dir" => {
                i += 1;
                opts.out_dir = Some(PathBuf::from(args.get(i).ok_or("--out-dir needs a path")?));
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }
    Ok(opts)
}

fn read_rgba_file(path: &Path, width: u32, height: u32) -> Result<RgbImage, String> {
    let bytes = fs::read(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    let expected = (width as usize) * (height as usize) * 4;
    if bytes.len() != expected {
        return Err(format!(
            "{}: expected {expected} RGBA8 bytes ({width}x{height}x4), got {}",
            path.display(),
            bytes.len()
        ));
    }
    Ok(RgbImage::from_rgba8(width, height, &bytes))
}

fn parse_u32_field_from_stdout(stdout: &str, key: &str, fallback: u32) -> u32 {
    let needle = format!("\"{key}\"");
    for line in stdout.lines().rev() {
        if let Some(pos) = line.find(&needle) {
            let rest = &line[pos + needle.len()..];
            if let Some(colon) = rest.find(':') {
                let digits: String = rest[colon + 1..]
                    .trim_start()
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                if let Ok(v) = digits.parse::<u32>() {
                    if v > 0 {
                        return v;
                    }
                }
            }
        }
    }
    fallback
}

fn parse_backend_from_stdout(stdout: &str) -> String {
    for line in stdout.lines().rev() {
        if let Some(pos) = line.find("\"backend\"") {
            let rest = &line[pos + 9..];
            if let Some(start) = rest.find('"') {
                let tail = &rest[start + 1..];
                if let Some(end) = tail.find('"') {
                    return tail[..end].to_string();
                }
            }
        }
    }
    "headless-chromium".to_string()
}

/// Captures a flagship demo in headless Chromium via `scripts/realism/capture-demo.js`,
/// reading back pre-tonemap HDR float (`SBF3`), tone-mapped RGBA8, and still frames
/// for temporal stability.
pub fn capture_demo_gpu(
    root: &Path,
    spec: &DemoCaptureSpec,
    opts: &GpuCaptureOptions,
) -> Result<GpuCaptureResult, String> {
    let out_dir = opts
        .out_dir
        .clone()
        .unwrap_or_else(|| root.join("target/xtask/gpu-capture").join(spec.slug));
    fs::create_dir_all(&out_dir).map_err(|e| format!("creating {}: {e}", out_dir.display()))?;

    let script = root.join("scripts/realism/capture-demo.js");
    let settle = opts.settle_frames.max(1);
    let stability = opts.stability_frames.max(2);
    let output = Command::new("node")
        .current_dir(root)
        .arg(&script)
        .args([
            "capture-demo",
            "--slug",
            spec.slug,
            "--hash",
            spec.hash,
            "--width",
            &opts.width.to_string(),
            "--height",
            &opts.height.to_string(),
            "--settle-frames",
            &settle.to_string(),
            "--stability-frames",
            &stability.to_string(),
            "--out-dir",
            &out_dir.to_string_lossy(),
        ])
        .output()
        .map_err(|e| format!("spawning capture-demo.js: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "capture-demo.js failed for `{}`: {}",
            spec.slug,
            stderr.trim()
        ));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let cap_w = parse_u32_field_from_stdout(&stdout, "width", opts.width);
    let cap_h = parse_u32_field_from_stdout(&stdout, "height", opts.height);

    let tonemapped = read_rgba_file(
        &out_dir.join(format!("{}-gpu.rgba", spec.slug)),
        cap_w,
        cap_h,
    )?;
    let hdr_path = out_dir.join(format!("{}-hdr.sbf3", spec.slug));
    let hdr_float = if hdr_path.exists() {
        let bytes = fs::read(&hdr_path).map_err(|e| format!("reading hdr.sbf3: {e}"))?;
        Some(FloatImage::decode_sbf3(&bytes).map_err(|e| format!("decoding hdr.sbf3: {e}"))?)
    } else {
        None
    };

    let mut still_frames = Vec::new();
    for idx in 0..stability {
        let p = out_dir.join(format!("{}-still-{idx}.rgba", spec.slug));
        if p.exists() {
            still_frames.push(read_rgba_file(&p, cap_w, cap_h)?);
        }
    }
    let stability_score = if still_frames.len() >= 2 {
        temporal_stability(&still_frames)
    } else {
        0.0
    };
    Ok(GpuCaptureResult {
        slug: spec.slug.to_string(),
        width: cap_w,
        height: cap_h,
        hdr_float,
        tonemapped,
        still_frames,
        temporal_stability: stability_score,
        backend: parse_backend_from_stdout(&stdout),
    })
}

/// Exports `scene` into `scene.bin` + `meta.json` and runs the WebGPU path-tracer
/// reference mode (`SBF3` float image) via `scripts/realism/capture-demo.js`.
pub fn render_webgpu_reference_image(
    root: &Path,
    slug: &str,
    scene: &Scene,
    camera: &DemoCamera,
    opts: &GpuCaptureOptions,
) -> Result<(FloatImage, RgbImage), String> {
    let work_dir = opts
        .out_dir
        .clone()
        .unwrap_or_else(|| root.join("target/xtask/webgpu-reference").join(slug));
    fs::create_dir_all(&work_dir).map_err(|e| format!("creating {}: {e}", work_dir.display()))?;

    let trace = TraceScene::from_scene(scene);
    let frame = compute_camera_frame(camera, opts.width, opts.height);
    let (bin, stats) = pack_trace_scene(scene, &trace);
    let scene_bin = work_dir.join("scene.bin");
    let meta_json = work_dir.join("meta.json");
    fs::write(&scene_bin, &bin).map_err(|e| format!("write scene.bin: {e}"))?;
    let meta = format_meta_json(
        slug,
        "default",
        opts.width,
        opts.height,
        frame,
        &trace,
        &stats,
    );
    fs::write(&meta_json, &meta).map_err(|e| format!("write meta.json: {e}"))?;

    let out_sbf3 = work_dir.join(format!("{slug}-ref.sbf3"));
    let out_rgba = work_dir.join(format!("{slug}-ref.rgba"));
    let script = root.join("scripts/realism/capture-demo.js");
    let output = Command::new("node")
        .current_dir(root)
        .arg(&script)
        .args([
            "render-reference",
            "--scene-bin",
            &scene_bin.to_string_lossy(),
            "--meta-json",
            &meta_json.to_string_lossy(),
            "--width",
            &opts.width.to_string(),
            "--height",
            &opts.height.to_string(),
            "--samples",
            &opts.samples.to_string(),
            "--seed",
            &opts.seed.to_string(),
            "--out-float",
            &out_sbf3.to_string_lossy(),
            "--out-rgba",
            &out_rgba.to_string_lossy(),
        ])
        .output()
        .map_err(|e| format!("spawning render-reference: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "render-reference failed for `{slug}`: {}",
            stderr.trim()
        ));
    }

    let raw = fs::read(&out_sbf3).map_err(|e| format!("reading {}: {e}", out_sbf3.display()))?;
    let float_img = FloatImage::decode_sbf3(&raw).map_err(|e| format!("decoding SBF3: {e}"))?;
    let srgb = float_img.to_srgb_tonemapped();
    Ok((float_img, srgb))
}

/// Scores a captured GPU frame against a reference sRGB image (`FLIP` + `detail_energy`).
pub fn score_gpu_vs_reference(gpu: &GpuCaptureResult, reference: &RgbImage) -> (f64, f64) {
    let (flip_mean, _) = flip(reference, &gpu.tonemapped);
    let detail = detail_energy(reference, &gpu.tonemapped);
    (flip_mean, detail)
}

/// Scores a captured GPU frame against the CPU `render_live` model and checks
/// the advisory `<= 0.03` parity threshold.
pub fn score_gpu_vs_cpu_model(
    gpu: &GpuCaptureResult,
    scene: &Scene,
    camera: &impl Camera,
) -> (f64, bool) {
    let (cpu_live, _) = render_live(scene, camera, gpu.width, gpu.height);
    let (flip_mean, _) = flip(&cpu_live, &gpu.tonemapped);
    (flip_mean, flip_mean <= GPU_CPU_PARITY_ADVISORY_FLIP)
}

/// Captures a real GPU frame and WebGPU reference for `demo`, returning a full
/// [`RealismScore`] (`capture_mode = "gpu"`, `temporal_stability = Some(...)`)
/// plus `(gpu_live, reference, heatmap)` images for status-board and floor checks.
pub fn score_demo_gpu(
    root: &Path,
    demo: &CanonicalDemo,
    spec: &DemoCaptureSpec,
    opts: &GpuCaptureOptions,
    cache_dir: Option<&Path>,
) -> Result<(RealismScore, RgbImage, RgbImage, RgbImage), String> {
    let gpu = capture_demo_gpu(root, spec, opts)?;
    let ref_opts = GpuCaptureOptions {
        width: gpu.width,
        height: gpu.height,
        ..opts.clone()
    };
    let reference = match render_webgpu_reference_image(
        root,
        demo.slug,
        &demo.scene,
        &demo.camera,
        &ref_opts,
    ) {
        Ok((_, srgb)) => srgb,
        Err(_) => render_reference_cached(
            &demo.scene,
            &demo.camera,
            gpu.width,
            gpu.height,
            opts.samples,
            cache_dir,
        ),
    };
    let (flip_mean, heatmap_vals) = flip(&reference, &gpu.tonemapped);
    let detail = detail_energy(&reference, &gpu.tonemapped);
    let heatmap = colorize_heatmap(&heatmap_vals, gpu.width, gpu.height);
    let (_, gbuf) = render_live(&demo.scene, &demo.camera, gpu.width, gpu.height);
    let cg = evaluate_cg_plausibility(&demo.scene, &gbuf, &gpu.tonemapped);
    let luma = luminance_stats(&gpu.tonemapped);

    let score = RealismScore {
        slug: demo.slug.to_string(),
        title: demo.title.to_string(),
        flip_mean,
        detail_energy: detail,
        temporal_stability: Some(gpu.temporal_stability),
        clipped: clipped_fraction(&gpu.tonemapped),
        crushed: crushed_fraction(&gpu.tonemapped),
        untextured: untextured_area_fraction(&demo.scene, &gbuf),
        unlit: cg.unlit_fraction,
        constant_ambient: cg.constant_ambient_fraction,
        texture_repetition: cg.texture_repetition,
        cg_flags: cg.flags,
        lights_without_shadow: lights_without_shadow(
            &demo.scene,
            &demo.camera,
            gpu.width,
            gpu.height,
        ),
        floating_objects: floating_objects(&demo.scene),
        luminance_median: luma.median,
        luminance_in_range: luma.in_natural_range,
        samples: opts.samples,
        width: gpu.width,
        height: gpu.height,
        capture_mode: "gpu".to_string(),
    };
    Ok((score, gpu.tonemapped, reference, heatmap))
}

/// Runs headless GPU capture + WebGPU reference scoring for one demo (or all
/// flagship demos when `opts.demo` is `None`).
pub fn run_gpu_cmd(root: &Path, opts: &GpuCaptureOptions) -> Result<Vec<GpuScoreSummary>, String> {
    let slugs: Vec<&str> = match opts.demo.as_deref() {
        Some(slug) => vec![slug],
        None => crate::realism_builders::FLAGSHIP_DEMO_SLUGS.to_vec(),
    };
    let mut summaries = Vec::with_capacity(slugs.len());
    for slug in slugs {
        let spec =
            demo_capture_spec(slug).ok_or_else(|| format!("no capture spec for demo `{slug}`"))?;
        let demo = build_demo(slug).ok_or_else(|| format!("unknown demo `{slug}`"))?;
        let gpu = capture_demo_gpu(root, &spec, opts)?;
        let ref_opts = GpuCaptureOptions {
            width: gpu.width,
            height: gpu.height,
            ..opts.clone()
        };
        let (_ref_float, ref_srgb) =
            render_webgpu_reference_image(root, slug, &demo.scene, &demo.camera, &ref_opts)?;
        let (gpu_vs_ref_flip, detail) = score_gpu_vs_reference(&gpu, &ref_srgb);
        let (gpu_vs_cpu_flip, advisory_ok) =
            score_gpu_vs_cpu_model(&gpu, &demo.scene, &demo.camera);
        let summary = GpuScoreSummary {
            slug: slug.to_string(),
            gpu_vs_ref_flip,
            gpu_vs_cpu_flip,
            detail_energy: detail,
            temporal_stability: gpu.temporal_stability,
            reference_width: opts.width,
            reference_height: opts.height,
            reference_samples: opts.samples,
            advisory_cpu_parity_ok: advisory_ok,
        };
        println!(
            "{:<14} gpu_flip={:.4} detail={:.4} stability={:.5} ({} still) gpu_vs_cpu={:.4} hdr={} backend={} ({}x{}, {} spp, parity={})",
            gpu.slug,
            summary.gpu_vs_ref_flip,
            summary.detail_energy,
            summary.temporal_stability,
            gpu.still_frames.len(),
            summary.gpu_vs_cpu_flip,
            gpu.hdr_float.is_some(),
            gpu.backend,
            summary.reference_width,
            summary.reference_height,
            summary.reference_samples,
            if summary.advisory_cpu_parity_ok { "ok" } else { "advisory-drift" },
        );
        summaries.push(summary);
    }
    Ok(summaries)
}
