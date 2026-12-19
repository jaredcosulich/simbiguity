//! CLI handler for `cargo run -p xtask -- reference <demo> ...`, supporting
//! both native CPU path-traced references and headless WebGPU `SBF3` float
//! references.

use std::fs;
use std::path::{Path, PathBuf};

use simbiguity_reference::FloatImage;

use crate::realism::{flip, DEFAULT_HEIGHT, DEFAULT_SAMPLES, DEFAULT_WIDTH};
use crate::realism_builders::{build_demo, CANONICAL_DEMO_SLUGS};
use crate::realism_demos::parse_samples_arg;
use crate::realism_gpu::{render_webgpu_reference_image, GpuCaptureOptions};
use crate::realism_image::colorize_heatmap;
use crate::realism_render::{render_live, render_reference_with_seed};

struct ReferenceArgs {
    out_path: PathBuf,
    float_out: Option<PathBuf>,
    width: u32,
    height: u32,
    samples: u32,
    seed: u64,
    compare: bool,
    convergence: bool,
    webgpu: bool,
}

impl ReferenceArgs {
    fn parse(root: &Path, slug: &str, args: &[String]) -> Result<Self, String> {
        let mut parsed = Self {
            out_path: root
                .join("target/xtask/reference")
                .join(format!("{slug}-ref.png")),
            float_out: None,
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            samples: DEFAULT_SAMPLES,
            seed: 0,
            compare: false,
            convergence: false,
            webgpu: false,
        };
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--out" => {
                    i += 1;
                    parsed.out_path = PathBuf::from(args.get(i).ok_or("--out needs a path")?);
                }
                "--float-out" => {
                    i += 1;
                    parsed.float_out = Some(PathBuf::from(
                        args.get(i).ok_or("--float-out needs a path")?,
                    ));
                }
                "--width" => {
                    i += 1;
                    parsed.width =
                        parse_samples_arg(args, i).map_err(|_| "invalid --width value")?;
                }
                "--height" => {
                    i += 1;
                    parsed.height =
                        parse_samples_arg(args, i).map_err(|_| "invalid --height value")?;
                }
                "--samples" => {
                    i += 1;
                    parsed.samples = parse_samples_arg(args, i)?;
                }
                "--seed" => {
                    i += 1;
                    parsed.seed = args
                        .get(i)
                        .ok_or("--seed needs an integer")?
                        .parse::<u64>()
                        .map_err(|_| "invalid --seed value")?;
                }
                "--compare" => parsed.compare = true,
                "--convergence" => parsed.convergence = true,
                "--webgpu" => parsed.webgpu = true,
                other => return Err(format!("unknown argument `{other}`")),
            }
            i += 1;
        }
        Ok(parsed)
    }
}

/// CLI handler for `cargo run -p xtask -- reference <demo> [--out <path>] [--float-out <path>] [--width <w>] [--height <h>] [--samples <n>] [--seed <seed>] [--compare] [--webgpu]`.
pub fn reference_cmd(root: &Path, args: &[String]) -> Result<(), String> {
    let demo_slug = args.first().ok_or(
        "usage: reference <demo> [--out <path>] [--float-out <path>] [--width <w>] [--height <h>] [--samples <n>] [--seed <n>] [--compare] [--webgpu]",
    )?;
    let demo = build_demo(demo_slug).ok_or_else(|| {
        format!(
            "unknown demo `{demo_slug}` (known: {}, gallery)",
            CANONICAL_DEMO_SLUGS.join(", ")
        )
    })?;
    let opts = ReferenceArgs::parse(root, demo.slug, &args[1..])?;

    let start = std::time::Instant::now();
    let (float_img, reference) = if opts.webgpu {
        let gpu_opts = GpuCaptureOptions {
            width: opts.width,
            height: opts.height,
            samples: opts.samples,
            seed: opts.seed,
            ..GpuCaptureOptions::default()
        };
        let (fimg, srgb) =
            render_webgpu_reference_image(root, demo.slug, &demo.scene, &demo.camera, &gpu_opts)?;
        (Some(fimg), srgb)
    } else {
        let srgb = render_reference_with_seed(
            &demo.scene,
            &demo.camera,
            opts.width,
            opts.height,
            opts.samples,
            opts.seed,
        );
        let fimg = opts.float_out.as_ref().map(|_| FloatImage {
            width: opts.width,
            height: opts.height,
            exposure_scale: 1.0,
            pixels: srgb
                .pixels
                .iter()
                .map(|p| {
                    [
                        simbiguity_reference::srgb_to_linear(p[0]) as f32,
                        simbiguity_reference::srgb_to_linear(p[1]) as f32,
                        simbiguity_reference::srgb_to_linear(p[2]) as f32,
                    ]
                })
                .collect(),
        });
        (fimg, srgb)
    };
    if let Some(parent) = opts.out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("creating {}: {e}", parent.display()))?;
        }
    }
    fs::write(&opts.out_path, reference.encode_png())
        .map_err(|e| format!("writing {}: {e}", opts.out_path.display()))?;
    if let (Some(fp), Some(fimg)) = (opts.float_out.as_ref(), float_img.as_ref()) {
        fs::write(fp, fimg.encode_sbf3()).map_err(|e| format!("writing {}: {e}", fp.display()))?;
    }

    let elapsed = start.elapsed().as_secs_f64();
    if opts.compare {
        let (live, _) = render_live(&demo.scene, &demo.camera, opts.width, opts.height);
        let (flip_mean, heatmap_vals) = flip(&reference, &live);
        let heatmap = colorize_heatmap(&heatmap_vals, opts.width, opts.height);
        let dir = opts.out_path.parent().unwrap_or_else(|| Path::new("."));
        fs::write(
            dir.join(format!("{}-live.png", demo.slug)),
            live.encode_png(),
        )
        .map_err(|e| format!("writing live png: {e}"))?;
        fs::write(
            dir.join(format!("{}-flip.png", demo.slug)),
            heatmap.encode_png(),
        )
        .map_err(|e| format!("writing flip png: {e}"))?;
        println!(
            "reference: {} ({}x{}, {} spp, seed {}) -> {} (flip={:.4}, {:.2}s)",
            demo.slug,
            opts.width,
            opts.height,
            opts.samples,
            opts.seed,
            opts.out_path.display(),
            flip_mean,
            elapsed
        );
    } else {
        println!(
            "reference: {} ({}x{}, {} spp, seed {}) -> {} ({:.2}s)",
            demo.slug,
            opts.width,
            opts.height,
            opts.samples,
            opts.seed,
            opts.out_path.display(),
            elapsed
        );
    }
    if opts.convergence {
        let reference_b = render_reference_with_seed(
            &demo.scene,
            &demo.camera,
            opts.width,
            opts.height,
            opts.samples,
            opts.seed.wrapping_add(1),
        );
        let (conv_flip, _) = flip(&reference, &reference_b);
        println!(
            "convergence: {} ({}x{}, {} spp, seed {} vs {}) flip={:.5}",
            demo.slug,
            opts.width,
            opts.height,
            opts.samples,
            opts.seed,
            opts.seed.wrapping_add(1),
            conv_flip
        );
    }
    Ok(())
}
