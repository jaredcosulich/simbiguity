//! Scanned CC0 material specs, physical albedo/roughness calibration,
//! `site/assets/materials/manifest.json` emission, and per-asset ratchet
//! budget writer for `xtask assets`.

use std::fs;
use std::path::Path;

use repo_rules::scanned_assets::ASSET_BUDGETS_REL_DIR;
use repo_rules::wasm_budget::tightened_budget;

use crate::assets::SCANNED_DETAIL_SIZE;
use crate::assets_foliage::CutoutKind;

/// Color & roughness calibration applied to a scanned CC0 source so its
/// baked albedo and roughness align with `simbiguity-materials` dry/raw
/// physical reflectance while preserving 100% of the photographed surface detail.
pub struct Calibration {
    /// Optional target linear RGB mean; `None` keeps the scan's raw albedo untouched.
    pub target_linear_rgb: Option<[f64; 3]>,
    /// If `true`, removes source dye hue (using luminance) before applying `target_linear_rgb`.
    pub neutralize_hue: bool,
    /// Contrast factor applied to relative scanned luminance variation around `1.0`.
    pub variation_scale: f64,
    /// Optional roughness range remap `[lo, hi]` (in `0..=1`); `None` keeps raw roughness.
    pub rough_remap: Option<[f64; 2]>,
}

impl Calibration {
    pub const RAW: Calibration = Calibration {
        target_linear_rgb: None,
        neutralize_hue: false,
        variation_scale: 1.0,
        rough_remap: None,
    };
}

/// One scanned CC0 Poly Haven material bundled for the site.
pub struct ScannedAssetSpec {
    /// Stable asset id referenced by `catalog_material.rs` and `texture-assets.js`.
    pub id: &'static str,
    /// Poly Haven asset slug.
    pub source_id: &'static str,
    /// Physical tile span in metres.
    pub tile_metres: f64,
    /// Catalog material ids mapped to this scan.
    pub catalog_materials: &'static [&'static str],
    /// Physical albedo/roughness calibration for catalog alignment.
    pub calibration: Calibration,
    /// Optional botanical alpha-cutout mask packed into `albedo.a` for foliage cards.
    pub cutout: Option<CutoutKind>,
    /// Maximum streamed tier resolution (`512`, `1024`, or `2048`).
    pub max_tier: u32,
}

/// The scanned CC0 materials shipped under `site/assets/materials/`.
pub const SCANNED_ASSETS: &[ScannedAssetSpec] = &[
    ScannedAssetSpec {
        id: "plaster",
        source_id: "plastered_wall",
        tile_metres: 2.0,
        catalog_materials: &["lime-plaster", "plaster"],
        calibration: Calibration {
            target_linear_rgb: Some([0.78, 0.76, 0.72]),
            neutralize_hue: false,
            variation_scale: 1.15,
            rough_remap: None,
        },
        cutout: None,
        max_tier: 2048,
    },
    ScannedAssetSpec {
        id: "wood-floor",
        source_id: "wood_floor_worn",
        tile_metres: 2.0,
        catalog_materials: &["floorboards", "pine-floorboards"],
        calibration: Calibration::RAW,
        cutout: None,
        max_tier: 2048,
    },
    ScannedAssetSpec {
        id: "fabric",
        source_id: "rough_linen",
        tile_metres: 0.25,
        catalog_materials: &["linen", "wool", "wool-carpet", "primed-canvas"],
        calibration: Calibration {
            target_linear_rgb: Some([0.74, 0.72, 0.68]),
            neutralize_hue: true,
            variation_scale: 1.25,
            rough_remap: None,
        },
        cutout: None,
        max_tier: 1024,
    },
    ScannedAssetSpec {
        id: "brass",
        source_id: "rusty_metal_02",
        tile_metres: 0.5,
        catalog_materials: &["brass", "tarnished-brass"],
        calibration: Calibration {
            target_linear_rgb: Some([0.86, 0.70, 0.33]),
            neutralize_hue: true,
            variation_scale: 0.25,
            rough_remap: Some([0.16, 0.36]),
        },
        cutout: None,
        max_tier: 1024,
    },
    ScannedAssetSpec {
        id: "stone",
        source_id: "slate_floor",
        tile_metres: 1.5,
        catalog_materials: &["slate", "marble", "granite"],
        calibration: Calibration {
            target_linear_rgb: Some([0.16, 0.16, 0.17]),
            neutralize_hue: false,
            variation_scale: 1.0,
            rough_remap: None,
        },
        cutout: None,
        max_tier: 2048,
    },
    ScannedAssetSpec {
        id: "bark",
        source_id: "bark_brown_02",
        tile_metres: 0.8,
        catalog_materials: &["bark"],
        calibration: Calibration {
            target_linear_rgb: Some([0.82, 0.80, 0.76]),
            neutralize_hue: true,
            variation_scale: 1.35,
            rough_remap: Some([0.78, 0.96]),
        },
        cutout: None,
        max_tier: 512,
    },
    ScannedAssetSpec {
        id: "foliage",
        source_id: "forest_leaves_02",
        tile_metres: 0.45,
        catalog_materials: &["foliage"],
        calibration: Calibration {
            target_linear_rgb: Some([0.88, 0.88, 0.88]),
            neutralize_hue: true,
            variation_scale: 1.20,
            rough_remap: Some([0.36, 0.62]),
        },
        cutout: Some(CutoutKind::Broadleaf),
        max_tier: 512,
    },
    ScannedAssetSpec {
        id: "conifer",
        source_id: "leaves_forest_ground",
        tile_metres: 0.45,
        catalog_materials: &["conifer"],
        calibration: Calibration {
            target_linear_rgb: Some([0.86, 0.86, 0.86]),
            neutralize_hue: true,
            variation_scale: 1.15,
            rough_remap: Some([0.42, 0.68]),
        },
        cutout: Some(CutoutKind::Conifer),
        max_tier: 512,
    },
];

pub struct SourceRecord {
    pub map_key: &'static str,
    pub url: String,
    pub sha256: String,
}

pub struct BuiltFileRecord {
    pub path: String,
    pub format: &'static str,
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    pub bytes: u64,
    pub sha256: String,
}

pub struct BuiltMaterialRecord {
    pub spec: &'static ScannedAssetSpec,
    pub sources: Vec<SourceRecord>,
    pub files: Vec<BuiltFileRecord>,
}

fn srgb_u8_to_lin(v: u8) -> f64 {
    let s = v as f64 / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn lin_to_srgb_u8(v: f64) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

/// Calibrates an sRGB albedo image's linear mean and contrast against `cal`.
pub(crate) fn calibrate_albedo(img: &mut simbiguity_texture::Image, cal: &Calibration) {
    let Some(target) = cal.target_linear_rgb else {
        return;
    };
    let n = (img.width as usize) * (img.height as usize);
    if n == 0 {
        return;
    }
    let mut sum = [0.0f64; 3];
    for p in img.pixels.chunks_exact(4) {
        sum[0] += srgb_u8_to_lin(p[0]);
        sum[1] += srgb_u8_to_lin(p[1]);
        sum[2] += srgb_u8_to_lin(p[2]);
    }
    let mean = [
        (sum[0] / n as f64).max(1e-4),
        (sum[1] / n as f64).max(1e-4),
        (sum[2] / n as f64).max(1e-4),
    ];
    let mean_lum = (0.2126 * mean[0] + 0.7152 * mean[1] + 0.0722 * mean[2]).max(1e-4);
    let vs = cal.variation_scale;
    for p in img.pixels.chunks_exact_mut(4) {
        let lr = srgb_u8_to_lin(p[0]);
        let lg = srgb_u8_to_lin(p[1]);
        let lb = srgb_u8_to_lin(p[2]);
        let out = if cal.neutralize_hue {
            let lum = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
            let rel = (1.0 + (lum / mean_lum - 1.0) * vs).clamp(0.15, 2.0);
            [target[0] * rel, target[1] * rel, target[2] * rel]
        } else {
            let rel_r = (1.0 + (lr / mean[0] - 1.0) * vs).clamp(0.15, 2.5);
            let rel_g = (1.0 + (lg / mean[1] - 1.0) * vs).clamp(0.15, 2.5);
            let rel_b = (1.0 + (lb / mean[2] - 1.0) * vs).clamp(0.15, 2.5);
            [target[0] * rel_r, target[1] * rel_g, target[2] * rel_b]
        };
        p[0] = lin_to_srgb_u8(out[0]);
        p[1] = lin_to_srgb_u8(out[1]);
        p[2] = lin_to_srgb_u8(out[2]);
    }
}

/// Remaps a grayscale roughness map linearly into `cal.rough_remap` if set.
pub(crate) fn calibrate_roughness(img: &mut simbiguity_texture::Image, cal: &Calibration) {
    let Some([lo, hi]) = cal.rough_remap else {
        return;
    };
    let mut min_r = 255u8;
    let mut max_r = 0u8;
    for p in img.pixels.chunks_exact(4) {
        min_r = min_r.min(p[0]);
        max_r = max_r.max(p[0]);
    }
    let span = (max_r as f64 - min_r as f64).max(1.0);
    for p in img.pixels.chunks_exact_mut(4) {
        let t = (p[0] as f64 - min_r as f64) / span;
        let r = ((lo + t * (hi - lo)) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        p[0] = r;
        p[1] = r;
        p[2] = r;
    }
}

/// Renders `site/assets/materials/manifest.json` from built material records.
pub(crate) fn render_manifest_json(records: &[BuiltMaterialRecord]) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str("  \"version\": 1,\n");
    out.push_str("  \"container\": \"sbtex-v1\",\n");
    out.push_str("  \"materials\": [\n");
    for (mi, rec) in records.iter().enumerate() {
        let s = rec.spec;
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": \"{}\",\n", s.id));
        out.push_str(&format!("      \"sourceId\": \"{}\",\n", s.source_id));
        out.push_str(&format!(
            "      \"sourceUrl\": \"https://polyhaven.com/a/{}\",\n",
            s.source_id
        ));
        out.push_str("      \"provider\": \"Poly Haven\",\n");
        out.push_str("      \"license\": \"CC0-1.0\",\n");
        out.push_str(
            "      \"licenseUrl\": \"https://creativecommons.org/publicdomain/zero/1.0/\",\n",
        );
        out.push_str(&format!("      \"tileMetres\": {:.2},\n", s.tile_metres));
        out.push_str(&format!("      \"maxTier\": {},\n", s.max_tier));
        let mats: Vec<String> = s
            .catalog_materials
            .iter()
            .map(|m| format!("\"{m}\""))
            .collect();
        out.push_str(&format!(
            "      \"catalogMaterials\": [{}],\n",
            mats.join(", ")
        ));
        out.push_str("      \"sources\": [\n");
        for (si, src) in rec.sources.iter().enumerate() {
            let comma = if si + 1 < rec.sources.len() { "," } else { "" };
            out.push_str(&format!(
                "        {{\"map\": \"{}\", \"url\": \"{}\", \"sha256\": \"{}\"}}{comma}\n",
                src.map_key, src.url, src.sha256
            ));
        }
        out.push_str("      ],\n");
        out.push_str("      \"files\": [\n");
        for (fi, f) in rec.files.iter().enumerate() {
            let comma = if fi + 1 < rec.files.len() { "," } else { "" };
            out.push_str(&format!(
                "        {{\"path\": \"{}\", \"format\": \"{}\", \"width\": {}, \"height\": {}, \"mips\": {}, \"bytes\": {}, \"sha256\": \"{}\"}}{comma}\n",
                f.path, f.format, f.width, f.height, f.mips, f.bytes, f.sha256
            ));
        }
        out.push_str("      ]\n");
        let comma = if mi + 1 < records.len() { "," } else { "" };
        out.push_str(&format!("    }}{comma}\n"));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

/// Writes per-asset ratcheted byte caps under `site/pkg-budget/assets/scanned_materials.txt`.
pub(crate) fn write_asset_budgets(
    repo_root: &Path,
    records: &[BuiltMaterialRecord],
) -> Result<(), String> {
    let budget_dir = repo_root.join(ASSET_BUDGETS_REL_DIR);
    fs::create_dir_all(&budget_dir)
        .map_err(|e| format!("creating {}: {e}", budget_dir.display()))?;

    let mut body = String::from(
        "# Per-asset compressed .sbtex download size budgets (ratcheted via repo_rules::wasm_budget).\n\
         # Used by flagship-room and house demos (desktop BC3, mobile ETC2/ASTC).\n\n",
    );
    for rec in records {
        for f in &rec.files {
            let cap = tightened_budget(f.bytes);
            if f.path.ends_with(".hi.sbtex") {
                body.push_str(&format!(
                    "# reason: CC0 {} ({}) hi container up to {}x{} ({} mip(s)) in {} (measured {} bytes)\n",
                    rec.spec.id,
                    rec.spec.source_id,
                    f.width,
                    f.height,
                    f.mips,
                    f.format,
                    f.bytes
                ));
            } else {
                body.push_str(&format!(
                    "# reason: CC0 {} ({}) {}x{} + {}x{} detail mip chain in {} (measured {} bytes)\n",
                    rec.spec.id,
                    rec.spec.source_id,
                    f.width,
                    f.height,
                    SCANNED_DETAIL_SIZE,
                    SCANNED_DETAIL_SIZE,
                    f.format,
                    f.bytes
                ));
            }
            body.push_str(&format!("{} {}\n", f.path, cap));
        }
    }
    let dest = budget_dir.join("scanned_materials.txt");
    fs::write(&dest, body).map_err(|e| format!("writing {}: {e}", dest.display()))?;
    Ok(())
}
