//! Scanned CC0 material asset pipeline (`cargo run -p xtask -- assets`).
//!
//! Fetches free public-domain (CC0-1.0) scanned PBR sets from Poly Haven
//! (reusing `fit_material_fetch`), verifies source checksums, downscales and
//! packs `(albedo+height, Nxy+roughness+AO, high-pass detail)`, builds full
//! coarse-to-fine mip chains, compresses each into desktop BC3 and mobile
//! ETC2/ASTC `.sbtex` containers, writes `site/assets/materials/manifest.json`,
//! and updates the per-demo asset download ratchets under `site/pkg-budget/assets/`.

use std::fs;
use std::path::{Path, PathBuf};

use repo_rules::scanned_assets::{
    audit_asset_budgets, audit_scanned_assets, sha256_hex, ASSETS_REL_DIR, MANIFEST_REL_PATH,
};

use crate::assets_compress::{
    build_mip_chain, encode_sbtex_bundle, extract_detail_map, pack_albedo_height,
    pack_surface_nxy_r_ao, GpuFormat,
};
use crate::assets_foliage::{apply_foliage_cutout, build_cutout_mip_chain};
use crate::assets_manifest::{
    calibrate_albedo, calibrate_roughness, render_manifest_json, write_asset_budgets,
    BuiltFileRecord, BuiltMaterialRecord, ScannedAssetSpec, SourceRecord, SCANNED_ASSETS,
};
use crate::fit_material_fetch::{curl_download, curl_text, extract_polyhaven_1k_png_url};
use crate::png_decode::decode_png;

/// Base resolution (texels) for shipped scanned `.sbtex` albedo & surface maps.
pub const SCANNED_BASE_SIZE: u32 = 512;
/// Resolution (texels) for shipped scanned `.sbtex` fine-scale detail maps.
pub const SCANNED_DETAIL_SIZE: u32 = 256;

const ALL_FORMATS: [GpuFormat; 3] = [GpuFormat::Bc3, GpuFormat::Etc2Rgba8, GpuFormat::Astc4x4];

/// CLI entry point for `cargo run -p xtask -- assets [--check] [--cache-dir <dir>]`.
pub fn run(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let mut check_only = false;
    let mut cache_dir = repo_root.join(".codeyam/tmp/cc0-scans");
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--check" => check_only = true,
            "--cache-dir" => {
                i += 1;
                cache_dir = PathBuf::from(args.get(i).ok_or("--cache-dir needs a path")?);
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
        i += 1;
    }

    if check_only {
        let audit = audit_scanned_assets(repo_root)?;
        if !audit.errors.is_empty() {
            return Err(format!(
                "scanned asset manifest check failed:\n  - {}",
                audit.errors.join("\n  - ")
            ));
        }
        let budget_errs = audit_asset_budgets(repo_root)?;
        if !budget_errs.is_empty() {
            return Err(format!(
                "scanned asset budget check failed:\n  - {}",
                budget_errs.join("\n  - ")
            ));
        }
        eprintln!(
            "assets --check: OK ({} container files verified, 0 missing license/checksum)",
            audit.disk_files
        );
        return Ok(());
    }

    let out_dir = repo_root.join(ASSETS_REL_DIR);
    fs::create_dir_all(&out_dir).map_err(|e| format!("creating {}: {e}", out_dir.display()))?;
    fs::create_dir_all(&cache_dir).map_err(|e| format!("creating {}: {e}", cache_dir.display()))?;

    let mut built = Vec::with_capacity(SCANNED_ASSETS.len());
    for spec in SCANNED_ASSETS {
        eprintln!(
            "assets: [{}] fetching & compressing CC0 scan `{}`...",
            spec.id, spec.source_id
        );
        built.push(build_one_material(spec, &cache_dir, &out_dir)?);
    }

    let manifest_path = repo_root.join(MANIFEST_REL_PATH);
    let manifest_json = render_manifest_json(&built);
    fs::write(&manifest_path, manifest_json)
        .map_err(|e| format!("writing {}: {e}", manifest_path.display()))?;

    write_asset_budgets(repo_root, &built)?;

    let audit = audit_scanned_assets(repo_root)?;
    if !audit.errors.is_empty() {
        return Err(format!(
            "post-build manifest audit failed:\n  - {}",
            audit.errors.join("\n  - ")
        ));
    }
    let budget_errs = audit_asset_budgets(repo_root)?;
    if !budget_errs.is_empty() {
        return Err(format!(
            "post-build asset budget audit failed:\n  - {}",
            budget_errs.join("\n  - ")
        ));
    }

    eprintln!(
        "assets: wrote {} scanned CC0 material(s) ({} containers) + manifest to {}",
        built.len(),
        audit.disk_files,
        out_dir.display()
    );
    Ok(())
}

fn fetch_polyhaven_five_maps(
    cache_dir: &Path,
    asset_id: &str,
) -> Result<(Vec<SourceRecord>, [Vec<u8>; 5]), String> {
    let dir = cache_dir.join(asset_id);
    fs::create_dir_all(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    let meta_path = dir.join("files.json");
    let meta = if meta_path.is_file() {
        fs::read_to_string(&meta_path)
            .map_err(|e| format!("reading {}: {e}", meta_path.display()))?
    } else {
        let meta_url = format!("https://api.polyhaven.com/files/{asset_id}");
        let text = curl_text(&meta_url)?;
        fs::write(&meta_path, &text)
            .map_err(|e| format!("writing {}: {e}", meta_path.display()))?;
        text
    };

    const MAP_SPECS: [(&str, &str); 5] = [
        ("Diffuse", "diff_1k.png"),
        ("nor_gl", "nor_gl_1k.png"),
        ("Rough", "rough_1k.png"),
        ("Displacement", "disp_1k.png"),
        ("AO", "ao_1k.png"),
    ];

    let mut records = Vec::with_capacity(5);
    let mut raw_bytes: Vec<Vec<u8>> = Vec::with_capacity(5);
    for (key, fname) in MAP_SPECS {
        let url = extract_polyhaven_1k_png_url(&meta, key)
            .ok_or_else(|| format!("missing 1k png URL for {asset_id}/{key}"))?;
        let dest = dir.join(fname);
        if !dest.is_file() {
            curl_download(&url, &dest)?;
        }
        let bytes = fs::read(&dest).map_err(|e| format!("reading {}: {e}", dest.display()))?;
        let digest = sha256_hex(&bytes);
        records.push(SourceRecord {
            map_key: key,
            url,
            sha256: digest,
        });
        raw_bytes.push(bytes);
    }

    let arr: [Vec<u8>; 5] = raw_bytes
        .try_into()
        .map_err(|_| "expected 5 downloaded maps".to_string())?;
    Ok((records, arr))
}

fn build_one_material(
    spec: &'static ScannedAssetSpec,
    cache_dir: &Path,
    out_dir: &Path,
) -> Result<BuiltMaterialRecord, String> {
    let (sources, [diff_b, nor_b, rough_b, disp_b, ao_b]) =
        fetch_polyhaven_five_maps(cache_dir, spec.source_id)?;

    let mut diff = decode_png(&diff_b).map_err(|e| format!("{} Diffuse: {e}", spec.id))?;
    let nor = decode_png(&nor_b).map_err(|e| format!("{} nor_gl: {e}", spec.id))?;
    let mut rough = decode_png(&rough_b).map_err(|e| format!("{} Rough: {e}", spec.id))?;
    let disp = decode_png(&disp_b).map_err(|e| format!("{} Displacement: {e}", spec.id))?;
    let ao = decode_png(&ao_b).map_err(|e| format!("{} AO: {e}", spec.id))?;

    calibrate_albedo(&mut diff, &spec.calibration);
    calibrate_roughness(&mut rough, &spec.calibration);

    let mut albedo_height = pack_albedo_height(&diff, &disp, SCANNED_BASE_SIZE);
    let mut surface = pack_surface_nxy_r_ao(&nor, &rough, &ao, SCANNED_BASE_SIZE);
    let detail = extract_detail_map(&nor, &rough, &ao, SCANNED_DETAIL_SIZE);

    let albedo_mips = if let Some(cutout) = spec.cutout {
        apply_foliage_cutout(&mut albedo_height, &mut surface, cutout);
        build_cutout_mip_chain(&albedo_height, 0.45)
    } else {
        build_mip_chain(&albedo_height, true, false)
    };
    let surface_mips = build_mip_chain(&surface, false, true);
    let detail_mips = build_mip_chain(&detail, false, true);

    let mut files = Vec::with_capacity(ALL_FORMATS.len());
    for fmt in ALL_FORMATS {
        let container = encode_sbtex_bundle(&albedo_mips, &surface_mips, &detail_mips, fmt)?;
        let file_name = format!("{}.{}", spec.id, fmt.file_ext());
        let dest = out_dir.join(&file_name);
        fs::write(&dest, &container).map_err(|e| format!("writing {}: {e}", dest.display()))?;
        let digest = sha256_hex(&container);
        eprintln!(
            "  -> {} ({} bytes, sha256 {}…)",
            file_name,
            container.len(),
            &digest[..12]
        );
        files.push(BuiltFileRecord {
            path: file_name,
            format: fmt.tag(),
            width: SCANNED_BASE_SIZE,
            height: SCANNED_BASE_SIZE,
            mips: albedo_mips.len() as u32,
            bytes: container.len() as u64,
            sha256: digest,
        });
    }

    Ok(BuiltMaterialRecord {
        spec,
        sources,
        files,
    })
}
