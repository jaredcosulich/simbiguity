//! Scanned CC0 3D model pipeline (`cargo run -p xtask -- import-cc0-models`).
//!
//! Fetches public-domain (CC0-1.0) photogrammetry scans and modelled assets
//! from Poly Haven (`api.polyhaven.com/files/<slug>`), imports each through
//! [`crate::import_mesh`] with automatic QEM LOD chain generation, lowest-LOD
//! physics collider export, and catalog material mapping, then writes compact
//! `.sbmesh` bundles, `.import.txt` logs, and `site/models/manifest.json` with
//! license metadata and SHA-256 checksums.

use std::fs;
use std::path::{Path, PathBuf};

use repo_rules::json::{self, Json};
use repo_rules::scanned_assets::sha256_hex;
use simbiguity_geometry::LodSpec;

use crate::fit_material_fetch::{curl_download, curl_text};
pub use crate::import_cc0_manifest::{
    check_manifest, render_model_manifest_json, upsert_manifest_entry, ModelManifestEntry,
};
use crate::import_mesh::{import_gltf_path_with_options, ImportOptions};

/// Relative path to shipped `.sbmesh` models.
pub const MODELS_REL_DIR: &str = "site/models";
/// Relative path to the scanned CC0 model license & checksum manifest.
pub const MODEL_MANIFEST_REL_PATH: &str = "site/models/manifest.json";

/// One curated Poly Haven CC0-1.0 scanned or modelled asset.
pub struct ScannedModelSpec {
    /// Local filename stem under `site/models/<id>.sbmesh`.
    pub id: &'static str,
    /// Poly Haven asset slug.
    pub source_id: &'static str,
    /// Human-readable category (`"rock"`, `"household"`, `"furniture"`).
    pub category: &'static str,
    /// Maximum LOD 0 triangles after QEM decimation of the source scan.
    pub max_lod0_triangles: usize,
    /// Optional explicit catalog material id override (`None` = auto-inferred).
    pub catalog_material: Option<&'static str>,
    /// Optional target bounding-sphere radius (metres) for normalised props/rocks.
    pub target_radius_m: Option<f64>,
    /// Optional target height (metres) for ergonomic tabletop/shelf props.
    pub target_height_m: Option<f64>,
    /// Centre around origin (rocks) vs rest `min.y` on floor `y = 0` (room props).
    pub origin_center: bool,
    /// LOD simplification ratios (`ratio`, `min_triangles`).
    pub lods: &'static [(f64, usize)],
}

/// Curated Poly Haven CC0-1.0 models imported into `site/models/`.
pub const SCANNED_MODELS: &[ScannedModelSpec] = &[
    ScannedModelSpec {
        id: "boulder_01",
        source_id: "boulder_01",
        category: "rock",
        max_lod0_triangles: 720,
        catalog_material: Some("granite"),
        target_radius_m: Some(1.0),
        target_height_m: None,
        origin_center: true,
        lods: &[(0.35, 64), (0.12, 24)],
    },
    ScannedModelSpec {
        id: "boulder_02",
        source_id: "namaqualand_boulder_03",
        category: "rock",
        max_lod0_triangles: 720,
        catalog_material: Some("slate"),
        target_radius_m: Some(1.0),
        target_height_m: None,
        origin_center: true,
        lods: &[(0.35, 64), (0.12, 24)],
    },
    ScannedModelSpec {
        id: "ceramic_vase",
        source_id: "ceramic_vase_01",
        category: "household",
        max_lod0_triangles: 520,
        catalog_material: Some("porcelain"),
        target_radius_m: None,
        target_height_m: Some(0.26),
        origin_center: false,
        lods: &[(0.38, 48), (0.14, 24)],
    },
    ScannedModelSpec {
        id: "brass_vase",
        source_id: "brass_vase_01",
        category: "household",
        max_lod0_triangles: 520,
        catalog_material: Some("brass"),
        target_radius_m: None,
        target_height_m: Some(0.25),
        origin_center: false,
        lods: &[(0.38, 48), (0.14, 24)],
    },
    ScannedModelSpec {
        id: "alarm_clock",
        source_id: "alarm_clock_01",
        category: "household",
        max_lod0_triangles: 560,
        catalog_material: None,
        target_radius_m: None,
        target_height_m: None,
        origin_center: false,
        lods: &[(0.40, 48), (0.16, 24)],
    },
    ScannedModelSpec {
        id: "brass_lantern",
        source_id: "Lantern_01",
        category: "household",
        max_lod0_triangles: 560,
        catalog_material: Some("brass"),
        target_radius_m: None,
        target_height_m: Some(0.28),
        origin_center: false,
        lods: &[(0.38, 48), (0.14, 24)],
    },
    ScannedModelSpec {
        id: "scanned_chair",
        source_id: "dining_chair_02",
        category: "furniture",
        max_lod0_triangles: 760,
        catalog_material: Some("oak"),
        target_radius_m: None,
        target_height_m: None,
        origin_center: false,
        lods: &[(0.38, 64), (0.15, 32)],
    },
];

/// CLI entry point for `cargo run -p xtask -- import-cc0-models [--check] [--cache-dir <dir>]`.
pub fn run(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let mut check_only = false;
    let mut cache_dir = repo_root.join(".codeyam/tmp/cc0-models");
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
        return check_manifest(repo_root);
    }

    let out_dir = repo_root.join(MODELS_REL_DIR);
    fs::create_dir_all(&out_dir).map_err(|e| format!("creating {}: {e}", out_dir.display()))?;
    fs::create_dir_all(&cache_dir).map_err(|e| format!("creating {}: {e}", cache_dir.display()))?;

    let mut entries = Vec::with_capacity(SCANNED_MODELS.len());
    for spec in SCANNED_MODELS {
        eprintln!(
            "import-cc0-models: [{}] fetching & importing `{}`...",
            spec.id, spec.source_id
        );
        entries.push(build_one_model(spec, &cache_dir, &out_dir)?);
    }

    let manifest_path = repo_root.join(MODEL_MANIFEST_REL_PATH);
    let manifest_json = render_model_manifest_json(&entries);
    fs::write(&manifest_path, manifest_json)
        .map_err(|e| format!("writing {}: {e}", manifest_path.display()))?;

    check_manifest(repo_root)?;
    eprintln!(
        "import-cc0-models: wrote {} CC0 scanned model(s) + manifest to {}",
        entries.len(),
        out_dir.display()
    );
    Ok(())
}

fn fetch_polyhaven_gltf(cache_dir: &Path, slug: &str) -> Result<PathBuf, String> {
    let dir = cache_dir.join(slug);
    fs::create_dir_all(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    let meta_path = dir.join("files.json");
    let meta = if meta_path.is_file() {
        fs::read_to_string(&meta_path)
            .map_err(|e| format!("reading {}: {e}", meta_path.display()))?
    } else {
        let url = format!("https://api.polyhaven.com/files/{slug}");
        let text = curl_text(&url)?;
        fs::write(&meta_path, &text)
            .map_err(|e| format!("writing {}: {e}", meta_path.display()))?;
        text
    };

    let parsed = json::parse(&meta).map_err(|e| format!("{slug} files.json parse error: {e:?}"))?;
    let gltf_obj = parsed
        .get("gltf")
        .and_then(|g| g.get("1k"))
        .and_then(|k| k.get("gltf"))
        .ok_or_else(|| format!("{slug}: missing gltf.1k.gltf entry"))?;
    let gltf_url = gltf_obj
        .get("url")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{slug}: missing gltf.1k.gltf.url"))?;

    let gltf_name = gltf_url.rsplit('/').next().unwrap_or("model.gltf");
    let gltf_path = dir.join(gltf_name);
    if !gltf_path.is_file() {
        curl_download(gltf_url, &gltf_path)?;
    }

    if let Some(inc) = gltf_obj.get("include") {
        for key in inc.keys() {
            if !key.ends_with(".bin") {
                continue;
            }
            if let Some(bin_url) = inc
                .get(key)
                .and_then(|v| v.get("url"))
                .and_then(Json::as_str)
            {
                let bin_path = dir.join(key);
                if let Some(parent) = bin_path.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("creating {}: {e}", parent.display()))?;
                }
                if !bin_path.is_file() {
                    curl_download(bin_url, &bin_path)?;
                }
            }
        }
    }

    Ok(gltf_path)
}

fn build_one_model(
    spec: &ScannedModelSpec,
    cache_dir: &Path,
    out_dir: &Path,
) -> Result<ModelManifestEntry, String> {
    let gltf_path = fetch_polyhaven_gltf(cache_dir, spec.source_id)?;
    let opts = ImportOptions {
        max_lod0_triangles: Some(spec.max_lod0_triangles),
        lod_specs: spec
            .lods
            .iter()
            .map(|&(ratio, min_triangles)| LodSpec {
                ratio,
                min_triangles,
                max_error_px: 1.0,
            })
            .collect(),
        generate_collider: true,
        max_collider_triangles: 64,
        map_catalog_materials: true,
        catalog_material_override: spec.catalog_material.map(str::to_string),
        scale: 1.0,
        target_radius_m: spec.target_radius_m,
        target_height_m: spec.target_height_m,
        floor_center: !spec.origin_center,
        origin_center: spec.origin_center,
    };

    let imported = import_gltf_path_with_options(&gltf_path, &opts)
        .map_err(|e| format!("importing {}: {e}", spec.source_id))?;
    let bytes = imported.model.encode();
    let file_name = format!("{}.sbmesh", spec.id);
    let out_path = out_dir.join(&file_name);
    fs::write(&out_path, &bytes).map_err(|e| format!("writing {}: {e}", out_path.display()))?;
    let digest = sha256_hex(&bytes);

    let bounds = imported.model.bounds();
    let size = bounds.max - bounds.min;

    let mut log_lines: Vec<String> = Vec::new();
    log_lines.push(format!(
        "source: Poly Haven `{}` (CC0-1.0) https://polyhaven.com/a/{}",
        spec.source_id, spec.source_id
    ));
    if !imported.model.catalog_materials.is_empty() {
        log_lines.push(format!(
            "catalog materials: {}",
            imported.model.catalog_materials.join(", ")
        ));
    }
    for info in &imported.lod_info {
        match info.below_pixels {
            None => log_lines.push(format!(
                "LOD 0: {} vertices, {} triangles (base)",
                info.vertices, info.triangles
            )),
            Some(px) => log_lines.push(format!(
                "LOD {}: {} vertices, {} triangles, error {:.4} m, switch < {:.1} px",
                info.level, info.vertices, info.triangles, info.error_m, px
            )),
        }
    }
    log_lines.push(format!(
        "collider: {} triangles (from lowest LOD)",
        imported.collider_triangles
    ));
    log_lines.push(format!(
        "{} part(s), {} vertices, {} triangles, {} bytes (sha256 {}…)",
        imported.model.parts.len(),
        imported.model.vertex_count(),
        imported.model.triangle_count(),
        bytes.len(),
        &digest[..12]
    ));
    let log_path = out_dir.join(format!("{}.import.txt", spec.id));
    fs::write(&log_path, log_lines.join("\n") + "\n")
        .map_err(|e| format!("writing {}: {e}", log_path.display()))?;

    eprintln!(
        "  -> {} ({} bytes, {} LODs, LOD0 {} tris, collider {} tris, size {:.2}x{:.2}x{:.2} m)",
        file_name,
        bytes.len(),
        imported.lod_info.len(),
        imported.model.triangle_count(),
        imported.collider_triangles,
        size.x,
        size.y,
        size.z
    );

    Ok(ModelManifestEntry {
        id: spec.id.to_string(),
        file: file_name,
        category: spec.category.to_string(),
        source_id: spec.source_id.to_string(),
        source_url: format!("https://polyhaven.com/a/{}", spec.source_id),
        provider: "Poly Haven".to_string(),
        license: "CC0-1.0".to_string(),
        license_url: "https://creativecommons.org/publicdomain/zero/1.0/".to_string(),
        bytes: bytes.len() as u64,
        sha256: digest,
        catalog_materials: imported.model.catalog_materials,
        lods: imported.lod_info,
        collider_triangles: imported.collider_triangles,
        bounds_m: [size.x, size.y, size.z],
    })
}

#[cfg(test)]
mod tests {
    use super::run;

    /// Verifies `import_cc0_models::run` validates the committed manifest under
    /// `--check` and rejects unknown or incomplete CLI flags.
    #[test]
    fn run_checks_committed_manifest_and_rejects_bad_args() {
        let root = crate::paths::repo_root();
        assert!(run(&root, &["--unknown".to_string()]).is_err());
        assert!(run(&root, &["--cache-dir".to_string()]).is_err());
        run(&root, &["--check".to_string()]).expect("committed CC0 model manifest is valid");
    }
}
