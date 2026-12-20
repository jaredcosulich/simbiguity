use repo_rules::json;

use super::*;
use crate::shader_parity_json::{write_arr4_f32_slice, write_rgba_grid};
use crate::shader_parity_p1::{
    eval_gtao_center, ign_noise, isoluminant_rgb, karis_blend_rgb, ortho_pair, p1_reference_json,
    sample_depth_nearest, smoothstep, write_gtao_section, write_taa_section,
};
use crate::shader_parity_p1_clouds::{
    eval_cloud_shadow_grid, eval_clouds_frag_pixel, eval_gpu_cloud_density,
    write_cloud_shadow_section, write_clouds_section,
};
use crate::shader_parity_p1_ssr::{
    build_contact_depth_grid, build_ssr_sky_ibl, eval_contact_shadow_visibility,
    eval_lagarde_specular_occlusion, eval_ssr_ray_hit, write_ssr_section,
};
use crate::shader_parity_p1_sss::{eval_sss_pass, sample_rgba_bilinear, write_sss_section};
use crate::shader_parity_p1_vol::{
    eval_sky_dome, ray_inv_view_proj, write_air_apply_section, write_air_section,
};
use crate::shader_parity_p2::{
    bg_grad_rgb, eval_transmission_case, p2_reference_json, write_bloom_section,
    write_motes_section, write_transmission_section,
};
use crate::shader_parity_p2_inst::{qrot, qrot_inv, write_grass_section, write_impostor_section};
use crate::shader_parity_p2_post::{
    eval_motion_blur_gather, pcg_u32, write_depth_section, write_dof_section,
    write_motion_blur_section,
};
use crate::shader_parity_p2_vert::{
    eval_ocean_cpu, eval_ocean_morphed_case, sample_ocean_cascade, write_ocean_section,
    write_terrain_section,
};
use simbiguity_render::clouds::{CloudLayer, CloudNoiseVolume, CloudType};
use simbiguity_render::media::{march_atmosphere, Atmosphere, Froxels, Medium};

fn s(args: &[&str]) -> Vec<String> {
    args.iter().map(|v| (*v).to_string()).collect()
}

/// Verifies `write_arr4_f32_slice` and `write_rgba_grid` serialize empty and
/// multi-element arrays into valid compact JSON without trailing commas.
#[test]
fn shader_parity_json_arr4_and_rgba_grid_emit_valid_json() {
    let mut out = String::from("{\"empty4\":");
    write_arr4_f32_slice(&mut out, &[]);
    out.push_str(",\"u4\":");
    write_arr4_f32_slice(&mut out, &[[1.0, 2.0, 3.0, 4.0], [-0.5, 0.25, 0.0, 1.0]]);
    out.push_str(",\"emptyRgba\":");
    write_rgba_grid(&mut out, &[]);
    out.push_str(",\"rgba\":");
    write_rgba_grid(&mut out, &[[0.1, 0.2, 0.3, 1.0], [0.4, 0.5, 0.6, 0.5]]);
    out.push('}');

    let parsed = json::parse(&out).expect("must be valid JSON");
    assert_eq!(parsed.get("empty4").unwrap().items().len(), 0);
    assert_eq!(parsed.get("u4").unwrap().items().len(), 2);
    assert_eq!(parsed.get("emptyRgba").unwrap().items().len(), 0);
    assert_eq!(parsed.get("rgba").unwrap().items().len(), 2);
}

/// Verifies `march_atmosphere` scales multi-scatter ambient sky radiance by
/// `0.85` to match `air.frag` and `air.wgsl` exactly when `sun_lux == 0`.
#[test]
fn march_atmosphere_applies_085_sky_ambient_factor_matching_air_frag() {
    let atmos = Atmosphere {
        aerosol_beta: [4.0e-5, 5.0e-5, 6.0e-5],
        sun_direction: Vec3::new(0.0, 0.5, -0.866_025_4).normalize().unwrap(),
        sun_lux: 0.0,
        sky_color: [0.3, 0.55, 0.95],
        sky_nits: 4_000.0,
        enabled: true,
        ..Atmosphere::default()
    };
    let froxels = Froxels {
        columns: 1,
        rows: 1,
        slices: 32,
        near: 1.0,
        far: 5_000.0,
    };
    let sc = march_atmosphere(
        &Medium::default(),
        Some(&atmos),
        &froxels,
        Vec3::new(0.0, 10.0, 0.0),
        Vec3::new(0.0, 0.0, -1.0),
        2_000.0,
        0.5,
        |_| [0.0; 3],
    );
    // Horizontal constant-altitude path with zero sun: in_scatter[c] == (1 - T[c]) * 0.85 * sky_nits * sky_color[c].
    for c in 0..3 {
        let expected =
            (1.0 - sc.transmittance[c]) * 0.85 * atmos.sky_nits * f64::from(atmos.sky_color[c]);
        let rel = (sc.in_scatter[c] - expected).abs() / expected.max(1e-9);
        assert!(
            rel < 1e-6,
            "channel {c}: got {}, expected {} (rel={rel})",
            sc.in_scatter[c],
            expected
        );
    }
}

/// Verifies P1 screen-space helpers (`isoluminant_rgb`, `karis_blend_rgb`,
/// `ortho_pair`, `ign_noise`, `sample_depth_nearest`, `smoothstep`,
/// `eval_gtao_center`, `build_ssr_sky_ibl`, `build_contact_depth_grid`,
/// `eval_contact_shadow_visibility`, `eval_lagarde_specular_occlusion`,
/// `eval_ssr_ray_hit`, `sample_rgba_bilinear`, `eval_sss_pass`) satisfy
/// boundary conditions and physical invariants.
#[test]
fn p1_screen_space_helpers_compute_expected_values_and_edges() {
    let iso = isoluminant_rgb(0.4, 0.2);
    let luma = 0.2126 * iso[0] + 0.7152 * iso[1] + 0.0722 * iso[2];
    assert!((luma - 0.5).abs() < 1e-12);

    let kb_full = karis_blend_rgb([1.0, 0.5, 0.2], [0.2, 0.8, 0.4], 1.0);
    assert!((kb_full[0] - 1.0).abs() < 1e-12);
    let kb_zero = karis_blend_rgb([1.0, 0.5, 0.2], [0.2, 0.8, 0.4], 0.0);
    assert!((kb_zero[0] - 0.2).abs() < 1e-12);

    let (vp, inv) = ortho_pair(Vec3::new(1.0, -2.0, 3.0), 4.0);
    let pt = Vec3::new(2.5, -1.0, 1.5);
    let rt = inv.transform_point(vp.transform_point(pt));
    assert!((rt - pt).length() < 1e-12);

    let n = ign_noise(8.5, 8.5);
    assert!((0.0..1.0).contains(&n));
    assert_eq!(smoothstep(0.0, 1.0, -0.5), 0.0);
    assert_eq!(smoothstep(0.0, 1.0, 0.5), 0.5);
    assert_eq!(smoothstep(0.0, 1.0, 1.5), 1.0);

    let depths = build_contact_depth_grid(17, 2.0);
    assert_eq!(
        sample_depth_nearest(&depths, 17, 0.0, 0.0),
        f64::from(depths[0])
    );
    assert!(
        sample_depth_nearest(&depths, 17, 0.95, 0.5) < sample_depth_nearest(&depths, 17, 0.1, 0.5)
    );

    let open = vec![0.5f32; 17 * 17];
    let (gvp, ginv) = ortho_pair(Vec3::ZERO, 4.0);
    let open_ao = eval_gtao_center(
        &open,
        17,
        &gvp,
        &ginv,
        Vec3::new(0.0, 0.0, 4.0),
        2.5,
        (8, 8),
    );
    assert!((open_ao - 1.0).abs() < 1e-6);

    let sky = build_ssr_sky_ibl();
    assert!(sky.atlas_width > 0 && !sky.texels.is_empty());

    let (cvp, cinv) = ortho_pair(Vec3::ZERO, 2.0);
    let eye = Vec3::new(0.0, 0.0, 4.0);
    let occ_dir = Vec3::new(0.92, 0.0, 0.391_918_358_8).normalize().unwrap();
    let clr_dir = Vec3::new(-0.92, 0.0, 0.391_918_358_8).normalize().unwrap();
    let vis_occ = eval_contact_shadow_visibility(&depths, 17, &cvp, &cinv, eye, occ_dir, n);
    let vis_clr = eval_contact_shadow_visibility(&depths, 17, &cvp, &cinv, eye, clr_dir, n);
    assert!(vis_occ < 0.5 && (vis_clr - 1.0).abs() < 1e-12);

    let so = eval_lagarde_specular_occlusion(0.35, 0.25);
    assert!(so > 0.0 && so < 1.0);
    assert_eq!(eval_lagarde_specular_occlusion(1.0, 0.25), 1.0);

    let hit = eval_ssr_ray_hit(
        &depths,
        17,
        &cvp,
        &cinv,
        Vec3::new(-1.5, 0.0, 1.0),
        [0.9, 0.3, 0.1],
        n,
    );
    assert!(hit[0] > hit[1] && hit[1] > hit[2] && hit[2] > 0.0);

    let grid4 = vec![
        [1.0, 0.0, 0.0, 1.0],
        [0.0, 1.0, 0.0, 1.0],
        [0.0, 0.0, 1.0, 1.0],
        [1.0, 1.0, 1.0, 1.0],
    ];
    let mid = sample_rgba_bilinear(&grid4, 2, 2, 0.5, 0.5);
    assert!((mid[0] - 0.5).abs() < 1e-12 && (mid[3] - 1.0).abs() < 1e-12);

    let src0 = vec![[0.5, 0.25, 0.1, 1.0]; 9];
    let src1 = vec![[0.01, 0.005, 0.002, 1.0]; 9];
    let src3 = vec![[0.1, 0.2, 0.3]; 9];
    let sss_p1 = eval_sss_pass(&src0, &src1, &src3, 3, 3, (1.0, 0.0), 400.0, false, true);
    assert_eq!(sss_p1.len(), 9);
    assert!((sss_p1[4][0] - 0.5).abs() < 1e-6);
}

/// Verifies P1 volumetric & cloud helpers (`ray_inv_view_proj`, `eval_sky_dome`,
/// `eval_gpu_cloud_density`, `eval_clouds_frag_pixel`, `eval_cloud_shadow_grid`)
/// respect ray geometry, clear-sky bounds, and zero-cover shortcuts.
#[test]
fn p1_volumetric_and_cloud_helpers_respect_physical_bounds() {
    let eye = Vec3::new(0.0, 50.0, 0.0);
    let dir = Vec3::new(0.0, 0.2, -0.979_795_897).normalize().unwrap();
    let inv = ray_inv_view_proj(eye, dir, 500.0);
    let at_half = inv.transform_point(Vec3::new(0.0, 0.0, 0.0));
    assert!((at_half - (eye + dir * 500.0)).length() < 1e-9);

    let atmos = Atmosphere {
        sun_direction: Vec3::new(0.2, 0.5, -0.842_614_977).normalize().unwrap(),
        sun_lux: 80_000.0,
        sky_nits: 3_000.0,
        enabled: true,
        ..Atmosphere::default()
    };
    let sky = eval_sky_dome(&atmos, eye, Vec3::Y, 0.0);
    assert!(sky.iter().all(|c| c.is_finite() && *c > 0.0));

    let vol = CloudNoiseVolume::generate(42, 8);
    let detail = simbiguity_render::clouds::CloudDetailVolume::generate(
        simbiguity_render::clouds::CLOUD_DETAIL_SEED,
        8,
    );
    let clear = CloudLayer::clear();
    assert_eq!(
        eval_gpu_cloud_density(
            &clear,
            &vol,
            Some(&detail),
            Vec3::new(0.0, 1500.0, 0.0),
            eye,
            true,
            1.0,
            true
        ),
        0.0
    );
    let layer = CloudLayer {
        base_m: 1000.0,
        top_m: 2200.0,
        cover: 0.9,
        kind: CloudType::Stratus,
        extinction: 0.003,
        sun_direction: Vec3::new(0.3, 0.6, -0.741_619_848).normalize().unwrap(),
        sun_lux: 80_000.0,
        sky_nits: 3_200.0,
        ..CloudLayer::clear()
    };
    let miss_down = eval_clouds_frag_pixel(&layer, &vol, &detail, eye, -Vec3::Y, 1e-4);
    assert_eq!(miss_down, [0.0, 0.0, 0.0, 1.0]);
    let hit_up = eval_clouds_frag_pixel(&layer, &vol, &detail, eye, Vec3::Y, 1e-4);
    assert!(hit_up[3] < 1.0 && hit_up[0] > 0.0);

    let shadow_grid = eval_cloud_shadow_grid(&layer, &vol, 2, 1000.0);
    assert_eq!(shadow_grid.len(), 4);
    assert!(shadow_grid.iter().all(|&v| (0.12..=1.0).contains(&v)));
}

/// Verifies P2 optical, post-processing, and vertex helpers (`bg_grad_rgb`,
/// `eval_transmission_case`, `pcg_u32`, `eval_motion_blur_gather`,
/// `sample_ocean_cascade`, `eval_ocean_cpu`, `eval_ocean_morphed_case`, `qrot`,
/// `qrot_inv`) handle clamping, TIR, dispersion, and quaternion inversion.
#[test]
fn p2_fragment_and_vertex_helpers_match_invariants() {
    assert_eq!(bg_grad_rgb(-1.0, 2.0)[0], 0.002);
    assert_eq!(bg_grad_rgb(-1.0, 2.0)[1], 0.998);

    let ldir = Vec3::new(0.25, 0.35, 0.902_773_5).normalize().unwrap();
    let glass = eval_transmission_case(
        true,
        Vec3::new(0.4, 0.2, 1.5),
        0.0,
        1.0,
        1.5,
        [0.5, 0.2, 0.1],
        0.0,
        2.1,
        [1.0, 1.0, 1.0],
        ldir,
        12.0,
        4.0,
        0.25,
    );
    let disp = eval_transmission_case(
        true,
        Vec3::new(1.3, 0.45, 0.9),
        0.0,
        1.0,
        1.75,
        [0.05, 0.05, 0.05],
        0.12,
        3.2,
        [1.0, 1.0, 1.0],
        ldir,
        12.0,
        4.0,
        0.25,
    );
    let tir_ang = 55.0_f64.to_radians();
    let tir = eval_transmission_case(
        false,
        Vec3::new(tir_ang.sin() * 1.4, 0.0, tir_ang.cos() * 1.4),
        0.0,
        1.0,
        1.5,
        [0.2, 0.1, 0.05],
        0.0,
        0.0,
        [1.0, 1.0, 1.0],
        ldir,
        12.0,
        4.0,
        0.25,
    );
    assert!(glass.iter().all(|c| c.is_finite() && *c >= 0.0));
    assert!(disp.iter().all(|c| c.is_finite() && *c >= 0.0));
    assert!(tir.iter().all(|c| c.is_finite() && *c >= 0.0));

    assert_ne!(pcg_u32(1), pcg_u32(2));
    let mb = eval_motion_blur_gather(8, 4, 4, 0.25, 2.0, 28.0, 3);
    assert!(mb[0] > 0.1 && mb[1] > 0.1 && mb.iter().all(|c| c.is_finite()));

    let atlas = vec![128u8; 3 * 4 * 2 * 4 * 4];
    let (d0, n0, f0) = sample_ocean_cascade(&atlas, 4, 0, (1.0, 2.0), 0.01, 3.0, 2.5);
    assert!(d0.length() < 0.05 && n0.y > 0.95 && f0 >= 0.0);
    let (dc, nc, fc) = eval_ocean_cpu(
        &atlas,
        4,
        [0.004, 0.015, 0.06],
        (3.0, 2.5, 1.2),
        (5.0, 5.0),
        10.0,
    );
    assert!(dc.length() < 0.2 && nc.y > 0.95 && (0.0..=1.0).contains(&fc));
    let (mw, mn, mt) = eval_ocean_morphed_case(
        &atlas,
        4,
        [0.004, 0.015, 0.06],
        (3.0, 2.5, 1.2),
        [0.02, 0.12, 0.22, 6.0],
        0,
        3,
        8.0,
        7,
        3,
        2.0,
        0.0,
        0.0,
    );
    assert!(mw.x.is_finite() && mn.y > 0.95 && mt.iter().all(|c| c.is_finite()));

    let ang = 0.8_f64;
    let q = [0.0, (ang * 0.5).sin(), 0.0, (ang * 0.5).cos()];
    let v = Vec3::new(1.0, 2.0, -0.5);
    let roundtrip = qrot_inv(q, qrot(q, v));
    assert!((roundtrip - v).length() < 1e-12);
}

/// Verifies all P1 and P2 section writers plus `run_to_json(&["p1"])` and
/// `run_to_json(&["p2"])` emit valid JSON with every expected shader key and
/// reject unexpected CLI arguments.
#[test]
fn p1_and_p2_reference_json_emit_all_shader_sections_and_reject_extra_args() {
    let mut partial_p1 = String::from("{\"ok\":1");
    write_taa_section(&mut partial_p1);
    write_gtao_section(&mut partial_p1);
    write_ssr_section(&mut partial_p1);
    write_sss_section(&mut partial_p1);
    write_air_section(&mut partial_p1);
    write_air_apply_section(&mut partial_p1);
    write_clouds_section(&mut partial_p1);
    partial_p1.push('}');
    assert!(json::parse(&partial_p1).is_ok());

    let mut partial_cs = String::from("{\"ok\":1");
    write_cloud_shadow_section(&mut partial_cs, &CloudNoiseVolume::generate(42, 8));
    partial_cs.push('}');
    assert!(json::parse(&partial_cs).is_ok());

    let raw_p1 = run_to_json(&s(&["p1"])).expect("p1 target should succeed");
    assert_eq!(raw_p1, p1_reference_json());
    let parsed_p1 = json::parse(&raw_p1).expect("p1 reference must be valid JSON");
    assert_eq!(
        parsed_p1.get("target").and_then(json::Json::as_str),
        Some("p1")
    );
    for key in [
        "taa",
        "gtao",
        "ssr",
        "sss",
        "air",
        "airApply",
        "clouds",
        "cloudShadow",
    ] {
        assert!(parsed_p1.get(key).is_some(), "missing p1 key `{key}`");
    }
    assert!(run_to_json(&s(&["p1", "--extra"])).is_err());

    let mut partial_p2 = String::from("{\"ok\":1");
    write_transmission_section(&mut partial_p2);
    write_bloom_section(&mut partial_p2);
    write_motes_section(&mut partial_p2);
    write_dof_section(&mut partial_p2);
    write_motion_blur_section(&mut partial_p2);
    write_depth_section(&mut partial_p2);
    write_terrain_section(&mut partial_p2);
    write_ocean_section(&mut partial_p2);
    write_impostor_section(&mut partial_p2);
    write_grass_section(&mut partial_p2);
    partial_p2.push('}');
    assert!(json::parse(&partial_p2).is_ok());

    let raw_p2 = run_to_json(&s(&["p2"])).expect("p2 target should succeed");
    assert_eq!(raw_p2, p2_reference_json());
    let parsed_p2 = json::parse(&raw_p2).expect("p2 reference must be valid JSON");
    assert_eq!(
        parsed_p2.get("target").and_then(json::Json::as_str),
        Some("p2")
    );
    for key in [
        "transmission",
        "bloom",
        "motes",
        "dof",
        "motionBlur",
        "depth",
        "terrain",
        "ocean",
        "impostor",
        "grass",
    ] {
        assert!(parsed_p2.get(key).is_some(), "missing p2 key `{key}`");
    }
    assert!(run_to_json(&s(&["p2", "--extra"])).is_err());
}
