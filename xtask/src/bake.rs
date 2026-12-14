//! Offline per-light path-traced room baker (`cargo run -p xtask -- bake`).
//!
//! Bakes per-light diffuse lightmaps, parallax-corrected GGX reflection probes,
//! and a movable-object irradiance volume into compact `.sbbake` assets, and
//! optionally scores Live Probes vs Baked Lightmaps against the path-traced
//! reference with FLIP and writes side-by-side comparison PNGs.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use simbiguity_reference::{
    colorize_heatmap, flip, render_live, render_reference_cached, DEFAULT_HEIGHT, DEFAULT_WIDTH,
};
use simbiguity_render::{bake_scene, BakeConfig};
use simbiguity_render_wasm::flagship::FlagshipView;
use simbiguity_render_wasm::flagship_scene::{FlagshipPreset, FlagshipViewMode, DEFAULT_SEED};

struct BakeCliArgs {
    preset_arg: String,
    out_arg: Option<PathBuf>,
    config: BakeConfig,
    compare: bool,
    score_only: bool,
    ref_samples: u32,
    png_scale: u32,
}

impl BakeCliArgs {
    fn parse(args: &[String]) -> Result<Self, String> {
        let demo = args
            .first()
            .map(String::as_str)
            .ok_or("usage: bake <flagship-room> [--preset <noon|lamplight|all>] [--out <dir-or-file>] [--resolution <N>] [--samples <N>] [--seed <S>] [--compare]")?;
        if demo != "flagship-room" {
            return Err(format!(
                "unknown bake demo `{demo}` (supported: flagship-room)"
            ));
        }
        let mut parsed = Self {
            preset_arg: String::from("all"),
            out_arg: None,
            config: BakeConfig::default(),
            compare: false,
            score_only: false,
            ref_samples: 32,
            png_scale: 1,
        };
        let mut i = 1usize;
        while i < args.len() {
            match args[i].as_str() {
                "--preset" => {
                    i += 1;
                    parsed.preset_arg = args.get(i).ok_or("--preset needs a value")?.clone();
                }
                "--out" => {
                    i += 1;
                    parsed.out_arg = Some(PathBuf::from(args.get(i).ok_or("--out needs a path")?));
                }
                "--resolution" => {
                    i += 1;
                    parsed.config.atlas_resolution = args
                        .get(i)
                        .ok_or("--resolution needs a number")?
                        .parse::<u32>()
                        .map_err(|_| "invalid --resolution")?;
                }
                "--samples" => {
                    i += 1;
                    parsed.config.samples_per_texel = args
                        .get(i)
                        .ok_or("--samples needs a number")?
                        .parse::<u32>()
                        .map_err(|_| "invalid --samples")?;
                }
                "--ref-samples" => {
                    i += 1;
                    parsed.ref_samples = args
                        .get(i)
                        .ok_or("--ref-samples needs a number")?
                        .parse::<u32>()
                        .map_err(|_| "invalid --ref-samples")?;
                }
                "--png-scale" => {
                    i += 1;
                    parsed.png_scale = args
                        .get(i)
                        .ok_or("--png-scale needs a number")?
                        .parse::<u32>()
                        .map_err(|_| "invalid --png-scale")?
                        .clamp(1, 4);
                }
                "--seed" => {
                    i += 1;
                    parsed.config.seed = args
                        .get(i)
                        .ok_or("--seed needs a number")?
                        .parse::<u64>()
                        .map_err(|_| "invalid --seed")?;
                }
                "--compare" => parsed.compare = true,
                "--score-only" => {
                    parsed.compare = true;
                    parsed.score_only = true;
                }
                other => return Err(format!("unknown argument `{other}`")),
            }
            i += 1;
        }
        Ok(parsed)
    }

    fn presets(&self) -> Result<Vec<(&'static str, FlagshipPreset)>, String> {
        match self.preset_arg.as_str() {
            "noon" => Ok(vec![("noon", FlagshipPreset::Noon)]),
            "lamplight" => Ok(vec![("lamplight", FlagshipPreset::Lamplight)]),
            "all" => Ok(vec![
                ("noon", FlagshipPreset::Noon),
                ("lamplight", FlagshipPreset::Lamplight),
            ]),
            other => Err(format!(
                "unknown preset `{other}` (expected noon, lamplight, or all)"
            )),
        }
    }
}

/// Runs `cargo run -p xtask -- bake <demo> [options]`.
pub fn run(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let cli = BakeCliArgs::parse(args)?;
    let presets = cli.presets()?;
    let ref_dir = repo_root.join("site/demos/flagship-room/ref");
    fs::create_dir_all(&ref_dir).map_err(|e| format!("creating {}: {e}", ref_dir.display()))?;
    for (slug, preset) in presets {
        run_preset(repo_root, &ref_dir, &cli, slug, preset)?;
    }
    Ok(())
}

fn run_preset(
    repo_root: &Path,
    ref_dir: &Path,
    cli: &BakeCliArgs,
    slug: &str,
    preset: FlagshipPreset,
) -> Result<(), String> {
    let t0 = Instant::now();
    let mut view = FlagshipView::new(preset, FlagshipViewMode::Room, DEFAULT_SEED);
    let ref_cache = repo_root.join("target/bake-ref-cache");
    let baseline = if cli.compare {
        let (live, _) = render_live(
            &view.room.scene,
            &view.camera,
            DEFAULT_WIDTH,
            DEFAULT_HEIGHT,
        );
        let reference = render_reference_cached(
            &view.room.scene,
            &view.camera,
            DEFAULT_WIDTH,
            DEFAULT_HEIGHT,
            cli.ref_samples,
            Some(ref_cache.as_path()),
        );
        Some((live, reference))
    } else {
        None
    };

    let out_path = match &cli.out_arg {
        Some(p) if presets_len_is_one(&cli.preset_arg) => p.clone(),
        Some(p) => p.join(format!("flagship-room-{slug}.sbbake")),
        None => ref_dir.join(format!("flagship-room-{slug}.sbbake")),
    };

    let baked = load_or_bake_asset(&mut view, cli, slug, &out_path, t0)?;
    if let Some((live, reference)) = baseline {
        score_and_write_compare(
            &mut view, baked, live, reference, preset, cli, &ref_cache, ref_dir,
        )?;
    }
    Ok(())
}

fn load_or_bake_asset(
    view: &mut FlagshipView,
    cli: &BakeCliArgs,
    slug: &str,
    out_path: &Path,
    t0: Instant,
) -> Result<simbiguity_render::BakedLight, String> {
    if cli.score_only {
        let bytes =
            fs::read(out_path).map_err(|e| format!("reading {}: {e}", out_path.display()))?;
        let b = simbiguity_render::BakedLight::from_bytes(&bytes)
            .map_err(|e| format!("decoding {}: {e}", out_path.display()))?;
        simbiguity_render::prepare_scene_for_bake(&mut view.room.scene, b.atlas_config());
        eprintln!(
            "loaded flagship-room ({slug}): {} light(s), {}x{} atlas, {:.2} MB <- {}",
            b.light_count,
            b.lm_width,
            b.lm_height,
            bytes.len() as f64 / (1024.0 * 1024.0),
            out_path.display(),
        );
        return Ok(b);
    }
    let (b, stats) = bake_scene(&mut view.room.scene, cli.config);
    let bytes = b.to_bytes();
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("creating {}: {e}", parent.display()))?;
    }
    fs::write(out_path, &bytes).map_err(|e| format!("writing {}: {e}", out_path.display()))?;
    eprintln!(
        "bake flagship-room ({slug}): {} light(s), {}x{} atlas ({} charts, {:.1} texels/m, {:.0}% occ), {:.2} MB -> {} ({:.1}s)",
        b.light_count,
        b.lm_width,
        b.lm_height,
        stats.chart_count,
        stats.texels_per_metre,
        stats.occupancy * 100.0,
        bytes.len() as f64 / (1024.0 * 1024.0),
        out_path.display(),
        t0.elapsed().as_secs_f64()
    );
    Ok(b)
}

#[allow(clippy::too_many_arguments)]
fn score_and_write_compare(
    view: &mut FlagshipView,
    baked: simbiguity_render::BakedLight,
    live: simbiguity_reference::RgbImage,
    reference: simbiguity_reference::RgbImage,
    preset: FlagshipPreset,
    cli: &BakeCliArgs,
    ref_cache: &Path,
    ref_dir: &Path,
) -> Result<(), String> {
    view.room.scene.baked_light = Some(baked);
    let (baked_img, _) = render_live(
        &view.room.scene,
        &view.camera,
        DEFAULT_WIDTH,
        DEFAULT_HEIGHT,
    );
    let (live_flip, _) = flip(&reference, &live);
    let (baked_flip, baked_map) = flip(&reference, &baked_img);
    let baked_heat = colorize_heatmap(&baked_map, DEFAULT_WIDTH, DEFAULT_HEIGHT);
    eprintln!(
        "  FLIP vs path-traced ref ({} spp): live probes = {live_flip:.4}, baked = {baked_flip:.4}",
        cli.ref_samples
    );
    if preset != FlagshipPreset::Noon {
        return Ok(());
    }
    let (png_live, png_baked, png_ref, png_heat) = if cli.png_scale > 1 {
        let pw = DEFAULT_WIDTH * cli.png_scale;
        let ph = DEFAULT_HEIGHT * cli.png_scale;
        let saved = view.room.scene.baked_light.take();
        let (l_hi, _) = render_live(&view.room.scene, &view.camera, pw, ph);
        view.room.scene.baked_light = saved;
        let (b_hi, _) = render_live(&view.room.scene, &view.camera, pw, ph);
        let r_hi = render_reference_cached(
            &view.room.scene,
            &view.camera,
            pw,
            ph,
            cli.ref_samples.min(64),
            Some(ref_cache),
        );
        let (_, hm_hi) = flip(&r_hi, &b_hi);
        (l_hi, b_hi, r_hi, colorize_heatmap(&hm_hi, pw, ph))
    } else {
        (live, baked_img, reference, baked_heat)
    };
    fs::write(
        ref_dir.join("flagship-room-live.png"),
        png_live.encode_png(),
    )
    .map_err(|e| format!("writing live png: {e}"))?;
    fs::write(
        ref_dir.join("flagship-room-baked.png"),
        png_baked.encode_png(),
    )
    .map_err(|e| format!("writing baked png: {e}"))?;
    fs::write(ref_dir.join("flagship-room-ref.png"), png_ref.encode_png())
        .map_err(|e| format!("writing ref png: {e}"))?;
    fs::write(
        ref_dir.join("flagship-room-flip.png"),
        png_heat.encode_png(),
    )
    .map_err(|e| format!("writing flip png: {e}"))?;
    Ok(())
}

fn presets_len_is_one(preset_arg: &str) -> bool {
    preset_arg != "all"
}

#[cfg(test)]
mod tests {
    use super::presets_len_is_one;

    /// `xtask bake --out <path>` writes to exactly that file when one preset
    /// is baked (`--preset evening`), but treats it as a folder when
    /// `--preset all` bakes several, so the presets don't overwrite each
    /// other.
    #[test]
    fn out_is_a_file_for_one_preset_and_a_folder_for_all() {
        assert!(presets_len_is_one("evening"));
        assert!(!presets_len_is_one("all"));
    }
}
