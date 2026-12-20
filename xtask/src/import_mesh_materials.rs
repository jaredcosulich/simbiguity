//! Material extraction and catalog-material inference for [`crate::import_mesh`].

use simbiguity_render::sbmesh::PartMaterial;

use repo_rules::json::Json;

use crate::gltf::{parse_material_transmission, Glb, GltfError};

/// Maps a glTF material's name, texture URI hint, and PBR factors onto a
/// catalog material id from `simbiguity-materials` / `scanned_material`.
pub fn infer_catalog_material(
    name: &str,
    texture_hint: Option<&str>,
    p: &PartMaterial,
) -> &'static str {
    let mut combined = name.to_ascii_lowercase();
    if let Some(h) = texture_hint {
        combined.push(' ');
        combined.push_str(&h.to_ascii_lowercase());
    }
    if let Some(matched) = match_material_keywords(&combined, p) {
        return matched;
    }
    infer_by_pbr_factors(p)
}

fn match_material_keywords(combined: &str, p: &PartMaterial) -> Option<&'static str> {
    if combined.contains("granite") || combined.contains("boulder") || combined.contains("rock") {
        return Some("granite");
    }
    if combined.contains("slate") || combined.contains("stone") || combined.contains("cliff") {
        return Some("slate");
    }
    if combined.contains("marble") {
        return Some("marble");
    }
    if combined.contains("brass") || combined.contains("bronze") || combined.contains("gold") {
        return Some("brass");
    }
    if combined.contains("iron") {
        return Some("cast-iron");
    }
    if combined.contains("steel") || combined.contains("chrome") || combined.contains("metal") {
        return Some(if p.color[0] > p.color[2] * 1.2 {
            "brass"
        } else {
            "brushed-steel"
        });
    }
    if combined.contains("ceramic")
        || combined.contains("porcelain")
        || combined.contains("pottery")
        || combined.contains("vase")
        || combined.contains("china")
    {
        return Some("porcelain");
    }
    if combined.contains("glass") {
        return Some("bottle-glass");
    }
    if combined.contains("walnut") || combined.contains("mahogany") {
        return Some("walnut");
    }
    if combined.contains("pine") {
        return Some("pine");
    }
    if combined.contains("oak")
        || combined.contains("wood")
        || combined.contains("timber")
        || combined.contains("chair")
        || combined.contains("table")
        || combined.contains("stool")
    {
        return Some("oak");
    }
    if combined.contains("leather") {
        return Some("leather");
    }
    if combined.contains("fabric")
        || combined.contains("linen")
        || combined.contains("cloth")
        || combined.contains("velvet")
        || combined.contains("cushion")
        || combined.contains("wool")
    {
        return Some("linen");
    }
    if combined.contains("plaster") || combined.contains("stucco") {
        return Some("lime-plaster");
    }
    None
}

fn infer_by_pbr_factors(p: &PartMaterial) -> &'static str {
    if p.metallic >= 0.5 {
        if p.color[0] > p.color[2] * 1.25 {
            "brass"
        } else {
            "brushed-steel"
        }
    } else if p.transmission > 0.25 {
        "bottle-glass"
    } else if p.color[0] > 0.68 && p.color[1] > 0.65 && p.color[2] > 0.60 {
        if p.roughness < 0.45 {
            "porcelain"
        } else {
            "lime-plaster"
        }
    } else if p.color[0] > p.color[2] * 1.35 && p.color[1] >= p.color[2] {
        if p.color[0] < 0.25 {
            "walnut"
        } else if p.color[0] > 0.52 {
            "pine"
        } else {
            "oak"
        }
    } else if p.roughness > 0.78 {
        "granite"
    } else {
        "linen"
    }
}

/// Parses glTF material `material` into a [`PartMaterial`] (dropping texture hints).
#[allow(dead_code)]
pub(crate) fn part_material(
    glb: &Glb,
    material: Option<usize>,
    warnings: &mut Vec<String>,
) -> Result<PartMaterial, GltfError> {
    part_material_with_hint(glb, material, warnings).map(|(pm, _, _)| pm)
}

/// Parses glTF material `material` into `(PartMaterial, name, optional_texture_uri_hint)`.
pub(crate) fn part_material_with_hint(
    glb: &Glb,
    material: Option<usize>,
    warnings: &mut Vec<String>,
) -> Result<(PartMaterial, String, Option<String>), GltfError> {
    let Some(i) = material else {
        return Ok((PartMaterial::default(), "default".into(), None));
    };
    let m = glb.item("materials", i)?;
    let name = m.get("name").and_then(Json::as_str).unwrap_or("unnamed");
    let mut out = PartMaterial::default();
    let mut tex_hint: Option<String> = None;
    if let Some(pbr) = m.get("pbrMetallicRoughness") {
        if let Some(c) = pbr.get("baseColorFactor").and_then(Json::floats::<4>) {
            out.color = [c[0] as f32, c[1] as f32, c[2] as f32];
            out.alpha = c[3] as f32;
        }
        if let Some(x) = pbr.get("metallicFactor").and_then(Json::as_f64) {
            out.metallic = x as f32;
        }
        if let Some(x) = pbr.get("roughnessFactor").and_then(Json::as_f64) {
            out.roughness = x as f32;
        }
        for tex in ["baseColorTexture", "metallicRoughnessTexture"] {
            if let Some(tref) = pbr.get(tex) {
                if tex_hint.is_none() {
                    tex_hint = resolve_texture_hint(glb, tref);
                }
                warnings.push(format!("material \"{name}\": {tex} ignored, factors kept"));
            }
        }
    }
    for tex in ["normalTexture", "occlusionTexture", "emissiveTexture"] {
        if let Some(tref) = m.get(tex) {
            if tex_hint.is_none() {
                tex_hint = resolve_texture_hint(glb, tref);
            }
            warnings.push(format!("material \"{name}\": {tex} ignored"));
        }
    }
    if let Some(e) = m.get("emissiveFactor").and_then(Json::floats::<3>) {
        let strength = m
            .get("extensions")
            .and_then(|x| x.get("KHR_materials_emissive_strength"))
            .and_then(|x| x.get("emissiveStrength"))
            .and_then(Json::as_f64)
            .unwrap_or(1.0);
        out.emissive = (e[0].max(e[1]).max(e[2]) * strength) as f32;
    }
    let tx = parse_material_transmission(m, name, warnings);
    out.transmission = tx.transmission;
    out.ior = tx.ior;
    out.attenuation_color = tx.attenuation_color;
    out.attenuation_distance = tx.attenuation_distance;
    if m.get("alphaMode").and_then(Json::as_str) == Some("MASK") {
        warnings.push(format!(
            "material \"{name}\": alpha MASK drawn as blended transparency"
        ));
    }
    Ok((out, name.to_string(), tex_hint))
}

fn resolve_texture_hint(glb: &Glb, tex_ref: &Json) -> Option<String> {
    let tidx = tex_ref.get("index").and_then(Json::as_usize)?;
    let tex = glb.item("textures", tidx).ok()?;
    let img_idx = tex.get("source").and_then(Json::as_usize)?;
    let img = glb.item("images", img_idx).ok()?;
    img.get("uri")
        .or_else(|| img.get("name"))
        .and_then(Json::as_str)
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use repo_rules::json;

    use super::resolve_texture_hint;
    use crate::gltf::Glb;

    /// Verifies `resolve_texture_hint` resolves texture image `uri`, falls back
    /// to image `name`, and returns `None` for out-of-range indices.
    #[test]
    fn resolve_texture_hint_extracts_uri_name_and_rejects_missing() {
        let doc = json::parse(
            r#"{
                "textures": [{"source": 0}, {"source": 1}],
                "images": [{"uri": "textures/oak_diff.png"}, {"name": "granite_albedo"}]
            }"#,
        )
        .unwrap();
        let glb = Glb {
            json: doc,
            bin: Vec::new(),
        };
        let ref0 = json::parse(r#"{"index": 0}"#).unwrap();
        let ref1 = json::parse(r#"{"index": 1}"#).unwrap();
        let ref_bad = json::parse(r#"{"index": 9}"#).unwrap();
        assert_eq!(
            resolve_texture_hint(&glb, &ref0).as_deref(),
            Some("textures/oak_diff.png")
        );
        assert_eq!(
            resolve_texture_hint(&glb, &ref1).as_deref(),
            Some("granite_albedo")
        );
        assert_eq!(resolve_texture_hint(&glb, &ref_bad), None);
    }
}
