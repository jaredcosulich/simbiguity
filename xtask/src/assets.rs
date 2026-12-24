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
use crate::fit_material_fetch::{curl_download, curl_text, extract_polyhaven_png_url};
use crate::png_decode::decode_png;

/// Base resolution (texels) for shipped scanned `.sbtex` albedo & surface maps.
pub const SCANNED_BASE_SIZE: u32 = 512;
/// Mid high-resolution tier (texels) stored in `.hi.sbtex` containers.
pub const SCANNED_MID_SIZE: u32 = 1024;
/// Top high-resolution tier (texels) stored in desktop BC3 `.hi.sbtex` containers.
pub const SCANNED_HI_SIZE: u32 = 2048;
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
    resolution: &str,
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
        ("Diffuse", "diff"),
        ("nor_gl", "nor_gl"),
        ("Rough", "rough"),
        ("Displacement", "disp"),
        ("AO", "ao"),
    ];

    let mut records = Vec::with_capacity(5);
    let mut raw_bytes: Vec<Vec<u8>> = Vec::with_capacity(5);
    for (key, stem) in MAP_SPECS {
        let url = extract_polyhaven_png_url(&meta, key, resolution)
            .ok_or_else(|| format!("missing {resolution} png URL for {asset_id}/{key}"))?;
        let fname = format!("{stem}_{resolution}.png");
        let dest = dir.join(&fname);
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

fn write_hi_container(
    out_dir: &Path,
    spec: &'static ScannedAssetSpec,
    albedo_hi: &[simbiguity_texture::Image],
    surface_hi: &[simbiguity_texture::Image],
    fmt: GpuFormat,
) -> Result<BuiltFileRecord, String> {
    let container = encode_sbtex_bundle(albedo_hi, surface_hi, &[], fmt)?;
    let file_name = format!("{}.{}", spec.id, fmt.hi_file_ext());
    let dest = out_dir.join(&file_name);
    fs::write(&dest, &container).map_err(|e| format!("writing {}: {e}", dest.display()))?;
    let digest = sha256_hex(&container);
    let top_dim = albedo_hi.iter().map(|m| m.width).max().unwrap_or(0);
    eprintln!(
        "  -> {} ({} bytes, top {}px, sha256 {}…)",
        file_name,
        container.len(),
        top_dim,
        &digest[..12]
    );
    Ok(BuiltFileRecord {
        path: file_name,
        format: fmt.tag(),
        width: top_dim,
        height: top_dim,
        mips: albedo_hi.len() as u32,
        bytes: container.len() as u64,
        sha256: digest,
    })
}

fn build_one_material(
    spec: &'static ScannedAssetSpec,
    cache_dir: &Path,
    out_dir: &Path,
) -> Result<BuiltMaterialRecord, String> {
    let (mut sources, [diff_b, nor_b, rough_b, disp_b, ao_b]) =
        fetch_polyhaven_five_maps(cache_dir, spec.source_id, "1k")?;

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

    let mut files = Vec::with_capacity(ALL_FORMATS.len() + 2);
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

    if spec.max_tier >= SCANNED_MID_SIZE {
        let (alb_hi_bc3, surf_hi_bc3, alb_hi_1k, surf_hi_1k) = if spec.max_tier >= SCANNED_HI_SIZE {
            let (sources_2k, [diff2_b, nor2_b, rough2_b, disp2_b, ao2_b]) =
                fetch_polyhaven_five_maps(cache_dir, spec.source_id, "2k")?;
            sources.extend(sources_2k);

            let mut diff2 =
                decode_png(&diff2_b).map_err(|e| format!("{} Diffuse 2k: {e}", spec.id))?;
            let nor2 = decode_png(&nor2_b).map_err(|e| format!("{} nor_gl 2k: {e}", spec.id))?;
            let mut rough2 =
                decode_png(&rough2_b).map_err(|e| format!("{} Rough 2k: {e}", spec.id))?;
            let disp2 =
                decode_png(&disp2_b).map_err(|e| format!("{} Displacement 2k: {e}", spec.id))?;
            let ao2 = decode_png(&ao2_b).map_err(|e| format!("{} AO 2k: {e}", spec.id))?;

            calibrate_albedo(&mut diff2, &spec.calibration);
            calibrate_roughness(&mut rough2, &spec.calibration);

            let alb2 = pack_albedo_height(&diff2, &disp2, SCANNED_HI_SIZE);
            let surf2 = pack_surface_nxy_r_ao(&nor2, &rough2, &ao2, SCANNED_HI_SIZE);
            let alb_chain = build_mip_chain(&alb2, true, false);
            let surf_chain = build_mip_chain(&surf2, false, true);
            let alb_2k_1k = alb_chain
                .iter()
                .filter(|m| m.width > SCANNED_BASE_SIZE)
                .cloned()
                .collect::<Vec<_>>();
            let surf_2k_1k = surf_chain
                .iter()
                .filter(|m| m.width > SCANNED_BASE_SIZE)
                .cloned()
                .collect::<Vec<_>>();
            let alb_1k = alb_2k_1k
                .iter()
                .filter(|m| m.width == SCANNED_MID_SIZE)
                .cloned()
                .collect::<Vec<_>>();
            let surf_1k = surf_2k_1k
                .iter()
                .filter(|m| m.width == SCANNED_MID_SIZE)
                .cloned()
                .collect::<Vec<_>>();
            (alb_2k_1k, surf_2k_1k, alb_1k, surf_1k)
        } else {
            let alb1 = pack_albedo_height(&diff, &disp, SCANNED_MID_SIZE);
            let surf1 = pack_surface_nxy_r_ao(&nor, &rough, &ao, SCANNED_MID_SIZE);
            (
                vec![alb1.clone()],
                vec![surf1.clone()],
                vec![alb1],
                vec![surf1],
            )
        };

        files.push(write_hi_container(
            out_dir,
            spec,
            &alb_hi_bc3,
            &surf_hi_bc3,
            GpuFormat::Bc3,
        )?);
        files.push(write_hi_container(
            out_dir,
            spec,
            &alb_hi_1k,
            &surf_hi_1k,
            GpuFormat::Astc4x4,
        )?);
    }

    Ok(BuiltMaterialRecord {
        spec,
        sources,
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_texture::Image;

    /// Verifies `write_hi_container` encodes a high-res `.sbtex` bundle,
    /// writes it to disk, and returns matching file metadata and sha256.
    #[test]
    fn write_hi_container_writes_valid_sbtex_and_record() {
        let dir = std::env::temp_dir().join(format!(
            "simbiguity-write-hi-container-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");

        let img = Image {
            width: 8,
            height: 8,
            pixels: vec![128u8; 8 * 8 * 4],
        };
        let spec = &SCANNED_ASSETS[0];
        let rec = write_hi_container(
            &dir,
            spec,
            std::slice::from_ref(&img),
            std::slice::from_ref(&img),
            GpuFormat::Bc3,
        )
        .expect("write hi container");
        assert!(rec.path.starts_with(spec.id));
        assert_eq!(rec.width, 8);
        assert_eq!(rec.height, 8);
        assert_eq!(rec.mips, 1);
        assert!(rec.bytes > 0);
        assert_eq!(rec.sha256.len(), 64);
        assert!(dir.join(&rec.path).is_file());

        let _ = fs::remove_dir_all(&dir);
    }
}
