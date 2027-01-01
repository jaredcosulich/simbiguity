use repo_rules::json;

use super::*;
use crate::shader_parity_composite::{
    composite_reference_json, compute_bloom_composite_expected, compute_grain_frame_expected,
    compute_vignette_expected, compute_vision_blur_expected, evaluate_grading_case,
    write_bloom_composite_section, write_grading_section, write_grain_section, write_rcas_section,
    write_tonemap_section, write_vignette_section, write_vision_blur_section,
    write_vision_perceive_section,
};
use crate::shader_parity_json::{
    write_arr3, write_arr4_f32, write_f32_slice, write_f64_slice, write_material_uniforms,
    write_rgb_grid, write_texture, write_u32_slice, write_u8_slice, write_vec3,
};
use crate::shader_parity_pbr::{
    brdf_with_fresnel_lut, build_shared_pbr_assets, multiscatter_combined_lut_expected,
    pbr_reference_json, sphere_light_expected_radiance, unit_dir, write_ambient_cases,
    write_direct_brdf_cases, write_shared_pbr_assets_json, write_sphere_light_cases,
    write_spot_range_cases,
};
use crate::shader_parity_pbr_brdf::{
    write_base_and_layer_brdf_cases, write_brdf_case_json,
    write_fresnel_and_transmission_brdf_cases, write_multiscatter_and_layered_brdf_cases,
    BrdfCaseSpec,
};
use crate::shader_parity_pbr_env::{
    build_probe_parity_scene, build_sky_sh, ibl_clearcoat_indirect_expected, ltc_diffuse_expected,
    ltc_tube_expected, projector_point_expected, quad_normal_derivatives,
    specular_aa_expected_radiance, subsurface_backlit_term, write_ibl_cases, write_ies_cases,
    write_ltc_cases, write_probe_cases, write_projector_cases, write_screen_gi_cases,
    write_specular_aa_cases, write_subsurface_cases, write_triplanar_cases,
};
use simbiguity_render::physical_camera::PhysicalCamera;
use simbiguity_render::scene::{Material, Texture};
use simbiguity_render::tonemap::{generate_grading_lut, GradingPreset};

fn s(args: &[&str]) -> Vec<String> {
    args.iter().map(|v| (*v).to_string()).collect()
}

/// Shared JSON formatting helpers serialize vectors, numeric slices, textures,
/// and material uniforms into valid compact JSON without trailing commas.
#[test]
fn shader_parity_json_helpers_format_valid_json() {
    let mut out = String::new();
    out.push_str("{\"v\":");
    write_vec3(&mut out, Vec3::new(1.0, 2.5, -3.0));
    out.push_str(",\"a3\":");
    write_arr3(&mut out, [0.25, 0.5, 0.75]);
    out.push_str(",\"a4\":");
    write_arr4_f32(&mut out, [1.0, 2.0, 3.0, 4.0]);
    out.push_str(",\"f32\":");
    write_f32_slice(&mut out, &[0.5, 1.5]);
    out.push_str(",\"f64\":");
    write_f64_slice(&mut out, &[]);
    out.push_str(",\"u8\":");
    write_u8_slice(&mut out, &[0, 128, 255]);
    out.push_str(",\"u32\":");
    write_u32_slice(&mut out, &[10, 20]);
    out.push_str(",\"grid\":");
    write_rgb_grid(&mut out, &[[0.1, 0.2, 0.3], [0.4, 0.5, 0.6]]);
    out.push_str(",\"tex\":");
    let tex = Texture {
        width: 1,
        height: 1,
        pixels: vec![10, 20, 30, 255],
        srgb: false,
    };
    write_texture(&mut out, &tex);
    out.push_str(",\"mat\":{");
    let mat = Material::pbr([0.5, 0.4, 0.3], 0.6, 0.2)
        .with_ior(1.8)
        .with_multiscatter(true)
        .with_transmission_diffuse(0.25);
    write_material_uniforms(&mut out, &mat);
    out.push_str("}}");

    let parsed = json::parse(&out).expect("formatted helpers must produce valid JSON");
    assert_eq!(parsed.get("v").unwrap().items().len(), 3);
    assert_eq!(parsed.get("a3").unwrap().items().len(), 3);
    assert_eq!(parsed.get("a4").unwrap().items().len(), 4);
    assert_eq!(parsed.get("f32").unwrap().items().len(), 2);
    assert_eq!(parsed.get("f64").unwrap().items().len(), 0);
    assert_eq!(parsed.get("u8").unwrap().items().len(), 3);
    assert_eq!(parsed.get("u32").unwrap().items().len(), 2);
    assert_eq!(parsed.get("grid").unwrap().items().len(), 2);
    assert_eq!(
        parsed
            .get("tex")
            .and_then(|t| t.get("width"))
            .and_then(json::Json::as_f64),
        Some(1.0)
    );
    assert_eq!(
        parsed
            .get("mat")
            .and_then(|m| m.get("multiscatter"))
            .and_then(json::Json::as_f64),
        Some(1.0)
    );
    assert_eq!(
        parsed
            .get("mat")
            .and_then(|m| m.get("transmissionDiffuse"))
            .and_then(json::Json::as_f64),
        Some(0.25)
    );
}

/// `unit_dir`, `build_shared_pbr_assets`, `brdf_with_fresnel_lut`,
/// `multiscatter_combined_lut_expected`, and `sphere_light_expected_radiance`
/// produce finite, physically consistent references and zero on grazing/backface edges.
#[test]
fn pbr_pure_helpers_compute_expected_radiances_and_edge_cases() {
    let d = unit_dir(0.6, 1.2);
    assert!((d.length() - 1.0).abs() <= 1e-12);

    let assets = build_shared_pbr_assets();
    assert!(assets.ess_lut.width > 0 && assets.ess_lut.height > 0);
    assert!(assets.gold_lut.width > 0);
    assert!(assets.iron_film_lut.height > 1);
    assert_eq!(assets.ies_row_count, 2);
    assert_eq!(
        assets.ltc_atlas.len(),
        (assets.ltc_atlas_width as usize) * (assets.ltc_atlas_height as usize) * 4
    );

    let n = Vec3::Y;
    let v = unit_dir(0.5, 0.3);
    let l = unit_dir(0.5, 3.1);
    let gold = Material::pbr([1.0, 0.766, 0.336], 0.25, 1.0);
    let lut_rgb = brdf_with_fresnel_lut(n, v, l, &gold, &assets.gold_lut, 0.0);
    assert!(lut_rgb[0] > lut_rgb[2] && lut_rgb.iter().all(|c| c.is_finite() && *c > 0.0));
    // Below-horizon light returns zero.
    assert_eq!(
        brdf_with_fresnel_lut(n, v, -Vec3::Y, &gold, &assets.gold_lut, 0.0),
        [0.0; 3]
    );

    let ms_gold = Material::pbr([1.0, 0.766, 0.336], 0.95, 1.0).with_multiscatter(true);
    let ms_rgb = multiscatter_combined_lut_expected(n, v, l, &ms_gold, &assets.ltc_tables, 10.0);
    assert!(ms_rgb.iter().all(|c| c.is_finite() && *c > 0.0));
    assert_eq!(
        multiscatter_combined_lut_expected(n, v, -Vec3::Y, &ms_gold, &assets.ltc_tables, 10.0),
        [0.0; 3]
    );

    let matte = Material::pbr([0.8, 0.6, 0.4], 0.7, 0.0);
    let sphere_rgb = sphere_light_expected_radiance(
        Vec3::ZERO,
        n,
        Vec3::X,
        Vec3::Z,
        v,
        Vec3::new(0.0, 2.0, 0.0),
        0.4,
        1200.0,
        10.0,
        &matte,
    );
    assert!(sphere_rgb[0] > sphere_rgb[2] && sphere_rgb.iter().all(|c| c.is_finite() && *c > 0.0));
}

/// Environment/extended PBR helpers (`ltc_diffuse_expected`, `ltc_tube_expected`,
/// `build_probe_parity_scene`, `build_sky_sh`, `ibl_clearcoat_indirect_expected`,
/// `projector_point_expected`, `subsurface_backlit_term`) match physical bounds
/// and handle culling/outside-frustum cases.
#[test]
fn pbr_env_pure_helpers_compute_expected_values_and_culling() {
    let assets = build_shared_pbr_assets();
    let n = Vec3::Y;
    let v = unit_dir(0.45, 0.3);
    let nv = n.dot(v);
    let mat = Material::pbr([0.8, 0.6, 0.4], 0.5, 0.0);

    let rect_rgb = ltc_diffuse_expected(
        Vec3::ZERO,
        n,
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.5, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 0.5),
        100.0,
        false,
        &mat,
        nv,
    );
    assert!(rect_rgb.iter().all(|c| c.is_finite() && *c > 0.0));

    let tube_rgb = ltc_tube_expected(
        Vec3::ZERO,
        n,
        v,
        Vec3::new(0.0, 1.4, -0.5),
        Vec3::X,
        1.6,
        0.08,
        2000.0,
        &mat,
        &assets.ltc_tables,
    );
    assert!(tube_rgb.iter().all(|c| c.is_finite() && *c > 0.0));

    let probes = build_probe_parity_scene();
    let inside = probes.irradiance_or(7.5, Vec3::new(1.0, 1.0, 1.0), Vec3::Y);
    let outside = probes.irradiance_or(7.5, Vec3::new(5.0, 1.0, 1.0), Vec3::Y);
    assert!(inside.iter().all(|c| c.is_finite() && *c > 0.0));
    assert_eq!(outside, [7.5, 7.5, 7.5]);

    let sh = build_sky_sh();
    let coat_ind = ibl_clearcoat_indirect_expected(&sh, n, v, [0.42, 0.26, 0.13], 0.55, 1.0, 0.12);
    assert!(coat_ind.iter().all(|c| c.is_finite() && *c > 0.0));

    let proj_texels = [
        [255, 51, 26, 255],
        [26, 255, 51, 255],
        [51, 26, 255, 255],
        [255, 255, 51, 255],
    ];
    let white = Material::pbr([1.0, 1.0, 1.0], 0.9, 0.0);
    let hit = projector_point_expected(
        Vec3::new(0.0, 1.0, 0.0),
        -Vec3::Z,
        0.5,
        0.25,
        50.0,
        3.0,
        Vec3::new(-0.75, 0.625, -3.0),
        Vec3::Z,
        Vec3::X,
        Vec3::Y,
        Vec3::Z,
        &white,
        &proj_texels,
    );
    let miss = projector_point_expected(
        Vec3::new(0.0, 1.0, 0.0),
        -Vec3::Z,
        0.5,
        0.25,
        50.0,
        3.0,
        Vec3::new(0.0, 1.0, 2.0),
        Vec3::Z,
        Vec3::X,
        Vec3::Y,
        Vec3::Z,
        &white,
        &proj_texels,
    );
    assert!(hit[0] > hit[1] && hit[1] > hit[2]);
    assert_eq!(miss, [0.0; 3]);

    let sss_term = subsurface_backlit_term(
        Vec3::Y,
        Vec3::new(0.2, 0.979795897, 0.0).normalize().unwrap(),
        Vec3::new(-0.2, -0.979795897, 0.0).normalize().unwrap(),
    );
    assert!(sss_term > 0.3 && sss_term < 1.0);
}

/// All P0 PBR JSON section writers and `run_to_json(&["pbr"])` emit valid JSON
/// covering every P0 PBR category and reject unexpected extra CLI flags.
#[test]
fn pbr_reference_json_and_section_writers_emit_complete_payload() {
    let assets = build_shared_pbr_assets();
    let mut partial = String::from("{\"ok\":1");
    write_shared_pbr_assets_json(&mut partial, &assets);
    write_direct_brdf_cases(&mut partial, &assets);
    write_ambient_cases(&mut partial);
    write_sphere_light_cases(&mut partial);
    write_spot_range_cases(&mut partial);
    write_ltc_cases(&mut partial, &assets.ltc_tables);
    write_probe_cases(&mut partial);
    write_ibl_cases(&mut partial);
    write_ies_cases(&mut partial, &assets.ies_drum, &assets.ies_down);
    write_projector_cases(&mut partial);
    write_screen_gi_cases(&mut partial);
    write_subsurface_cases(&mut partial);
    write_triplanar_cases(&mut partial);
    write_specular_aa_cases(&mut partial);
    partial.push('}');
    assert!(json::parse(&partial).is_ok());

    let raw = run_to_json(&s(&["pbr"])).expect("pbr target should succeed");
    assert_eq!(raw, pbr_reference_json());
    let parsed = json::parse(&raw).expect("pbr reference must be valid JSON");
    assert_eq!(
        parsed.get("target").and_then(json::Json::as_str),
        Some("pbr")
    );
    for key in [
        "assets",
        "brdfCases",
        "ambientCases",
        "sphereLightCases",
        "spotRangeCases",
        "ltcCases",
        "probes",
        "ibl",
        "iesCases",
        "projector",
        "screenGiCases",
        "subsurfaceCases",
        "triplanarCases",
        "specularAaCases",
    ] {
        assert!(parsed.get(key).is_some(), "missing pbr key `{key}`");
    }
    assert!(run_to_json(&s(&["pbr", "--unexpected"])).is_err());
}

/// Extracted direct-BRDF JSON emitters serialize exact analytical references,
/// omit `expectedExact` on LUT-only/transmission cases, and cover the full
/// layered-surfaces grid including `brushed_steel_*`.
#[test]
fn direct_brdf_case_emitters_include_layered_grid_and_exact_references() {
    let assets = build_shared_pbr_assets();
    let mat = Material::pbr([0.5, 0.4, 0.3], 0.4, 0.0);
    let mut single = String::from("[");
    let mut first = true;
    write_brdf_case_json(
        &mut single,
        &mut first,
        &BrdfCaseSpec {
            name: "with_exact",
            group: "base",
            mat: &mat,
            v: Vec3::Y,
            l: Vec3::Y,
            lux: 10.0,
            fresnel_kind: "none",
            film_thickness_nm: 0.0,
            film_max_nm: 1.0,
            expected: [0.1, 0.2, 0.3],
            expected_exact: Some([0.11, 0.21, 0.31]),
        },
    );
    write_brdf_case_json(
        &mut single,
        &mut first,
        &BrdfCaseSpec {
            name: "without_exact",
            group: "fresnel_lut",
            mat: &mat,
            v: Vec3::Y,
            l: Vec3::Y,
            lux: 10.0,
            fresnel_kind: "gold",
            film_thickness_nm: 0.0,
            film_max_nm: 1.0,
            expected: [0.4, 0.5, 0.6],
            expected_exact: None,
        },
    );
    single.push(']');
    let parsed_single = json::parse(&single).expect("single BRDF entries must be valid JSON");
    assert_eq!(parsed_single.items().len(), 2);
    assert!(parsed_single.items()[0].get("expectedExact").is_some());
    assert!(parsed_single.items()[1].get("expectedExact").is_none());

    let mut base_out = String::from("[");
    let mut base_first = true;
    write_base_and_layer_brdf_cases(&mut base_out, &mut base_first, 10.0);
    base_out.push(']');
    let base_cases = json::parse(&base_out).expect("base BRDF cases must parse");
    assert_eq!(base_cases.items().len(), 19);
    assert!(base_cases
        .items()
        .iter()
        .all(|c| c.get("expectedExact").is_some()));

    let mut layered_out = String::from("[");
    let mut layered_first = true;
    write_multiscatter_and_layered_brdf_cases(&mut layered_out, &mut layered_first, &assets, 10.0);
    layered_out.push(']');
    let layered_cases = json::parse(&layered_out).expect("layered BRDF cases must parse");
    assert_eq!(layered_cases.items().len(), 8);
    for req in [
        "brushed_steel_head_on",
        "brushed_steel_mid",
        "brushed_steel_grazing",
        "layered_all",
        "multiscatter_combined_lut",
    ] {
        let entry = layered_cases
            .items()
            .iter()
            .find(|c| c.get("name").and_then(json::Json::as_str) == Some(req))
            .unwrap_or_else(|| panic!("missing layered BRDF case `{req}`"));
        assert!(entry.get("expectedExact").is_some());
    }

    let mut extra_out = String::from("[");
    let mut extra_first = true;
    write_fresnel_and_transmission_brdf_cases(&mut extra_out, &mut extra_first, &assets, 10.0);
    extra_out.push(']');
    let extra_cases = json::parse(&extra_out).expect("fresnel/transmission cases must parse");
    assert_eq!(extra_cases.items().len(), 7);
    assert!(extra_cases
        .items()
        .iter()
        .all(|c| c.get("expectedExact").is_none()));
}

/// Specular-AA parity helpers (`quad_normal_derivatives`,
/// `specular_aa_expected_radiance`) and the `moonlit-twinkle` parity target
/// produce exact flat-normal identity, wider roughness on shortened/curved
/// normals, and valid compact JSON payloads.
#[test]
fn specular_aa_parity_helpers_and_moonlit_twinkle_target_work() {
    let (n_flat, dx0, dy0) = quad_normal_derivatives(0.0, 0.0);
    assert_eq!(n_flat, Vec3::Y);
    assert_eq!(dx0, Vec3::ZERO);
    assert_eq!(dy0, Vec3::ZERO);

    let (n_curved, dx, dy) = quad_normal_derivatives(0.36, 0.28);
    assert!((n_curved.length() - 1.0).abs() <= 1e-12);
    assert!(dx.length() > 0.1 && dy.length() > 0.1);

    let v = unit_dir(0.45, 0.35);
    let l = unit_dir(0.45, 3.49);
    let brass = Material::pbr([0.85, 0.72, 0.40], 0.20, 1.0);
    let (r_flat, rgb_flat) =
        specular_aa_expected_radiance(n_flat, v, l, 20.0, &brass, 1.0, 255, dx0, dy0);
    assert!((r_flat - f64::from(brass.roughness)).abs() <= 1e-9);
    assert!(rgb_flat.iter().all(|c| c.is_finite() && *c > 0.0));

    let (r_tok, _) = specular_aa_expected_radiance(n_flat, v, l, 20.0, &brass, 1.0, 235, dx0, dy0);
    let (r_geo, _) = specular_aa_expected_radiance(n_curved, v, l, 20.0, &brass, 1.0, 255, dx, dy);
    assert!(r_tok > r_flat && r_geo > r_flat);

    let raw = run_to_json(&s(&[
        "moonlit-twinkle",
        "--width",
        "16",
        "--height",
        "12",
        "--frames",
        "2",
    ]))
    .expect("moonlit-twinkle target should succeed");
    let parsed = json::parse(&raw).expect("moonlit-twinkle payload must be valid JSON");
    assert_eq!(
        parsed.get("target").and_then(json::Json::as_str),
        Some("moonlit-twinkle")
    );
    assert!(run_to_json(&s(&["moonlit-twinkle", "--bogus"])).is_err());
}

/// Composite pure stage evaluators (`compute_vision_blur_expected`,
/// `compute_bloom_composite_expected`, `compute_vignette_expected`,
/// `evaluate_grading_case`, `compute_grain_frame_expected`) produce exact
/// counts, smooth/monotone lens falloff, and deterministic per-frame grain.
#[test]
fn composite_pure_stage_evaluators_match_expected_properties() {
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
    // Corner pixel is darker than center pixel due to vignetting.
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

/// All composite JSON section writers and `run_to_json(&["composite"])` emit
/// valid JSON covering all 7 P0 composite stages and reject extra CLI flags.
#[test]
fn composite_reference_json_and_section_writers_emit_complete_payload() {
    let mut partial = String::from("{\"ok\":1");
    write_tonemap_section(&mut partial);
    write_vision_perceive_section(&mut partial);
    write_vision_blur_section(&mut partial);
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
