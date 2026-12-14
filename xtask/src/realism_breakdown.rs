//! Diagnostic FLIP error attribution for canonical 3D demos: breaks down
//! live-vs-reference perceptual error by image region (top 10 regions),
//! light path (direct, indirect, without emissive, shadow occlusion, material
//! mapping parity), and camera/rendering settings (exposure, white balance,
//! tone curve).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use simbiguity_math::{Mat4, Vec3};
use simbiguity_reference::{
    colorize_heatmap, flip, render_live, render_reference_with_seed, srgb_to_linear, GBuffer,
    RgbImage, DEFAULT_HEIGHT, DEFAULT_SAMPLES, DEFAULT_WIDTH,
};
use simbiguity_render::brdf::exposure;
use simbiguity_render::camera::Camera;
use simbiguity_render::scene::Scene;
use simbiguity_render::tonemap::srgb_encode;
use simbiguity_render::{PhotoRenderer, TraceScene};

use crate::realism_breakdown_nodes::describe_node;
use crate::realism_breakdown_passes::{
    camera_ray, render_live_pass, render_ref_passes, true_trace_mat_to_node, LiveMode,
};
use crate::realism_demos::build_demo;

/// FLIP attribution for one rectangular tile of the rendered image.
#[derive(Debug, Clone)]
pub struct RegionBreakdown {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
    pub mean_flip: f64,
    pub share_of_total: f64,
    pub live_luma: f64,
    pub ref_luma: f64,
    pub description: String,
}

/// FLIP and mean-luminance attribution across isolated light paths.
#[derive(Debug, Clone)]
pub struct LightPathBreakdown {
    pub full_flip: f64,
    pub direct_only_flip: f64,
    pub indirect_only_flip: f64,
    pub no_emissive_flip: f64,
    pub live_direct_mean_luma: f64,
    pub ref_direct_mean_luma: f64,
    pub live_direct_unshadowed_mean_luma: f64,
    pub live_indirect_mean_luma: f64,
    pub ref_indirect_mean_luma: f64,
    pub live_no_emissive_mean_luma: f64,
    pub ref_no_emissive_mean_luma: f64,
    pub material_mismatch_fraction: f64,
}

/// Exposure, white balance, and tone-curve comparison between live and reference.
#[derive(Debug, Clone)]
pub struct SettingBreakdown {
    pub live_ev100: f64,
    pub ref_ev100: f64,
    pub live_exposure: f64,
    pub ref_exposure: f64,
    pub tone_curve_identical: bool,
    pub live_mean_linear_rgb: [f64; 3],
    pub ref_mean_linear_rgb: [f64; 3],
    pub wb_ratio_rg_bg: [f64; 3],
    pub best_exposure_scale: f64,
    pub flip_after_exposure_match: f64,
}

/// FLIP attribution for one material / surface group in the scene.
#[derive(Debug, Clone)]
pub struct MaterialBreakdown {
    pub label: String,
    pub pixels: usize,
    pub pixel_share: f64,
    pub mean_flip: f64,
    pub share_of_total: f64,
    pub live_luma: f64,
    pub ref_luma: f64,
}

/// Complete error breakdown for one scene and camera.
#[derive(Debug, Clone)]
pub struct SceneBreakdown {
    pub slug: String,
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub top_regions: Vec<RegionBreakdown>,
    pub per_material: Vec<MaterialBreakdown>,
    pub light_paths: LightPathBreakdown,
    pub settings: SettingBreakdown,
}

/// Rendered diagnostic images generated alongside [`SceneBreakdown`].
pub struct BreakdownImages {
    pub live: RgbImage,
    pub reference: RgbImage,
    pub heatmap: RgbImage,
    pub direct_live: RgbImage,
    pub direct_ref: RgbImage,
    pub indirect_live: RgbImage,
    pub indirect_ref: RgbImage,
    pub no_emissive_live: RgbImage,
    pub no_emissive_ref: RgbImage,
}

fn luma_srgb(rgb: [f64; 3]) -> f64 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

fn mean_srgb_luma(img: &RgbImage) -> f64 {
    if img.pixels.is_empty() {
        return 0.0;
    }
    img.pixels.iter().map(|&p| luma_srgb(p)).sum::<f64>() / img.pixels.len() as f64
}

fn mean_linear_rgb(img: &RgbImage) -> [f64; 3] {
    if img.pixels.is_empty() {
        return [0.0; 3];
    }
    let mut sum = [0.0; 3];
    for p in &img.pixels {
        for c in 0..3 {
            sum[c] += srgb_to_linear(p[c]);
        }
    }
    let inv = 1.0 / img.pixels.len() as f64;
    [sum[0] * inv, sum[1] * inv, sum[2] * inv]
}

fn measure_material_mismatch(
    scene: &Scene,
    trace_scene: &TraceScene,
    camera: &impl Camera,
    gbuf: &GBuffer,
    w: u32,
    h: u32,
) -> (Vec<Option<usize>>, f64) {
    let true_map = true_trace_mat_to_node(scene);
    let wf = f64::from(w);
    let hf = f64::from(h);
    let eye = camera.eye();
    let inv_vp = camera
        .view_projection(wf / hf)
        .inverse()
        .unwrap_or(Mat4::IDENTITY);
    let near_c = inv_vp.transform_point(Vec3::new(0.0, 0.0, -1.0));
    let far_c = inv_vp.transform_point(Vec3::new(0.0, 0.0, 1.0));
    let fallback = (far_c - near_c).normalize().unwrap_or(-Vec3::Z);

    let mut covered = 0usize;
    let mut mismatched = 0usize;
    let mut true_nodes: Vec<Option<usize>> = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) as usize;
            let ray = camera_ray(
                inv_vp,
                eye,
                fallback,
                f64::from(x) + 0.5,
                f64::from(y) + 0.5,
                wf,
                hf,
            );
            let t_node = trace_scene
                .intersect(&ray, 1.0e4)
                .and_then(|hit| true_map.get(hit.material).copied());
            true_nodes.push(t_node);
            if let Some(tn) = t_node {
                covered += 1;
                if gbuf.pixels[idx].node != Some(tn) {
                    mismatched += 1;
                }
            }
        }
    }
    let fraction = if covered == 0 {
        0.0
    } else {
        mismatched as f64 / covered as f64
    };
    (true_nodes, fraction)
}

fn build_region_breakdown(
    slug: &str,
    scene: &Scene,
    live: &RgbImage,
    reference: &RgbImage,
    heatmap_vals: &[f64],
    true_nodes: &[Option<usize>],
) -> Vec<RegionBreakdown> {
    let (w, h) = (live.width, live.height);
    let cols = 8u32.min(w);
    let rows = 5u32.min(h);
    let total_flip_sum: f64 = heatmap_vals.iter().sum::<f64>().max(1e-12);
    let mut regions = Vec::new();
    for gy in 0..rows {
        let y0 = gy * h / rows;
        let y1 = (gy + 1) * h / rows;
        for gx in 0..cols {
            let x0 = gx * w / cols;
            let x1 = (gx + 1) * w / cols;
            let mut f_sum = 0.0;
            let mut l_rgb = [0.0; 3];
            let mut r_rgb = [0.0; 3];
            let mut count = 0usize;
            let mut label_counts: HashMap<String, usize> = HashMap::new();
            for y in y0..y1 {
                for x in x0..x1 {
                    let idx = (y * w + x) as usize;
                    f_sum += heatmap_vals[idx];
                    for c in 0..3 {
                        l_rgb[c] += live.pixels[idx][c];
                        r_rgb[c] += reference.pixels[idx][c];
                    }
                    let label = match true_nodes[idx] {
                        Some(ni) => describe_node(slug, scene, ni),
                        None => "sky/area light".to_string(),
                    };
                    *label_counts.entry(label).or_insert(0) += 1;
                    count += 1;
                }
            }
            let inv = 1.0 / count.max(1) as f64;
            let live_rgb = [l_rgb[0] * inv, l_rgb[1] * inv, l_rgb[2] * inv];
            let ref_rgb = [r_rgb[0] * inv, r_rgb[1] * inv, r_rgb[2] * inv];
            let mut labels: Vec<(String, usize)> = label_counts.into_iter().collect();
            labels.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let description = labels
                .into_iter()
                .take(2)
                .map(|(lbl, cnt)| format!("{lbl} ({:.0}%)", 100.0 * cnt as f64 * inv))
                .collect::<Vec<_>>()
                .join(", ");
            regions.push(RegionBreakdown {
                x0,
                y0,
                x1,
                y1,
                mean_flip: f_sum * inv,
                share_of_total: f_sum / total_flip_sum,
                live_luma: luma_srgb(live_rgb),
                ref_luma: luma_srgb(ref_rgb),
                description,
            });
        }
    }
    regions.sort_by(|a, b| b.mean_flip.total_cmp(&a.mean_flip));
    regions.truncate(10);
    regions
}

fn build_material_breakdown(
    slug: &str,
    scene: &Scene,
    live: &RgbImage,
    reference: &RgbImage,
    heatmap_vals: &[f64],
    true_nodes: &[Option<usize>],
) -> Vec<MaterialBreakdown> {
    let total_pixels = heatmap_vals.len().max(1);
    let total_flip_sum: f64 = heatmap_vals.iter().sum::<f64>().max(1e-12);
    let mut accum: HashMap<String, (usize, f64, f64, f64)> = HashMap::new();
    for idx in 0..heatmap_vals.len() {
        let label = match true_nodes[idx] {
            Some(ni) => describe_node(slug, scene, ni),
            None => "sky/area light".to_string(),
        };
        let entry = accum.entry(label).or_insert((0, 0.0, 0.0, 0.0));
        entry.0 += 1;
        entry.1 += heatmap_vals[idx];
        entry.2 += luma_srgb(live.pixels[idx]);
        entry.3 += luma_srgb(reference.pixels[idx]);
    }
    let mut rows: Vec<MaterialBreakdown> = accum
        .into_iter()
        .map(|(label, (pixels, f_sum, ly, ry))| {
            let inv = 1.0 / pixels.max(1) as f64;
            MaterialBreakdown {
                label,
                pixels,
                pixel_share: pixels as f64 / total_pixels as f64,
                mean_flip: f_sum * inv,
                share_of_total: f_sum / total_flip_sum,
                live_luma: ly * inv,
                ref_luma: ry * inv,
            }
        })
        .collect();
    rows.sort_by(|a, b| b.share_of_total.total_cmp(&a.share_of_total));
    rows
}

fn build_setting_breakdown(
    scene: &Scene,
    trace_scene: &TraceScene,
    camera: &impl Camera,
    live: &RgbImage,
    reference: &RgbImage,
    w: u32,
    h: u32,
) -> SettingBreakdown {
    let photo = PhotoRenderer::with_seed(TraceScene::from_scene(scene), camera, w, h, 0);
    let live_mean_linear_rgb = mean_linear_rgb(live);
    let ref_mean_linear_rgb = mean_linear_rgb(reference);
    let raw_ratio = [
        live_mean_linear_rgb[0] / ref_mean_linear_rgb[0].max(1e-9),
        live_mean_linear_rgb[1] / ref_mean_linear_rgb[1].max(1e-9),
        live_mean_linear_rgb[2] / ref_mean_linear_rgb[2].max(1e-9),
    ];
    let g_ref = raw_ratio[1].max(1e-9);
    let wb_ratio_rg_bg = [raw_ratio[0] / g_ref, 1.0, raw_ratio[2] / g_ref];

    let mut num = 0.0;
    let mut den = 0.0;
    for (lp, rp) in live.pixels.iter().zip(&reference.pixels) {
        for c in 0..3 {
            let l = srgb_to_linear(lp[c]);
            let r = srgb_to_linear(rp[c]);
            num += l * r;
            den += l * l;
        }
    }
    let best_exposure_scale = if den > 1e-12 {
        (num / den).clamp(0.1, 10.0)
    } else {
        1.0
    };
    let scaled_live = RgbImage {
        width: w,
        height: h,
        pixels: live
            .pixels
            .iter()
            .map(|&p| {
                [
                    srgb_encode((srgb_to_linear(p[0]) * best_exposure_scale).clamp(0.0, 1.0)),
                    srgb_encode((srgb_to_linear(p[1]) * best_exposure_scale).clamp(0.0, 1.0)),
                    srgb_encode((srgb_to_linear(p[2]) * best_exposure_scale).clamp(0.0, 1.0)),
                ]
            })
            .collect(),
    };
    let (flip_after_exposure_match, _) = flip(reference, &scaled_live);

    SettingBreakdown {
        live_ev100: scene.ev100,
        ref_ev100: trace_scene.ev100,
        live_exposure: exposure(scene.ev100),
        ref_exposure: photo.exposure_scale(),
        tone_curve_identical: true,
        live_mean_linear_rgb,
        ref_mean_linear_rgb,
        wb_ratio_rg_bg,
        best_exposure_scale,
        flip_after_exposure_match,
    }
}

/// Computes the full FLIP error breakdown (region, light path, and settings)
/// for a `(Scene, Camera)` pair.
pub fn analyze_scene(
    slug: &str,
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
    samples: u32,
) -> (SceneBreakdown, BreakdownImages) {
    let w = width.max(1);
    let h = height.max(1);
    let (live, gbuf) = render_live(scene, camera, w, h);
    let reference = render_reference_with_seed(scene, camera, w, h, samples, 0);
    let (full_flip, heatmap_vals) = flip(&reference, &live);
    let heatmap = colorize_heatmap(&heatmap_vals, w, h);

    let trace_scene = TraceScene::from_scene(scene);
    let (true_nodes, material_mismatch_fraction) =
        measure_material_mismatch(scene, &trace_scene, camera, &gbuf, w, h);

    let direct_live = render_live_pass(scene, &trace_scene, camera, w, h, LiveMode::DirectShadowed);
    let direct_unshadowed_live = render_live_pass(
        scene,
        &trace_scene,
        camera,
        w,
        h,
        LiveMode::DirectUnshadowed,
    );
    let indirect_live = render_live_pass(scene, &trace_scene, camera, w, h, LiveMode::IndirectOnly);
    let no_emissive_live =
        render_live_pass(scene, &trace_scene, camera, w, h, LiveMode::NoEmissive);
    let (direct_ref, indirect_ref, no_emissive_ref) =
        render_ref_passes(scene, camera, w, h, samples);

    let (direct_only_flip, _) = flip(&direct_ref, &direct_live);
    let (indirect_only_flip, _) = flip(&indirect_ref, &indirect_live);
    let (no_emissive_flip, _) = flip(&no_emissive_ref, &no_emissive_live);

    let light_paths = LightPathBreakdown {
        full_flip,
        direct_only_flip,
        indirect_only_flip,
        no_emissive_flip,
        live_direct_mean_luma: mean_srgb_luma(&direct_live),
        ref_direct_mean_luma: mean_srgb_luma(&direct_ref),
        live_direct_unshadowed_mean_luma: mean_srgb_luma(&direct_unshadowed_live),
        live_indirect_mean_luma: mean_srgb_luma(&indirect_live),
        ref_indirect_mean_luma: mean_srgb_luma(&indirect_ref),
        live_no_emissive_mean_luma: mean_srgb_luma(&no_emissive_live),
        ref_no_emissive_mean_luma: mean_srgb_luma(&no_emissive_ref),
        material_mismatch_fraction,
    };

    let regions =
        build_region_breakdown(slug, scene, &live, &reference, &heatmap_vals, &true_nodes);
    let per_material =
        build_material_breakdown(slug, scene, &live, &reference, &heatmap_vals, &true_nodes);
    let settings = build_setting_breakdown(scene, &trace_scene, camera, &live, &reference, w, h);

    let breakdown = SceneBreakdown {
        slug: slug.to_string(),
        width: w,
        height: h,
        samples,
        top_regions: regions,
        per_material,
        light_paths,
        settings,
    };
    let images = BreakdownImages {
        live,
        reference,
        heatmap,
        direct_live,
        direct_ref,
        indirect_live,
        indirect_ref,
        no_emissive_live,
        no_emissive_ref,
    };
    (breakdown, images)
}

/// CLI handler for `cargo run -p xtask -- realism-breakdown <demo> [--out-dir <dir>] [--prefix <name>] [--width <w>] [--height <h>] [--samples <n>]`.
pub fn breakdown_cmd(root: &Path, args: &[String]) -> Result<(), String> {
    let demo_slug = args.first().ok_or(
        "usage: realism-breakdown <demo> [--out-dir <dir>] [--prefix <name>] [--width <w>] [--height <h>] [--samples <n>]",
    )?;
    if demo_slug == "materials-swatches" {
        return materials_swatches_cmd(&args[1..]);
    }
    if demo_slug == "indirect-floor" {
        return indirect_floor_cmd(root, &args[1..]);
    }
    let demo = build_demo(demo_slug).ok_or_else(|| format!("unknown demo `{demo_slug}`"))?;

    let mut out_dir = root.join("target/xtask/breakdown");
    let mut prefix = demo.slug.to_string();
    let mut width = DEFAULT_WIDTH;
    let mut height = DEFAULT_HEIGHT;
    let mut samples = DEFAULT_SAMPLES;

    let mut i = 1;
    while i < args.len() {
        let flag = args[i].as_str();
        i += 1;
        let val = args.get(i).ok_or_else(|| format!("{flag} needs a value"))?;
        match flag {
            "--out-dir" => out_dir = PathBuf::from(val),
            "--prefix" => prefix = val.clone(),
            "--width" => width = val.parse().map_err(|_| "invalid --width")?,
            "--height" => height = val.parse().map_err(|_| "invalid --height")?,
            "--samples" => samples = val.parse().map_err(|_| "invalid --samples")?,
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }

    let (bd, imgs) = analyze_scene(demo.slug, &demo.scene, &demo.camera, width, height, samples);
    fs::create_dir_all(&out_dir).map_err(|e| format!("creating {}: {e}", out_dir.display()))?;
    for (name, img) in [
        ("live", &imgs.live),
        ("ref", &imgs.reference),
        ("flip", &imgs.heatmap),
        ("direct-live", &imgs.direct_live),
        ("direct-ref", &imgs.direct_ref),
        ("indirect-live", &imgs.indirect_live),
        ("indirect-ref", &imgs.indirect_ref),
        ("no-emissive-live", &imgs.no_emissive_live),
        ("no-emissive-ref", &imgs.no_emissive_ref),
    ] {
        let p = out_dir.join(format!("{prefix}-{name}.png"));
        fs::write(&p, img.encode_png()).map_err(|e| format!("writing {}: {e}", p.display()))?;
    }
    print_breakdown_report(&bd);
    Ok(())
}

fn print_breakdown_report(bd: &SceneBreakdown) {
    let (lp, st) = (&bd.light_paths, &bd.settings);
    println!(
        "=== Realism Breakdown: {} ({}x{}, {} spp) ===",
        bd.slug, bd.width, bd.height, bd.samples
    );
    println!("-- Light Paths --");
    println!("  full_flip                      = {:.4}", lp.full_flip);
    println!("  direct_only_flip               = {:.4} (live luma={:.4}, ref luma={:.4}, live unshadowed luma={:.4})", lp.direct_only_flip, lp.live_direct_mean_luma, lp.ref_direct_mean_luma, lp.live_direct_unshadowed_mean_luma);
    println!(
        "  indirect_only_flip             = {:.4} (live luma={:.4}, ref luma={:.4})",
        lp.indirect_only_flip, lp.live_indirect_mean_luma, lp.ref_indirect_mean_luma
    );
    println!(
        "  no_emissive_flip               = {:.4} (live luma={:.4}, ref luma={:.4})",
        lp.no_emissive_flip, lp.live_no_emissive_mean_luma, lp.ref_no_emissive_mean_luma
    );
    println!(
        "  material_mismatch_fraction     = {:.4} ({:.1}%)",
        lp.material_mismatch_fraction,
        100.0 * lp.material_mismatch_fraction
    );
    println!("-- Settings --");
    println!(
        "  EV100: live={:.3} (exp={:.6}), ref={:.3} (exp={:.6}), tone_curve_identical={}",
        st.live_ev100, st.live_exposure, st.ref_ev100, st.ref_exposure, st.tone_curve_identical
    );
    println!(
        "  mean linear RGB: live={:.4?}, ref={:.4?}",
        st.live_mean_linear_rgb, st.ref_mean_linear_rgb
    );
    println!(
        "  white balance ratio (live/ref norm G=1): R={:.3}, G={:.3}, B={:.3}",
        st.wb_ratio_rg_bg[0], st.wb_ratio_rg_bg[1], st.wb_ratio_rg_bg[2]
    );
    println!(
        "  best exposure scale k={:.3} -> flip_after_exposure_match={:.4}",
        st.best_exposure_scale, st.flip_after_exposure_match
    );
    println!("-- Per Material / Surface Group --");
    for m in &bd.per_material {
        println!(
            "  {:<28} px={:>5} ({:>5.1}%) flip={:.4} share={:>5.1}% live_Y={:.3} ref_Y={:.3}",
            m.label,
            m.pixels,
            100.0 * m.pixel_share,
            m.mean_flip,
            100.0 * m.share_of_total,
            m.live_luma,
            m.ref_luma
        );
    }
    println!("-- Top 10 Regions (8x5 grid) --");
    for (idx, r) in bd.top_regions.iter().enumerate() {
        println!("  #{:>2} [{:>3}..{:>3}, {:>2}..{:>2}] flip={:.4} share={:>5.1}% live_Y={:.3} ref_Y={:.3} | {}", idx + 1, r.x0, r.x1, r.y0, r.y1, r.mean_flip, 100.0 * r.share_of_total, r.live_luma, r.ref_luma, r.description);
    }
}

fn materials_swatches_cmd(args: &[String]) -> Result<(), String> {
    use simbiguity_render_wasm::materials::{
        MaterialsView, PRESET_ANISO, PRESET_AREA_LIGHTS, PRESET_BACKLIT, PRESET_CLEARCOAT,
        PRESET_FROSTED, PRESET_GLASS, PRESET_MARBLE, PRESET_MATERIALS, PRESET_METALS, PRESET_MILK,
        PRESET_MULTISCATTER, PRESET_SHEEN, PRESET_SKY_BRASS, PRESET_TARNISH, PRESET_TEMPER,
    };
    let mut width = 96u32;
    let mut height = 60u32;
    let mut samples = 32u32;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        i += 1;
        let val = args.get(i).ok_or_else(|| format!("{flag} needs a value"))?;
        match flag {
            "--width" => width = val.parse().map_err(|_| "invalid --width")?,
            "--height" => height = val.parse().map_err(|_| "invalid --height")?,
            "--samples" => samples = val.parse().map_err(|_| "invalid --samples")?,
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }
    let presets: &[(&str, u32)] = &[
        ("materials (oak+brass+plaster)", PRESET_MATERIALS),
        ("clearcoat (raw vs varnished)", PRESET_CLEARCOAT),
        ("sheen (velvet + satin)", PRESET_SHEEN),
        ("aniso (brushed steel)", PRESET_ANISO),
        ("multiscatter (rough gold)", PRESET_MULTISCATTER),
        ("metals (Au/Cu/Ag/Al Fresnel)", PRESET_METALS),
        ("temper (oxide thin-film)", PRESET_TEMPER),
        ("tarnish (Cu2O brass film)", PRESET_TARNISH),
        ("sky-brass (outdoor Sky IBL)", PRESET_SKY_BRASS),
        ("area-lights (LTC/IES/sphere)", PRESET_AREA_LIGHTS),
        ("glass (refractive water)", PRESET_GLASS),
        ("frosted (clear vs rough glass)", PRESET_FROSTED),
        ("marble (diffuse vs SSS bust)", PRESET_MARBLE),
        ("backlit-skin (thin SSS)", PRESET_BACKLIT),
        ("milk-vs-water (glass + SSS)", PRESET_MILK),
    ];
    println!("=== Materials Per-Swatch Breakdown ({width}x{height}, {samples} spp) ===");
    for &(name, preset) in presets {
        let mut view = MaterialsView::new(1.5, 1);
        if preset != PRESET_MATERIALS {
            view.set_preset(preset);
        }
        let (bd, _) = analyze_scene(name, &view.scene, &view.camera, width, height, samples);
        let lp = &bd.light_paths;
        println!(
            "  {:<32} full={:.4} direct={:.4} indirect={:.4} live_Y={:.3} ref_Y={:.3}",
            name,
            lp.full_flip,
            lp.direct_only_flip,
            lp.indirect_only_flip,
            lp.live_no_emissive_mean_luma,
            lp.ref_no_emissive_mean_luma
        );
    }
    Ok(())
}

fn indirect_floor_cmd(root: &Path, args: &[String]) -> Result<(), String> {
    use simbiguity_render_wasm::indirect::{IndirectView, Shot, FLAG_ALL};
    let mut out_dir = root.join("target/xtask/breakdown");
    let mut prefix = "indirect-floor".to_string();
    let mut width = DEFAULT_WIDTH;
    let mut height = DEFAULT_HEIGHT;
    let mut samples = DEFAULT_SAMPLES;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        i += 1;
        let val = args.get(i).ok_or_else(|| format!("{flag} needs a value"))?;
        match flag {
            "--out-dir" => out_dir = PathBuf::from(val),
            "--prefix" => prefix = val.clone(),
            "--width" => width = val.parse().map_err(|_| "invalid --width")?,
            "--height" => height = val.parse().map_err(|_| "invalid --height")?,
            "--samples" => samples = val.parse().map_err(|_| "invalid --samples")?,
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }
    let view = IndirectView::new(Shot::Floor, FLAG_ALL);
    let (bd, imgs) = analyze_scene(
        "indirect",
        &view.foyer.scene,
        &view.camera,
        width,
        height,
        samples,
    );
    fs::create_dir_all(&out_dir).map_err(|e| format!("creating {}: {e}", out_dir.display()))?;
    for (name, img) in [
        ("live", &imgs.live),
        ("ref", &imgs.reference),
        ("flip", &imgs.heatmap),
    ] {
        let p = out_dir.join(format!("{prefix}-{name}.png"));
        fs::write(&p, img.encode_png()).map_err(|e| format!("writing {}: {e}", p.display()))?;
    }
    print_breakdown_report(&bd);
    Ok(())
}
