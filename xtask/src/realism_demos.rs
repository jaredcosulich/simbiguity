//! Realism scoring orchestration, status-report evaluation, and `xtask realism`
//! / `check-realism` / `reference` CLI entry points.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use simbiguity_reference::{detail_energy, temporal_stability};
use simbiguity_render::camera::Camera;
use simbiguity_render::scene::Scene;

use crate::realism::{flip, DEFAULT_HEIGHT, DEFAULT_SAMPLES, DEFAULT_WIDTH};
pub use crate::realism_builders::{
    build_demo, demo_capture_spec_from_manifest, derived_3d_demos, DemoCamera, DemoCaptureSpec,
    CANONICAL_DEMO_SLUGS,
};
#[cfg(test)]
pub use crate::realism_builders::{demo_capture_spec, FLAGSHIP_DEMO_SLUGS};
use crate::realism_checks::{
    clipped_fraction, crushed_fraction, floating_objects, lights_without_shadow, luminance_stats,
    untextured_area_fraction,
};
pub use crate::realism_floors::{check_floors, check_single_demo_floor, parse_floors, DemoFloor};
pub use crate::realism_gpu::{parse_gpu_args, run_gpu_cmd, score_demo_gpu, GpuCaptureOptions};
#[cfg(test)]
pub use crate::realism_gpu::{
    score_gpu_vs_cpu_model, score_gpu_vs_reference, GPU_CPU_PARITY_ADVISORY_FLIP,
};
use crate::realism_ground_truth::check_ground_truth_floor;
pub use crate::realism_image::{blur_rgb_image, capture_image_hash};
use crate::realism_image::{colorize_heatmap, RgbImage};
use crate::realism_plausibility::evaluate_cg_plausibility;
pub use crate::realism_reference_cmd::reference_cmd;
use crate::realism_render::{render_live, render_reference_cached};
use crate::report::RealismDemoReport;

/// All realism metrics measured for one 3D demo scenario.
#[derive(Debug, Clone, PartialEq)]
pub struct RealismScore {
    pub slug: String,
    pub title: String,
    pub flip_mean: f64,
    pub detail_energy: f64,
    pub temporal_stability: Option<f64>,
    pub clipped: f64,
    pub crushed: f64,
    pub untextured: f64,
    pub unlit: f64,
    pub constant_ambient: f64,
    pub texture_repetition: f64,
    pub cg_flags: Vec<String>,
    pub lights_without_shadow: usize,
    pub floating_objects: usize,
    pub luminance_median: f64,
    pub luminance_in_range: bool,
    pub samples: u32,
    pub width: u32,
    pub height: u32,
    pub capture_mode: String,
    pub capture_hash: String,
}

/// Evaluates one `(Scene, Camera)` pair against the path-traced reference and
/// all plausibility checks, returning its score and the three rendered images
/// `(live, reference, heatmap)`.
#[allow(clippy::too_many_arguments)]
pub fn score_scene(
    slug: &str,
    title: &str,
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    samples: u32,
    cache_dir: Option<&Path>,
) -> (RealismScore, RgbImage, RgbImage, RgbImage) {
    score_scene_with_blur(
        slug, title, scene, camera, width, height, samples, cache_dir, 0,
    )
}

/// Evaluates one `(Scene, Camera)` pair with an optional post-render box blur
/// (`blur_radius > 0` deliberately degrades sharpness to verify floor failures).
#[allow(clippy::too_many_arguments)]
pub fn score_scene_with_blur(
    slug: &str,
    title: &str,
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    samples: u32,
    cache_dir: Option<&Path>,
    blur_radius: usize,
) -> (RealismScore, RgbImage, RgbImage, RgbImage) {
    let (raw_live, gbuf) = render_live(scene, camera, width, height);
    let (raw_next, _) = render_live(scene, camera, width, height);
    let live = blur_rgb_image(&raw_live, blur_radius);
    let live_next = blur_rgb_image(&raw_next, blur_radius);
    let stability = temporal_stability(&[live.clone(), live_next]);
    let capture_hash = capture_image_hash(&live);
    let reference = render_reference_cached(scene, camera, width, height, samples, cache_dir);
    let (flip_mean, heatmap_vals) = flip(&reference, &live);
    let detail = detail_energy(&reference, &live);
    let heatmap = colorize_heatmap(&heatmap_vals, width, height);

    let clipped = clipped_fraction(&live);
    let crushed = crushed_fraction(&live);
    let untextured = untextured_area_fraction(scene, &gbuf);
    let cg = evaluate_cg_plausibility(scene, &gbuf, &live);
    let unshadowed = lights_without_shadow(scene, camera, width, height);
    let floating = floating_objects(scene);
    let luma = luminance_stats(&live);

    let score = RealismScore {
        slug: slug.to_string(),
        title: title.to_string(),
        flip_mean,
        detail_energy: detail,
        temporal_stability: Some(stability),
        clipped,
        crushed,
        untextured,
        unlit: cg.unlit_fraction,
        constant_ambient: cg.constant_ambient_fraction,
        texture_repetition: cg.texture_repetition,
        cg_flags: cg.flags,
        lights_without_shadow: unshadowed,
        floating_objects: floating,
        luminance_median: luma.median,
        luminance_in_range: luma.in_natural_range,
        samples,
        width,
        height,
        capture_mode: "cpu".to_string(),
        capture_hash,
    };

    (score, live, reference, heatmap)
}

struct DemoImages {
    live: Option<String>,
    reference: Option<String>,
    heatmap: Option<String>,
}

fn write_demo_images(
    dir: &Path,
    slug: &str,
    image_rel_prefix: &str,
    live: &RgbImage,
    reference: &RgbImage,
    heatmap: &RgbImage,
) -> Result<DemoImages, String> {
    let live_name = format!("{slug}-live.png");
    let ref_name = format!("{slug}-ref.png");
    let flip_name = format!("{slug}-flip.png");
    fs::write(dir.join(&live_name), live.encode_png())
        .map_err(|e| format!("writing {live_name}: {e}"))?;
    fs::write(dir.join(&ref_name), reference.encode_png())
        .map_err(|e| format!("writing {ref_name}: {e}"))?;
    fs::write(dir.join(&flip_name), heatmap.encode_png())
        .map_err(|e| format!("writing {flip_name}: {e}"))?;
    Ok(DemoImages {
        live: Some(format!("{image_rel_prefix}{live_name}")),
        reference: Some(format!("{image_rel_prefix}{ref_name}")),
        heatmap: Some(format!("{image_rel_prefix}{flip_name}")),
    })
}

/// Evaluates every canonical 3D demo in CPU-model mode, writes side-by-side PNGs
/// into `images_dir` (when provided), compares against `site/realism-floor.txt`,
/// and returns [`RealismDemoReport`] entries for `site/status/report.json`.
pub fn evaluate_for_report(
    root: &Path,
    images_dir: Option<&Path>,
    image_rel_prefix: &str,
    samples: u32,
) -> Result<Vec<RealismDemoReport>, String> {
    evaluate_for_report_with_gpu(root, images_dir, image_rel_prefix, samples, None)
}

/// Evaluates canonical 3D demos in either CPU-model mode (`gpu_opts = None`) or
/// real headless-Chromium GPU + WebGPU reference mode (`gpu_opts = Some(...)`),
/// recording `temporal_stability` and `capture_mode` on every status-board row.
pub fn evaluate_for_report_with_gpu(
    root: &Path,
    images_dir: Option<&Path>,
    image_rel_prefix: &str,
    samples: u32,
    gpu_opts: Option<&GpuCaptureOptions>,
) -> Result<Vec<RealismDemoReport>, String> {
    let cache_dir = root.join("target/xtask/realism-cache");
    let floor_path = root.join("site/realism-floor.txt");
    let floors = match fs::read_to_string(&floor_path) {
        Ok(text) => parse_floors(&text)?,
        Err(_) => BTreeMap::new(),
    };

    if let Some(dir) = images_dir {
        fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    }

    let specs = match derived_3d_demos(root) {
        Ok(list) if !list.is_empty() => list,
        Ok(_) | Err(_) => CANONICAL_DEMO_SLUGS
            .iter()
            .map(|&slug| DemoCaptureSpec {
                slug: slug.to_string(),
                title: slug.to_string(),
                route: format!("demos/{slug}/"),
                pose: "default".to_string(),
                hash: String::new(),
                seed: 0,
                time: 0.0,
                settle_frames: 12,
                stability_frames: 8,
            })
            .collect(),
    };

    let mut out = Vec::new();
    for spec in &specs {
        let slug = spec.slug.as_str();
        if let Some(wanted) = gpu_opts.and_then(|o| o.demo.as_deref()) {
            if slug != wanted {
                continue;
            }
        }
        let Some(demo) = build_demo(slug) else {
            continue;
        };
        let (score, live, reference, heatmap) = if let Some(opts) = gpu_opts {
            score_demo_gpu(root, &demo, spec, opts, Some(&cache_dir))?
        } else {
            score_scene(
                demo.slug,
                demo.title,
                &demo.scene,
                &demo.camera,
                DEFAULT_WIDTH,
                DEFAULT_HEIGHT,
                samples,
                Some(&cache_dir),
            )
        };

        let images = match images_dir {
            Some(dir) => {
                write_demo_images(dir, slug, image_rel_prefix, &live, &reference, &heatmap)?
            }
            None => DemoImages {
                live: None,
                reference: None,
                heatmap: None,
            },
        };

        let floor = floors.get(slug);
        let floor_flip = floor.and_then(|f| f.max_flip);
        let floor_detail_energy = floor.and_then(|f| f.max_detail_energy);
        let floor_temporal_stability = floor.and_then(|f| f.max_temporal_stability);
        let mut demo_failures = Vec::new();
        if let Some(f) = floor {
            check_single_demo_floor(slug, f, &score, &mut demo_failures);
        }

        out.push(RealismDemoReport {
            slug: score.slug,
            title: score.title,
            flip: score.flip_mean,
            floor_flip,
            detail_energy: Some(score.detail_energy),
            floor_detail_energy,
            temporal_stability: score.temporal_stability,
            floor_temporal_stability,
            clipped: score.clipped,
            crushed: score.crushed,
            untextured: score.untextured,
            unlit: score.unlit,
            constant_ambient: score.constant_ambient,
            texture_repetition: score.texture_repetition,
            cg_flags: score.cg_flags,
            lights_without_shadow: score.lights_without_shadow,
            floating_objects: score.floating_objects,
            luminance_median: score.luminance_median,
            luminance_in_range: score.luminance_in_range,
            reference_width: score.width,
            reference_height: score.height,
            reference_samples: score.samples,
            capture_mode: score.capture_mode,
            passed: demo_failures.is_empty(),
            live_image: images.live,
            reference_image: images.reference,
            heatmap_image: images.heatmap,
        });
    }

    Ok(out)
}

pub(crate) fn parse_samples_arg(args: &[String], idx: usize) -> Result<u32, String> {
    let val = args
        .get(idx)
        .ok_or("--samples needs an integer")?
        .parse::<u32>()
        .map_err(|_| "invalid --samples value")?;
    if val == 0 {
        return Err("invalid --samples value".into());
    }
    Ok(val)
}

/// CLI handler for `cargo run -p xtask -- realism [--gpu] [--demo <slug>] [--images-dir <dir>] [--no-images] [--samples <n>]`.
pub fn run_cmd(root: &Path, args: &[String]) -> Result<(), String> {
    if args.iter().any(|a| a == "--gpu") {
        let opts = parse_gpu_args(args)?;
        run_gpu_cmd(root, &opts)?;
        return Ok(());
    }
    let mut images_dir: Option<PathBuf> = Some(root.join("site/status/realism"));
    let mut samples = DEFAULT_SAMPLES;
    let mut only_demo: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--images-dir" => {
                i += 1;
                images_dir = Some(PathBuf::from(
                    args.get(i).ok_or("--images-dir needs a path")?,
                ));
            }
            "--no-images" => images_dir = None,
            "--samples" => {
                i += 1;
                samples = parse_samples_arg(args, i)?;
            }
            "--demo" => {
                i += 1;
                only_demo = Some(args.get(i).ok_or("--demo needs a slug")?.clone());
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }

    let reports = evaluate_for_report(root, images_dir.as_deref(), "realism/", samples)?;
    for r in &reports {
        if let Some(ref wanted) = only_demo {
            if r.slug != *wanted {
                continue;
            }
        }
        println!(
            "{:<20} flip={:.4} detail={:.4} stab={:.4} clipped={:.3} crushed={:.3} untextured={:.3} unlit={:.3} amb={:.3} tile={:.2} unshadowed={} floating={} luma_med={:.3} ({})",
            r.slug,
            r.flip,
            r.detail_energy.unwrap_or(0.0),
            r.temporal_stability.unwrap_or(0.0),
            r.clipped,
            r.crushed,
            r.untextured,
            r.unlit,
            r.constant_ambient,
            r.texture_repetition,
            r.lights_without_shadow,
            r.floating_objects,
            r.luminance_median,
            if r.passed { "pass" } else { "FAIL" }
        );
    }
    Ok(())
}

/// CLI handler for `cargo run -p xtask -- check-realism <floor-file> [--gpu] [--samples <n>]`.
pub fn check_cmd(root: &Path, args: &[String]) -> Result<(), String> {
    let floor_file = args
        .first()
        .ok_or("usage: check-realism <floor-file> [--gpu] [--samples <n>]")?;
    let use_gpu = args[1..].iter().any(|a| a == "--gpu");
    let gpu_opts = if use_gpu {
        Some(parse_gpu_args(&args[1..])?)
    } else {
        None
    };
    let mut samples = DEFAULT_SAMPLES;
    let mut blur_radius = 0usize;
    if !use_gpu {
        let mut i = 1;
        while i < args.len() {
            match args[i].as_str() {
                "--samples" => {
                    i += 1;
                    samples = parse_samples_arg(args, i)?;
                }
                "--blur" => {
                    i += 1;
                    blur_radius = args
                        .get(i)
                        .ok_or("--blur needs an integer radius")?
                        .parse::<usize>()
                        .map_err(|_| "invalid --blur value")?;
                }
                other => return Err(format!("unknown argument `{other}`")),
            }
            i += 1;
        }
    }

    let content =
        fs::read_to_string(floor_file).map_err(|e| format!("reading {floor_file}: {e}"))?;
    let floors = parse_floors(&content)?;
    let cache_dir = root.join("target/xtask/realism-cache");

    let mut scores = Vec::new();
    let mut demo_floors = BTreeMap::new();
    let mut gt_failures = Vec::new();
    for (slug, floor) in &floors {
        if slug.starts_with("photo-") {
            continue;
        }
        if let Some(gt_res) = check_ground_truth_floor(slug, floor) {
            if let Err(msg) = gt_res {
                gt_failures.push(msg);
            }
            continue;
        }
        let Some(demo) = build_demo(slug) else {
            return Err(format!("unknown demo `{slug}` in {floor_file}"));
        };
        let (score, _, _, _) = if let Some(ref opts) = gpu_opts {
            let spec = demo_capture_spec_from_manifest(root, slug)?
                .ok_or_else(|| format!("no GPU capture spec for demo `{slug}`"))?;
            score_demo_gpu(root, &demo, &spec, opts, Some(&cache_dir))?
        } else {
            score_scene_with_blur(
                demo.slug,
                demo.title,
                &demo.scene,
                &demo.camera,
                DEFAULT_WIDTH,
                DEFAULT_HEIGHT,
                samples,
                Some(&cache_dir),
                blur_radius,
            )
        };
        scores.push(score);
        demo_floors.insert(slug.clone(), floor.clone());
    }

    let mut all_failures = gt_failures;
    if let Err(msg) = check_floors(&demo_floors, &scores) {
        all_failures.push(msg);
    }
    if all_failures.is_empty() {
        Ok(())
    } else {
        Err(all_failures.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realism_builders::build_physics_demo;

    /// Canonical physics demo builds a populated scene with a ground plane,
    /// rigid body, lights, and finite orbit camera projection.
    #[test]
    fn build_physics_demo_creates_scene_and_orbit_camera() {
        let demo = build_physics_demo();
        assert_eq!(demo.slug, "physics");
        assert_eq!(demo.title, "Physics Engine");
        assert!(!demo.scene.nodes.is_empty());
        assert!(!demo.scene.lights.is_empty());
        assert!(demo.camera.eye().length() > 0.0);
        assert!(demo.camera.fov_y() > 0.0);
        let vp = demo.camera.view_projection(16.0 / 10.0);
        assert!(vp.m.iter().all(|v| v.is_finite()));
    }

    /// `write_demo_images` writes valid live, reference, and FLIP heatmap PNGs
    /// into the target directory and returns prefixed relative paths.
    #[test]
    fn write_demo_images_writes_pngs_and_returns_relative_paths() {
        let dir = std::env::temp_dir().join(format!(
            "simbiguity-write-demo-images-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");

        let live = RgbImage::solid(4, 4, [0.2, 0.4, 0.6]);
        let reference = RgbImage::solid(4, 4, [0.3, 0.5, 0.7]);
        let heatmap = RgbImage::solid(4, 4, [0.8, 0.1, 0.1]);

        let result = write_demo_images(&dir, "physics", "realism/", &live, &reference, &heatmap);

        let png_sig = [137u8, 80, 78, 71, 13, 10, 26, 10];
        let live_bytes = fs::read(dir.join("physics-live.png"));
        let ref_bytes = fs::read(dir.join("physics-ref.png"));
        let flip_bytes = fs::read(dir.join("physics-flip.png"));
        let _ = fs::remove_dir_all(&dir);

        let imgs = result.expect("write_demo_images should succeed");
        assert_eq!(imgs.live.as_deref(), Some("realism/physics-live.png"));
        assert_eq!(imgs.reference.as_deref(), Some("realism/physics-ref.png"));
        assert_eq!(imgs.heatmap.as_deref(), Some("realism/physics-flip.png"));
        assert!(live_bytes.expect("live png").starts_with(&png_sig));
        assert!(ref_bytes.expect("ref png").starts_with(&png_sig));
        assert!(flip_bytes.expect("flip png").starts_with(&png_sig));
    }

    /// `evaluate_for_report` validates floor files, scores every canonical
    /// demo with cached references, writes PNG artifacts when requested, and
    /// populates report entries cleanly.
    #[test]
    #[ignore = "xtask_perf"]
    fn evaluate_for_report_scores_demos_writes_images_and_checks_floors() {
        let _heavy = crate::test_support::shared_heavy_cpu();
        let root = std::env::temp_dir().join(format!(
            "simbiguity-eval-report-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let site_dir = root.join("site");
        fs::create_dir_all(&site_dir).expect("create temp site dir");

        // Malformed floor file fails fast before rendering.
        fs::write(
            site_dir.join("realism-floor.txt"),
            "walk bogus_metric 0.1\n",
        )
        .expect("write bad floor");
        assert!(evaluate_for_report(&root, None, "realism/", 1).is_err());

        // Valid floor file evaluates all canonical demos and writes PNGs.
        fs::write(site_dir.join("realism-floor.txt"), "physics flip 1.0\n")
            .expect("write valid floor");
        let images_dir = root.join("out-images");
        let reports = evaluate_for_report(&root, Some(&images_dir), "realism/", 1);
        let physics_png_exists = images_dir.join("physics-live.png").exists();
        let _ = fs::remove_dir_all(&root);

        let reports = reports.expect("evaluate_for_report should succeed");
        assert_eq!(reports.len(), CANONICAL_DEMO_SLUGS.len());
        assert!(physics_png_exists);
        let physics = reports
            .iter()
            .find(|r| r.slug == "physics")
            .expect("physics report");
        assert_eq!(physics.floor_flip, Some(1.0));
        assert!(physics.passed);
        assert_eq!(
            physics.live_image.as_deref(),
            Some("realism/physics-live.png")
        );
    }

    /// `evaluate_for_report` and `evaluate_for_report_with_gpu` fail fast on a
    /// malformed floor file and return empty results when filtering for an
    /// unmatched demo slug.
    #[test]
    fn evaluate_for_report_rejects_bad_floor_and_skips_unmatched_gpu_demo() {
        let root = std::env::temp_dir().join(format!(
            "simbiguity-eval-report-fast-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let site_dir = root.join("site");
        fs::create_dir_all(&site_dir).expect("create temp site dir");
        fs::write(
            site_dir.join("realism-floor.txt"),
            "walk bogus_metric 0.1\n",
        )
        .expect("write bad floor");
        assert!(evaluate_for_report(&root, None, "realism/", 1).is_err());

        fs::write(site_dir.join("realism-floor.txt"), "physics flip 1.0\n")
            .expect("write valid floor");
        let opts = GpuCaptureOptions {
            demo: Some("nonexistent-demo".into()),
            ..GpuCaptureOptions::default()
        };
        let rows = evaluate_for_report_with_gpu(&root, None, "realism/", 1, Some(&opts))
            .expect("unmatched demo filter succeeds with empty list");
        assert!(rows.is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
