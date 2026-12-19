//! Manifest serialization, upsert, and disk-integrity audit for CC0 `.sbmesh`
//! assets (`site/models/manifest.json`).

use std::fs;
use std::path::Path;

use repo_rules::json::{self, Json};
use repo_rules::scanned_assets::{is_valid_sha256_hex, sha256_hex};
use simbiguity_render::sbmesh::Model;

use crate::import_cc0_models::{MODELS_REL_DIR, MODEL_MANIFEST_REL_PATH};
use crate::import_mesh::ImportedLodInfo;

/// Record serialized into `site/models/manifest.json`.
pub struct ModelManifestEntry {
    pub id: String,
    pub file: String,
    pub category: String,
    pub source_id: String,
    pub source_url: String,
    pub provider: String,
    pub license: String,
    pub license_url: String,
    pub bytes: u64,
    pub sha256: String,
    pub catalog_materials: Vec<String>,
    pub lods: Vec<ImportedLodInfo>,
    pub collider_triangles: usize,
    pub bounds_m: [f64; 3],
}

/// Renders `site/models/manifest.json` from imported CC0 model entries.
pub fn render_model_manifest_json(entries: &[ModelManifestEntry]) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str("  \"version\": 1,\n");
    out.push_str("  \"format\": \"sbmesh-v1\",\n");
    out.push_str("  \"models\": [\n");
    for (i, e) in entries.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": \"{}\",\n", e.id));
        out.push_str(&format!("      \"file\": \"{}\",\n", e.file));
        out.push_str(&format!("      \"category\": \"{}\",\n", e.category));
        out.push_str(&format!("      \"sourceId\": \"{}\",\n", e.source_id));
        out.push_str(&format!("      \"sourceUrl\": \"{}\",\n", e.source_url));
        out.push_str(&format!("      \"provider\": \"{}\",\n", e.provider));
        out.push_str(&format!("      \"license\": \"{}\",\n", e.license));
        out.push_str(&format!("      \"licenseUrl\": \"{}\",\n", e.license_url));
        out.push_str(&format!("      \"bytes\": {},\n", e.bytes));
        out.push_str(&format!("      \"sha256\": \"{}\",\n", e.sha256));
        let mats: Vec<String> = e
            .catalog_materials
            .iter()
            .map(|m| format!("\"{m}\""))
            .collect();
        out.push_str(&format!(
            "      \"catalogMaterials\": [{}],\n",
            mats.join(", ")
        ));
        out.push_str(&format!(
            "      \"boundsMetres\": [{:.4}, {:.4}, {:.4}],\n",
            e.bounds_m[0], e.bounds_m[1], e.bounds_m[2]
        ));
        out.push_str(&format!(
            "      \"colliderTriangles\": {},\n",
            e.collider_triangles
        ));
        out.push_str("      \"lods\": [\n");
        for (li, l) in e.lods.iter().enumerate() {
            let comma = if li + 1 < e.lods.len() { "," } else { "" };
            let below = match l.below_pixels {
                Some(px) => format!("{px:.2}"),
                None => "null".to_string(),
            };
            out.push_str(&format!(
                "        {{\"level\": {}, \"triangles\": {}, \"vertices\": {}, \"errorM\": {:.6}, \"belowPixels\": {}}}{comma}\n",
                l.level, l.triangles, l.vertices, l.error_m, below
            ));
        }
        out.push_str("      ]\n");
        let comma = if i + 1 < entries.len() { "," } else { "" };
        out.push_str(&format!("    }}{comma}\n"));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

fn parse_manifest_entry(item: &Json, skip_id: &str) -> Option<ModelManifestEntry> {
    let id = item
        .get("id")
        .and_then(Json::as_str)
        .unwrap_or("")
        .to_string();
    if id == skip_id || id.is_empty() {
        return None;
    }
    let lods = item
        .get("lods")
        .map(Json::items)
        .unwrap_or(&[])
        .iter()
        .map(|l| ImportedLodInfo {
            level: l.get("level").and_then(Json::as_usize).unwrap_or(0),
            triangles: l.get("triangles").and_then(Json::as_usize).unwrap_or(0),
            vertices: l.get("vertices").and_then(Json::as_usize).unwrap_or(0),
            error_m: l.get("errorM").and_then(Json::as_f64).unwrap_or(0.0),
            below_pixels: l.get("belowPixels").and_then(Json::as_f64),
        })
        .collect();
    let bounds_m = item
        .get("boundsMetres")
        .and_then(Json::floats::<3>)
        .unwrap_or([0.0; 3]);
    let str_field = |k: &str, default: &str| {
        item.get(k)
            .and_then(Json::as_str)
            .unwrap_or(default)
            .to_string()
    };
    Some(ModelManifestEntry {
        id,
        file: str_field("file", ""),
        category: str_field("category", "prop"),
        source_id: str_field("sourceId", ""),
        source_url: str_field("sourceUrl", ""),
        provider: str_field("provider", "Poly Haven"),
        license: str_field("license", "CC0-1.0"),
        license_url: str_field(
            "licenseUrl",
            "https://creativecommons.org/publicdomain/zero/1.0/",
        ),
        bytes: item.get("bytes").and_then(Json::as_f64).unwrap_or(0.0) as u64,
        sha256: str_field("sha256", ""),
        catalog_materials: item
            .get("catalogMaterials")
            .map(Json::items)
            .unwrap_or(&[])
            .iter()
            .filter_map(Json::as_str)
            .map(str::to_string)
            .collect(),
        lods,
        collider_triangles: item
            .get("colliderTriangles")
            .and_then(Json::as_usize)
            .unwrap_or(0),
        bounds_m,
    })
}

/// Appends or updates one entry in a model manifest file on disk.
pub fn upsert_manifest_entry(
    manifest_path: &Path,
    entry: ModelManifestEntry,
) -> Result<(), String> {
    let mut entries = Vec::new();
    if manifest_path.is_file() {
        let text = fs::read_to_string(manifest_path)
            .map_err(|e| format!("reading {}: {e}", manifest_path.display()))?;
        let parsed = json::parse(&text)
            .map_err(|e| format!("parsing {}: {e:?}", manifest_path.display()))?;
        if let Some(arr) = parsed.get("models") {
            for item in arr.items() {
                if let Some(existing) = parse_manifest_entry(item, &entry.id) {
                    entries.push(existing);
                }
            }
        }
    }
    entries.push(entry);
    let rendered = render_model_manifest_json(&entries);
    if let Some(parent) = manifest_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("creating {}: {e}", parent.display()))?;
    }
    fs::write(manifest_path, rendered)
        .map_err(|e| format!("writing {}: {e}", manifest_path.display()))
}

/// Audits `site/models/manifest.json` against shipped `.sbmesh` files on disk.
pub fn check_manifest(repo_root: &Path) -> Result<(), String> {
    let manifest_path = repo_root.join(MODEL_MANIFEST_REL_PATH);
    let models_dir = repo_root.join(MODELS_REL_DIR);
    let text = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("reading {}: {e}", manifest_path.display()))?;
    let root = json::parse(&text).map_err(|e| format!("parsing model manifest: {e:?}"))?;
    let models = root
        .get("models")
        .ok_or("model manifest missing `models` array")?
        .items();
    if models.is_empty() {
        return Err("model manifest lists zero models".into());
    }
    for (idx, m) in models.iter().enumerate() {
        verify_manifest_model(&models_dir, idx, m)?;
    }
    eprintln!(
        "import-cc0-models --check: OK ({} scanned CC0 models verified)",
        models.len()
    );
    Ok(())
}

fn verify_manifest_model(models_dir: &Path, idx: usize, m: &Json) -> Result<(), String> {
    let id = m
        .get("id")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("models[{idx}] missing id"))?;
    let file = m
        .get("file")
        .and_then(Json::as_str)
        .ok_or_else(|| format!("models[{idx}] missing file"))?;
    let license = m.get("license").and_then(Json::as_str).unwrap_or("");
    if license != "CC0-1.0" {
        return Err(format!("model `{id}` has non-CC0 license `{license}`"));
    }
    let source_url = m.get("sourceUrl").and_then(Json::as_str).unwrap_or("");
    if !source_url.starts_with("https://") {
        return Err(format!("model `{id}` has invalid sourceUrl `{source_url}`"));
    }
    let sha = m.get("sha256").and_then(Json::as_str).unwrap_or("");
    if !is_valid_sha256_hex(sha) {
        return Err(format!("model `{id}` has invalid sha256 `{sha}`"));
    }
    let expected_bytes = m.get("bytes").and_then(Json::as_f64).unwrap_or(-1.0) as u64;
    let full = models_dir.join(file);
    let bytes = fs::read(&full).map_err(|e| format!("reading {}: {e}", full.display()))?;
    if bytes.len() as u64 != expected_bytes {
        return Err(format!(
            "model `{id}` byte length mismatch: disk {} != manifest {}",
            bytes.len(),
            expected_bytes
        ));
    }
    let actual = sha256_hex(&bytes);
    if actual != sha {
        return Err(format!(
            "model `{id}` sha256 mismatch: disk {actual} != manifest {sha}"
        ));
    }
    let decoded = Model::decode(&bytes).map_err(|e| format!("decoding {file}: {e}"))?;
    if decoded.lods.is_empty() {
        return Err(format!("model `{id}` has no LOD chain"));
    }
    if decoded.collider.is_none() {
        return Err(format!("model `{id}` has no lowest-LOD collider"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(id: &str) -> ModelManifestEntry {
        ModelManifestEntry {
            id: id.into(),
            file: format!("{id}.sbmesh"),
            category: "household".into(),
            source_id: format!("{id}_01"),
            source_url: format!("https://polyhaven.com/a/{id}_01"),
            provider: "Poly Haven".into(),
            license: "CC0-1.0".into(),
            license_url: "https://creativecommons.org/publicdomain/zero/1.0/".into(),
            bytes: 1234,
            sha256: "a".repeat(64),
            catalog_materials: vec!["porcelain".into()],
            lods: vec![
                ImportedLodInfo {
                    level: 0,
                    triangles: 400,
                    vertices: 220,
                    error_m: 0.0,
                    below_pixels: None,
                },
                ImportedLodInfo {
                    level: 1,
                    triangles: 140,
                    vertices: 80,
                    error_m: 0.002,
                    below_pixels: Some(48.5),
                },
            ],
            collider_triangles: 48,
            bounds_m: [0.18, 0.26, 0.18],
        }
    }

    /// `render_model_manifest_json` and `upsert_manifest_entry` round-trip
    /// manifest entries and replace existing ids without duplicating them.
    #[test]
    fn manifest_render_and_upsert_round_trip() {
        let dir = std::env::temp_dir().join(format!("xtask-cc0-manifest-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("manifest.json");

        upsert_manifest_entry(&path, sample_entry("ceramic_vase")).unwrap();
        upsert_manifest_entry(&path, sample_entry("brass_vase")).unwrap();
        // Upserting the same id replaces rather than duplicating.
        let mut updated = sample_entry("ceramic_vase");
        updated.bytes = 5678;
        upsert_manifest_entry(&path, updated).unwrap();

        let text = fs::read_to_string(&path).unwrap();
        let parsed = json::parse(&text).unwrap();
        let models = parsed.get("models").unwrap().items();
        assert_eq!(models.len(), 2);
        assert!(text.contains("\"bytes\": 5678"));
        let _ = fs::remove_dir_all(&dir);
    }

    /// `check_manifest` verifies every shipped CC0 `.sbmesh` file listed in
    /// `site/models/manifest.json` on disk (license, checksum, LODs, collider).
    #[test]
    fn shipped_cc0_models_pass_manifest_audit() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        check_manifest(root).expect("shipped site/models/manifest.json must verify cleanly");
    }

    /// Target acceptance test (`lod_chain_error_bound` <= 1 px): verifies the
    /// importer's `default_lod_specs` and every shipped CC0 `.sbmesh` model's
    /// LOD chain keep screen-space projected geometric error <= 1.0 px at the
    /// switch distance and across the cross-fade band chosen by
    /// `simbiguity_render::cull::select_lod_chain`.
    #[test]
    fn lod_chain_error_bound() {
        let specs = crate::import_mesh::default_lod_specs();
        assert!(!specs.is_empty(), "default_lod_specs must define LOD tiers");
        for spec in &specs {
            assert!(
                spec.max_error_px <= 1.0,
                "default LOD spec error bound {} px exceeds 1.0 px",
                spec.max_error_px
            );
        }

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let models_dir = root.join("site/models");
        let text = fs::read_to_string(models_dir.join("manifest.json")).unwrap();
        let parsed = json::parse(&text).unwrap();
        let models = parsed.get("models").unwrap().items();
        assert!(!models.is_empty());

        let fade_band = simbiguity_render::cull::DEFAULT_LOD_FADE_BAND;
        for m in models {
            let id = m.get("id").and_then(Json::as_str).unwrap();
            let file = m.get("file").and_then(Json::as_str).unwrap();
            let bytes = fs::read(models_dir.join(file)).unwrap();
            let decoded = Model::decode(&bytes).unwrap();
            assert!(!decoded.lods.is_empty(), "model `{id}` must carry LODs");

            let bounds = decoded.bounds();
            let radius = ((bounds.max - bounds.min).length() * 0.5).max(1e-4);
            let thresholds: Vec<f64> = decoded.lods.iter().map(|l| l.below_pixels as f64).collect();
            for (idx, lod) in decoded.lods.iter().enumerate() {
                let below = lod.below_pixels as f64;
                let err_m = lod.error_m as f64;
                if idx > 0 {
                    assert!(
                        below < thresholds[idx - 1],
                        "model `{id}` LOD thresholds must strictly descend"
                    );
                }
                let crossfade_top_px = below * (1.0 + 0.5 * fade_band);
                let projected_err_px = (err_m / (2.0 * radius)) * crossfade_top_px;
                assert!(
                    projected_err_px <= 1.0,
                    "model `{id}` LOD {} projected error {projected_err_px:.4} px exceeds 1.0 px (error_m={err_m}, r={radius}, below={below})",
                    idx + 1,
                );
                // Confirm `select_lod_chain` enters the dithered cross-fade band at `below`
                // and switches cleanly to LOD `idx + 1` below the threshold.
                let at_band =
                    simbiguity_render::cull::select_lod_chain(&thresholds, below, fade_band);
                assert_eq!(
                    (at_band.primary, at_band.secondary),
                    (idx, Some(idx + 1)),
                    "model `{id}` LOD {} cross-fade did not activate at {below} px (got {at_band:?})",
                    idx + 1
                );
                let below_switch =
                    simbiguity_render::cull::select_lod_chain(&thresholds, below * 0.99, 0.0);
                assert!(
                    below_switch.primary > idx,
                    "model `{id}` LOD {} was not selected below {below} px (got primary={})",
                    idx + 1,
                    below_switch.primary
                );
            }
        }
    }
}
