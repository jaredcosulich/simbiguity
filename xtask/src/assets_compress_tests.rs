//! Unit and acceptance tests for `xtask assets` GPU block compressors
//! (BC3, ETC2 RGBA8, ASTC 4×4), `.sbtex` v1 coarse-to-fine containers,
//! CC0 calibration/manifest output, and the house detail-energy acceptance floor.

#![cfg(test)]

use std::fs;
use std::path::PathBuf;

use simbiguity_texture::Image;

use crate::assets;
use crate::assets_compress::{
    build_mip_chain, compress_image, encode_astc_4x4, encode_bc3, encode_etc2_rgba8,
    encode_sbtex_bundle, extract_detail_map, flip_y, pack_albedo_height, pack_surface_nxy_r_ao,
    resize_image, GpuFormat, COARSE_MAX_DIM, SBTEX_MAGIC, SBTEX_VERSION,
};
use crate::assets_manifest::{
    calibrate_albedo, calibrate_roughness, render_manifest_json, write_asset_budgets,
    BuiltFileRecord, BuiltMaterialRecord, Calibration, SourceRecord, SCANNED_ASSETS,
};
use crate::realism_demos::{build_demo, parse_floors, score_scene};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits directly inside the repo root")
        .to_path_buf()
}

fn gradient_image(w: u32, h: u32) -> Image {
    let mut img = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let r = ((x * 255) / w.max(1)) as u8;
            let g = ((y * 255) / h.max(1)) as u8;
            let b = (((x + y) * 127) / (w + h).max(1)) as u8;
            let a = (255u32.saturating_sub((x * 180) / w.max(1))) as u8;
            img.set(x, y, [r, g, b, a]);
        }
    }
    img
}

/// BC3, ETC2 RGBA8, and ASTC 4×4 encoders emit exact 16-byte 4×4 blocks on
/// constant, gradient, and non-multiple-of-4 images, with valid codec headers.
#[test]
fn bc3_etc2_astc_compress_block_counts_and_headers() {
    assert_eq!(GpuFormat::Bc3.tag(), "bc3");
    assert_eq!(GpuFormat::Etc2Rgba8.tag(), "etc2");
    assert_eq!(GpuFormat::Astc4x4.tag(), "astc");
    assert_eq!(GpuFormat::Bc3.file_ext(), "bc3.sbtex");
    assert_eq!(GpuFormat::Etc2Rgba8.file_ext(), "etc2.sbtex");
    assert_eq!(GpuFormat::Astc4x4.file_ext(), "astc.sbtex");

    let grad = gradient_image(10, 6); // ceil(10/4) * ceil(6/4) = 3 * 2 = 6 blocks = 96 bytes
    for fmt in [GpuFormat::Bc3, GpuFormat::Etc2Rgba8, GpuFormat::Astc4x4] {
        let bytes = compress_image(&grad, fmt);
        assert_eq!(bytes.len(), 6 * 16, "format {:?}", fmt);
    }

    // Constant-colour block checks exact endpoints in BC3, EAC constant alpha in ETC2,
    // and block_mode=0x042 / CEM=12 header in ASTC 4×4.
    let mut flat = Image::new(4, 4);
    for y in 0..4 {
        for x in 0..4 {
            flat.set(x, y, [120, 180, 64, 200]);
        }
    }
    let bc3 = encode_bc3(&flat);
    assert_eq!(bc3.len(), 16);
    assert_eq!(bc3[0], 200);
    assert_eq!(bc3[1], 200);

    let etc2 = encode_etc2_rgba8(&flat);
    assert_eq!(etc2.len(), 16);
    assert_eq!(etc2[0], 200);
    assert_eq!(etc2[1], (1u8 << 4) | 13u8);

    let astc = encode_astc_4x4(&flat);
    assert_eq!(astc.len(), 16);
    let word = u128::from_le_bytes(astc.as_slice().try_into().expect("16 bytes"));
    assert_eq!(word & 0x7ff, 0x042);
    assert_eq!((word >> 13) & 0xf, 12);
}

/// `flip_y`, `resize_image`, `pack_albedo_height`, `pack_surface_nxy_r_ao`,
/// `extract_detail_map`, and `build_mip_chain` preserve channel layout,
/// unit-normal averages, and power-of-two mip progression down to 4×4.
#[test]
fn pack_resize_detail_and_mip_chain_preserve_layout() {
    let diff = gradient_image(32, 32);
    let flipped = flip_y(&diff);
    assert_eq!(flipped.get(0, 0), diff.get(0, 31));

    // Normal map with constant tilted tangent normal stays centred after box downscale.
    let mut normal = Image::new(32, 32);
    let mut rough = Image::new(32, 32);
    let mut disp = Image::new(32, 32);
    let mut ao = Image::new(32, 32);
    for y in 0..32 {
        for x in 0..32 {
            let ripple = if (x + y) % 2 == 0 { 140 } else { 116 };
            normal.set(x, y, [ripple, 128, 255, 255]);
            rough.set(x, y, [160, 160, 160, 255]);
            disp.set(x, y, [90, 90, 90, 255]);
            ao.set(x, y, [220, 220, 220, 255]);
        }
    }

    let resized_srgb = resize_image(&diff, 16, 16, true, false);
    assert_eq!((resized_srgb.width, resized_srgb.height), (16, 16));
    let resized_norm = resize_image(&normal, 16, 16, false, true);
    assert!((i32::from(resized_norm.get(4, 4)[0]) - 128).abs() <= 2);

    let alb_h = pack_albedo_height(&diff, &disp, 16);
    assert_eq!(alb_h.get(0, 0)[3], 90);
    let surf = pack_surface_nxy_r_ao(&normal, &rough, &ao, 16);
    assert_eq!(surf.get(0, 0)[2], 160);
    assert_eq!(surf.get(0, 0)[3], 220);

    let detail = extract_detail_map(&normal, &rough, &ao, 16);
    assert_eq!((detail.width, detail.height), (16, 16));
    assert!(detail.pixels.chunks_exact(4).all(|p| p[3] >= 160));

    let mips = build_mip_chain(&alb_h, true, false);
    let dims: Vec<u32> = mips.iter().map(|m| m.width).collect();
    assert_eq!(dims, vec![16, 8, 4]);
}

/// `.sbtex` v1 container encodes coarse-to-fine mip chains with valid header,
/// strictly non-decreasing mip dimensions, compact <= 64px streaming prefix,
/// and rejects empty mip chains.
#[test]
fn sbtex_bundle_orders_coarse_to_fine_with_compact_prefix() {
    assert!(encode_sbtex_bundle(&[], &[], &[], GpuFormat::Bc3).is_err());

    let base = gradient_image(128, 128);
    let detail = gradient_image(64, 64);
    let alb_mips = build_mip_chain(&base, true, false);
    let surf_mips = build_mip_chain(&base, false, true);
    let det_mips = build_mip_chain(&detail, false, true);

    for fmt in [GpuFormat::Bc3, GpuFormat::Etc2Rgba8, GpuFormat::Astc4x4] {
        let buf = encode_sbtex_bundle(&alb_mips, &surf_mips, &det_mips, fmt).expect("encode sbtex");
        assert_eq!(&buf[0..4], &SBTEX_MAGIC);
        assert_eq!(u16::from_le_bytes([buf[4], buf[5]]), SBTEX_VERSION);
        assert_eq!(buf[6], fmt as u8);
        assert_eq!(buf[7], 3);
        let entry_count = u16::from_le_bytes([buf[16], buf[17]]) as usize;
        let coarse_end = u32::from_le_bytes([buf[24], buf[25], buf[26], buf[27]]) as usize;
        assert!(coarse_end < buf.len());
        assert!(
            coarse_end <= 20_000,
            "64px prefix must stay compact, got {coarse_end}"
        );

        let mut prev_dim = 0u16;
        for i in 0..entry_count {
            let off = 32 + i * 16;
            let w = u16::from_le_bytes([buf[off + 2], buf[off + 3]]);
            let h = u16::from_le_bytes([buf[off + 4], buf[off + 5]]);
            let dim = w.max(h);
            assert!(dim >= prev_dim, "entries must be ordered coarse-to-fine");
            prev_dim = dim;
            let data_off =
                u32::from_le_bytes([buf[off + 8], buf[off + 9], buf[off + 10], buf[off + 11]])
                    as usize;
            let data_sz =
                u32::from_le_bytes([buf[off + 12], buf[off + 13], buf[off + 14], buf[off + 15]])
                    as usize;
            if u32::from(dim) <= COARSE_MAX_DIM {
                assert!(data_off + data_sz <= coarse_end);
            }
        }
    }
}

/// Calibration shifts albedo/roughness into catalog ranges, manifest & budget
/// writers emit clean audit output, and `xtask assets --check` passes on disk.
#[test]
fn assets_calibration_manifest_and_check_command_succeed() {
    let mut img = gradient_image(8, 8);
    calibrate_albedo(
        &mut img,
        &Calibration {
            target_linear_rgb: Some([0.5, 0.5, 0.5]),
            neutralize_hue: true,
            variation_scale: 0.5,
            rough_remap: None,
        },
    );
    // Neutralized hue yields equal R, G, B on every pixel.
    for p in img.pixels.chunks_exact(4) {
        assert!((i32::from(p[0]) - i32::from(p[1])).abs() <= 1);
        assert!((i32::from(p[1]) - i32::from(p[2])).abs() <= 1);
    }

    let mut rough = gradient_image(8, 8);
    calibrate_roughness(
        &mut rough,
        &Calibration {
            rough_remap: Some([0.2, 0.4]),
            ..Calibration::RAW
        },
    );
    assert!(rough
        .pixels
        .chunks_exact(4)
        .all(|p| (50..=103).contains(&p[0])));

    let sample = vec![BuiltMaterialRecord {
        spec: &SCANNED_ASSETS[0],
        sources: vec![SourceRecord {
            map_key: "Diffuse",
            url: "https://example.com/diff.png".to_string(),
            sha256: "a".repeat(64),
        }],
        files: vec![BuiltFileRecord {
            path: "plaster.bc3.sbtex".to_string(),
            format: "bc3",
            width: 512,
            height: 512,
            mips: 8,
            bytes: 1024,
            sha256: "b".repeat(64),
        }],
    }];
    let json = render_manifest_json(&sample);
    assert!(json.contains("\"license\": \"CC0-1.0\""));
    assert!(json.contains("\"plaster.bc3.sbtex\""));

    let tmp = std::env::temp_dir().join(format!("simbiguity-xtask-assets-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    write_asset_budgets(&tmp, &sample).expect("write asset budgets");
    let budget_txt = fs::read_to_string(tmp.join("site/pkg-budget/assets/scanned_materials.txt"))
        .expect("read written budget");
    assert!(budget_txt.contains("# reason:"));
    assert!(budget_txt.contains("plaster.bc3.sbtex "));
    let _ = fs::remove_dir_all(&tmp);

    assets::run(&repo_root(), &["--check".to_string()]).expect("assets --check passes on repo");
    assert!(assets::run(&repo_root(), &["--bogus".to_string()]).is_err());
}

/// Acceptance value (`scanned_asset_manifest_complete == 0`): runs
/// `xtask::assets::run --check` and `repo_rules::scanned_assets::audit_scanned_assets`
/// across all shipped CC0 `.sbtex` bundles and verifies every catalog material
/// mapped in `simbiguity_render::catalog_material` resolves to a verified
/// manifest entry with complete license and SHA-256 checksum metadata.
#[test]
fn scanned_asset_manifest_complete() {
    let _heavy = crate::acceptance_tests::tests::shared_heavy_cpu();
    let root = repo_root();
    assets::run(&root, &["--check".to_string()]).expect("xtask assets --check passes on repo");

    let audit =
        repo_rules::scanned_assets::audit_scanned_assets(&root).expect("audit scanned assets");
    assert_eq!(
        audit.missing_metadata_or_checksum, 0,
        "assets missing license/source/checksum: {:?}",
        audit.errors
    );
    assert!(
        audit.errors.is_empty(),
        "scanned asset manifest errors: {:?}",
        audit.errors
    );
    assert_eq!(audit.disk_files, SCANNED_ASSETS.len() * 3);
    assert_eq!(audit.manifest_files, SCANNED_ASSETS.len() * 3);

    let budget_errs =
        repo_rules::scanned_assets::audit_asset_budgets(&root).expect("audit asset budgets");
    assert!(
        budget_errs.is_empty(),
        "scanned asset budget errors: {budget_errs:?}"
    );

    assert_eq!(assets::SCANNED_BASE_SIZE, 512);
    assert_eq!(assets::SCANNED_DETAIL_SIZE, 256);
    for spec in SCANNED_ASSETS {
        for mat_id in spec.catalog_materials {
            let mapped = simbiguity_render::catalog_material::scanned_set_for(mat_id)
                .unwrap_or_else(|| panic!("catalog material {mat_id} missing scanned_set_for"));
            assert_eq!(mapped.id, spec.id);
        }
    }
}

/// Acceptance value (`house_detail_energy_vs_reference <= 0.5`): verifies the
/// house realism floor pins `detail_energy <= 0.5` and scores the progressive
/// scanned-surface house scene against the path-traced reference well under 0.5.
#[test]
fn house_detail_energy_vs_reference() {
    let floor_text = fs::read_to_string(repo_root().join("site/realism-floor.txt"))
        .expect("read realism-floor.txt");
    let floors = parse_floors(&floor_text).expect("parse realism floors");
    let house_floor = floors.get("house").expect("house floor present");
    let max_detail = house_floor
        .max_detail_energy
        .expect("house detail_energy floor present");
    assert!(
        max_detail <= 0.5,
        "house detail_energy floor must be <= 0.5, got {max_detail}"
    );

    let spec = build_demo("house").expect("build house demo");
    assert!(
        spec.scene
            .texture_bindings
            .iter()
            .any(|b| matches!(b.source, simbiguity_render::MaterialSource::Scanned(_))),
        "house scene must bind scanned CC0 materials"
    );
    let (score, _, _, _) = score_scene(
        spec.slug,
        spec.title,
        &spec.scene,
        &spec.camera,
        64,
        40,
        4,
        None,
    );
    assert!(
        score.detail_energy <= 0.5,
        "house detail_energy vs reference must be <= 0.5, got {:.4}",
        score.detail_energy
    );
}

/// Target acceptance value (`landscape_detail_energy_vs_reference <= 0.5`):
/// verifies the landscape realism floor pins `detail_energy <= 0.5`, that the
/// canonical landscape scene enables layered terrain splatting, and that it
/// scores `detail_energy <= 0.5` against the CPU path-traced reference.
#[test]
fn landscape_detail_energy_vs_reference() {
    let floor_text = fs::read_to_string(repo_root().join("site/realism-floor.txt"))
        .expect("read realism-floor.txt");
    let floors = parse_floors(&floor_text).expect("parse realism floors");
    let landscape_floor = floors.get("landscape").expect("landscape floor present");
    let max_detail = landscape_floor
        .max_detail_energy
        .expect("landscape detail_energy floor present");
    assert!(
        max_detail <= 0.5,
        "landscape detail_energy floor must be <= 0.5, got {max_detail}"
    );

    let hf = simbiguity_render_wasm::landscape_scene::ActiveHeightfield::Hills(
        simbiguity_render::ProceduralTerrain::default(),
    );
    let (scene, _lighting) = simbiguity_render_wasm::landscape_scene::build_landscape_scene(
        &hf,
        simbiguity_render_wasm::landscape_scene::WorldKind::Hills,
        17.75,
        2.0,
    );
    let terrain = scene.terrain.as_ref().expect("landscape scene has terrain");
    assert!(
        terrain.clipmap.layered_splat && terrain.material.maps.terrain_splat,
        "landscape terrain must enable layered terrain splatting"
    );
    let spec = build_demo("landscape").expect("build landscape demo");
    let (score, _, _, _) =
        score_scene(spec.slug, spec.title, &scene, &spec.camera, 64, 40, 4, None);
    assert!(
        score.detail_energy <= 0.5,
        "landscape detail_energy vs reference must be <= 0.5, got {:.4}",
        score.detail_energy
    );
}

/// Verifies `assets_foliage` botanical cutout masks (broadleaf + conifer),
/// neutral-bright luminance normalization, matte cuticle roughness, RGB edge
/// dilation, and Castano alpha-coverage-preserving mipmaps.
#[test]
fn foliage_cutout_dilation_and_coverage_preserving_mips() {
    use crate::assets_foliage::{
        apply_foliage_cutout, build_cutout_mip_chain, eval_cutout_sample, CutoutKind,
    };

    for kind in [CutoutKind::Broadleaf, CutoutKind::Conifer] {
        let mut hit_opaque = 0usize;
        let mut hit_empty = 0usize;
        for y in 0..32 {
            let v = (f64::from(y) + 0.5) / 32.0;
            for x in 0..32 {
                let u = (f64::from(x) + 0.5) / 32.0;
                let (alpha, shade, nx, ny, _) = eval_cutout_sample(kind, u, v);
                assert!((0.0..=1.0).contains(&alpha));
                assert!(shade > 0.0 && nx.is_finite() && ny.is_finite());
                if alpha >= 0.5 {
                    hit_opaque += 1;
                } else {
                    hit_empty += 1;
                }
            }
        }
        assert!(hit_opaque > 80 && hit_empty > 80);

        let mut albedo = gradient_image(32, 32);
        let mut surface = gradient_image(32, 32);
        apply_foliage_cutout(&mut albedo, &mut surface, kind);
        let dilated = albedo
            .pixels
            .chunks_exact(4)
            .filter(|p| p[3] < 32 && (p[0] > 0 || p[1] > 0 || p[2] > 0))
            .count();
        assert!(dilated > 10, "expected dilated transparent RGB pixels");
        assert!(surface.pixels.chunks_exact(4).all(|p| p[2] >= 178));

        let mips = build_cutout_mip_chain(&albedo, 0.45);
        assert!(mips.len() >= 3);
        let cov = |img: &simbiguity_texture::Image| {
            img.pixels
                .chunks_exact(4)
                .filter(|p| f64::from(p[3]) >= 0.45 * 255.0)
                .count() as f64
                / (img.width * img.height) as f64
        };
        let c0 = cov(&mips[0]);
        let c1 = cov(&mips[1]);
        assert!(
            (c1 - c0).abs() <= 0.14,
            "Castano mip coverage drifted too far: mip0={c0:.3}, mip1={c1:.3}"
        );
    }
}
