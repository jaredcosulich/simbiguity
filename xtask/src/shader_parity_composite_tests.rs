use repo_rules::json;

use super::run_to_json;
use crate::shader_parity_composite::{
    composite_reference_json, compute_bloom_composite_expected, compute_grain_frame_expected,
    compute_vignette_expected, evaluate_grading_case, write_bloom_composite_section,
    write_grading_section, write_grain_section, write_rcas_section, write_tonemap_section,
    write_vignette_section,
};
use crate::shader_parity_composite_vision::{
    apply_acuity_blur, compute_vision_blur_expected, compute_vision_blur_with_bloom_expected,
    rgb_grid_to_images, write_vision_blur_mixed_section, write_vision_blur_section,
    write_vision_perceive_section,
};
use simbiguity_render::physical_camera::PhysicalCamera;
use simbiguity_render::tonemap::{generate_grading_lut, GradingPreset};
use simbiguity_render::vision::photopic_luminance;

fn s(args: &[&str]) -> Vec<String> {
    args.iter().map(|v| (*v).to_string()).collect()
}

fn parse_rgb(val: &json::Json) -> [f64; 3] {
    let items = val.items();
    assert_eq!(items.len(), 3);
    [
        items[0].as_f64().unwrap(),
        items[1].as_f64().unwrap(),
        items[2].as_f64().unwrap(),
    ]
}

/// Composite pure stage evaluators (`rgb_grid_to_images`, `apply_acuity_blur`,
/// `compute_vision_blur_expected`, `compute_bloom_composite_expected`,
/// `compute_vignette_expected`, `evaluate_grading_case`,
/// `compute_grain_frame_expected`) produce exact counts, smooth lens falloff,
/// and deterministic per-frame grain.
#[test]
fn composite_pure_stage_evaluators_match_expected_properties() {
    let imgs = rgb_grid_to_images(&[[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]], 2, 1);
    assert!((imgs[0].sample(0.25, 0.5) - 1.0).abs() <= 1e-12);
    assert!((imgs[2].sample(0.75, 0.5) - 6.0).abs() <= 1e-12);

    // Photopic luminance leaves `cd` untouched (r <= 0.25); scotopic step edge blurs `cd`.
    let step_in: Vec<[f64; 3]> = (0..16)
        .map(|i| {
            if i % 4 < 2 {
                [8.0, 6.0, 4.0]
            } else {
                [1.0, 2.0, 3.0]
            }
        })
        .collect();
    let step_imgs = rgb_grid_to_images(&step_in, 4, 4);
    let mut bright_cd = [20.0, 15.0, 10.0];
    apply_acuity_blur(
        &step_imgs,
        [0.375, 0.5],
        [4, 4],
        [8.0, 6.0, 4.0],
        &mut bright_cd,
        0.0008,
        40.0,
    );
    assert_eq!(bright_cd, [20.0, 15.0, 10.0]);
    let mut dark_cd = [0.008, 0.006, 0.004];
    apply_acuity_blur(
        &step_imgs,
        [0.375, 0.5],
        [4, 4],
        [8.0, 6.0, 4.0],
        &mut dark_cd,
        0.0008,
        40.0,
    );
    assert!(
        dark_cd[0] < 0.008,
        "scotopic bright side must blur toward darker neighbor"
    );

    let blur_in = vec![[5.0, 4.0, 3.0]; 16];
    let blur_out = compute_vision_blur_expected(&blur_in, 4, 4, 0.001, 40.0);
    assert_eq!(blur_out.len(), 16);
    assert!(blur_out
        .iter()
        .flatten()
        .all(|v| v.is_finite() && *v >= 0.0));

    let scene = vec![[0.5, 0.5, 0.5]; 16];
    let u1 = vec![[1.0, 0.5, 0.25]; 4];
    let bloom = compute_bloom_composite_expected(&scene, &u1, 4, 4, 2, 2, 0.25);
    assert_eq!(bloom.len(), 16);
    assert!((bloom[0][0] - (0.5 * 0.75 + 1.0)).abs() <= 1e-12);

    let cam = PhysicalCamera {
        focal_length_mm: 35.0,
        sensor_mm: 36.0,
        f_number: 1.8,
        ..PhysicalCamera::default()
    };
    let vig = compute_vignette_expected(&cam, 8, 8, [0.5, 0.35, 0.25]);
    assert_eq!(vig.len(), 64);
    assert!(vig[0][0] < vig[4 * 8 + 4][0]);

    let lut = generate_grading_lut(GradingPreset::DaylightFilm);
    let graded_zero = evaluate_grading_case(&[[0.18, 0.18, 0.18]], &lut, 0.0);
    let graded_full = evaluate_grading_case(&[[0.18, 0.18, 0.18]], &lut, 1.0);
    assert_eq!(graded_zero.len(), 1);
    assert_ne!(graded_zero[0], graded_full[0]);

    let g7 = compute_grain_frame_expected([0.5, 0.5, 0.5], 4, 4, 7, 3200.0);
    let g42 = compute_grain_frame_expected([0.5, 0.5, 0.5], 4, 4, 42, 3200.0);
    assert_eq!(g7.len(), 16);
    assert_ne!(g7, g42);
}

/// `write_vision_perceive_section` emits 16 night-vision edge cases with index
/// metadata, clamping negative-scotopic pure red and all-negative inputs,
/// preserving photopic daylight, and producing a Purkinje ratio >= 3.0.
#[test]
fn composite_vision_perceive_section_covers_purkinje_and_clamping_edges() {
    let mut raw = String::from("{\"ok\":1");
    write_vision_perceive_section(&mut raw);
    raw.push('}');
    let parsed = json::parse(&raw).expect("visionPerceive JSON must parse");
    let vp = parsed.get("visionPerceive").expect("visionPerceive key");
    assert_eq!(vp.get("width").and_then(json::Json::as_f64), Some(16.0));
    let inputs = vp.get("inputs").unwrap().items();
    let expected = vp.get("expected").unwrap().items();
    assert_eq!(inputs.len(), 16);
    assert_eq!(expected.len(), 16);

    let idx = |name: &str| -> usize {
        vp.get("indices")
            .and_then(|m| m.get(name))
            .and_then(json::Json::as_f64)
            .unwrap() as usize
    };
    assert_eq!(parse_rgb(&expected[idx("black")]), [0.0, 0.0, 0.0]);
    assert_eq!(parse_rgb(&expected[idx("allNeg")]), [0.0, 0.0, 0.0]);
    let pure_red = parse_rgb(&expected[idx("pureRed")]);
    assert!(pure_red.iter().all(|c| c.is_finite() && *c >= 0.0));

    let purk_red = parse_rgb(&expected[idx("purkinjeRed")]);
    let purk_blue = parse_rgb(&expected[idx("purkinjeBlue")]);
    let ratio = photopic_luminance(purk_blue) / photopic_luminance(purk_red).max(1e-12);
    assert!(
        ratio >= 3.0,
        "expected Purkinje blue/red ratio >= 3.0, got {ratio}"
    );

    let photopic_in = parse_rgb(&inputs[idx("photopic")]);
    let photopic_out = parse_rgb(&expected[idx("photopic")]);
    for c in 0..3 {
        assert!((photopic_in[c] - photopic_out[c]).abs() <= 1e-9);
    }
}

/// `compute_vision_blur_with_bloom_expected` and `write_vision_blur_mixed_section`
/// leave bright photopic pixels unblurred while blurring dark scotopic edges with
/// bloom `(1 - strength)` scaling.
#[test]
fn composite_vision_blur_mixed_separates_photopic_and_scotopic_halves() {
    let scene_flat = vec![[10.0, 8.0, 6.0]; 16];
    let u1_zero = vec![[0.0, 0.0, 0.0]; 4];
    let no_bloom = compute_vision_blur_with_bloom_expected(
        &scene_flat,
        &u1_zero,
        [4, 4],
        [2, 2],
        0.0,
        2.0,
        40.0,
    );
    assert_eq!(no_bloom.len(), 16);
    for px in &no_bloom {
        assert!((px[0] - 10.0).abs() <= 1e-9 && (px[1] - 8.0).abs() <= 1e-9);
    }

    // Scotopic step edge blurs differently when bloom strength reduces `(1 - strength)`.
    let mut scotopic_edge = Vec::with_capacity(16);
    for _y in 0..4 {
        for x in 0..4 {
            scotopic_edge.push(if x < 2 {
                [0.004, 0.003, 0.002]
            } else {
                [0.0005, 0.001, 0.0015]
            });
        }
    }
    let u1_dim = vec![[0.0004, 0.0003, 0.0002]; 4];
    let blur_s0 = compute_vision_blur_with_bloom_expected(
        &scotopic_edge,
        &u1_dim,
        [4, 4],
        [2, 2],
        0.0,
        2.0,
        40.0,
    );
    let blur_s25 = compute_vision_blur_with_bloom_expected(
        &scotopic_edge,
        &u1_dim,
        [4, 4],
        [2, 2],
        0.25,
        2.0,
        40.0,
    );
    assert_ne!(blur_s0[1], blur_s25[1]);

    let mut raw = String::from("{\"ok\":1");
    write_vision_blur_mixed_section(&mut raw);
    raw.push('}');
    let parsed = json::parse(&raw).expect("visionBlurMixed JSON must parse");
    let vm = parsed.get("visionBlurMixed").expect("visionBlurMixed key");
    assert_eq!(vm.get("width").and_then(json::Json::as_f64), Some(16.0));
    assert_eq!(vm.get("height").and_then(json::Json::as_f64), Some(16.0));
    assert_eq!(vm.get("strength").and_then(json::Json::as_f64), Some(0.25));
    assert_eq!(vm.get("scene").unwrap().items().len(), 256);
    assert_eq!(vm.get("u1").unwrap().items().len(), 64);
    assert_eq!(vm.get("expected").unwrap().items().len(), 256);
}

/// All composite JSON section writers and `run_to_json(&["composite"])` emit
/// valid JSON covering all P0 composite stages including `visionBlurMixed` and
/// reject extra CLI flags.
#[test]
fn composite_reference_json_and_section_writers_emit_complete_payload() {
    let mut partial = String::from("{\"ok\":1");
    write_tonemap_section(&mut partial);
    write_vision_perceive_section(&mut partial);
    write_vision_blur_section(&mut partial);
    write_vision_blur_mixed_section(&mut partial);
    write_bloom_composite_section(&mut partial);
    write_vignette_section(&mut partial);
    write_grading_section(&mut partial);
    write_grain_section(&mut partial);
    write_rcas_section(&mut partial);
    partial.push('}');
    assert!(json::parse(&partial).is_ok());

    let raw = run_to_json(&s(&["composite"])).expect("composite target should succeed");
    assert_eq!(raw, composite_reference_json());
    let parsed = json::parse(&raw).expect("composite reference must be valid JSON");
    assert_eq!(
        parsed.get("target").and_then(json::Json::as_str),
        Some("composite")
    );
    for key in [
        "tonemap",
        "visionPerceive",
        "visionBlur",
        "visionBlurMixed",
        "bloomComposite",
        "vignetteCases",
        "grading",
        "grain",
        "rcas",
    ] {
        assert!(parsed.get(key).is_some(), "missing composite key `{key}`");
    }
    assert!(run_to_json(&s(&["composite", "--extra"])).is_err());
}
