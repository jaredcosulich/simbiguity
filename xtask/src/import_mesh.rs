//! `import-mesh`: turn a Blender `.glb` into a compact `.sbmesh`.
//!
//! ```text
//! cargo run -p xtask -- import-mesh chair.glb site/models/chair.sbmesh
//! ```
//!
//! The importer walks the glTF **scene graph** from the default scene's root
//! nodes. Each node has a local transform (a 4×4 `matrix`, or `translation`,
//! `rotation` quaternion and `scale` applied as T·R·S); a node's world
//! transform is its parent's world transform times its own. Every mesh a
//! node points at is copied out with that world transform **baked in**:
//!
//! - positions by the full matrix `M`;
//! - normals by the inverse transpose `(M⁻¹)ᵀ`, so they stay perpendicular
//!   to the surface even under non-uniform scale (stretch a sphere into an
//!   egg and its normals must tilt the *other* way);
//! - tangents by `M` (they lie *in* the surface);
//! - and if `M` mirrors (negative determinant) the triangle winding is
//!   flipped and the bitangent sign negated, so outside stays outside.
//!
//! Primitives that share a material are merged into one
//! [`Part`]. glTF puts texture `v = 0` at the top of an image; simbiguity
//! puts it at the bottom, so `v` becomes `1 − v`.
//!
//! The supported subset is what furniture needs: triangle meshes, positions,
//! normals, the first UV set, tangents and PBR metallic-roughness factors.
//! Everything else (skinning, animation, textures, cameras, morph targets,
//! extra UV sets, vertex colours) is **skipped with a warning** that says
//! what was dropped, so an artist knows why the model looks the way it does.

use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::mesh::Mesh;
use simbiguity_render::sbmesh::{Model, Part, PartMaterial};

use crate::gltf::{parse_material_transmission, Glb, GltfError};
use crate::import_prim::mesh_primitives;
use crate::json::Json;

/// What an import produced.
#[derive(Debug, Clone)]
pub struct Imported {
    /// The model, ready to [`Model::encode`].
    pub model: Model,
    /// Everything that was skipped or approximated, one sentence each.
    pub warnings: Vec<String>,
}

/// Imports the default scene of a `.glb` file's bytes.
pub fn import_glb(bytes: &[u8]) -> Result<Imported, GltfError> {
    let glb = Glb::parse(bytes)?;
    let mut warnings = Vec::new();
    check_extensions(&glb.json, &mut warnings)?;
    top_level_warnings(&glb.json, &mut warnings);

    // Material index (None = glTF's default material) → part index.
    let mut keys: Vec<Option<usize>> = Vec::new();
    let mut parts: Vec<Part> = Vec::new();

    let mut stack: Vec<(usize, Mat4, usize)> = roots(&glb.json)?
        .into_iter()
        .rev()
        .map(|n| (n, Mat4::IDENTITY, 0))
        .collect();
    let node_count = glb.json.get("nodes").map_or(0, |n| n.items().len());
    let mut visits = 0;
    while let Some((n, parent, depth)) = stack.pop() {
        visits += 1;
        if depth > node_count || visits > node_count * node_count + 1 {
            return Err(GltfError::Invalid("the node hierarchy has a cycle".into()));
        }
        let node = glb.item("nodes", n)?;
        let world = parent * local_transform(node, n)?;
        if let Some(mesh) = node.get("mesh").and_then(Json::as_usize) {
            for (material, m) in mesh_primitives(&glb, mesh, &world, &mut warnings)? {
                let slot = match keys.iter().position(|k| *k == material) {
                    Some(s) => s,
                    None => {
                        keys.push(material);
                        parts.push(Part {
                            mesh: Mesh::default(),
                            material: part_material(&glb, material, &mut warnings)?,
                        });
                        parts.len() - 1
                    }
                };
                parts[slot].mesh.append(&m);
            }
        }
        for c in node
            .get("children")
            .map(Json::items)
            .unwrap_or(&[])
            .iter()
            .rev()
        {
            let c = c
                .as_usize()
                .ok_or_else(|| GltfError::Invalid(format!("node {n} has a bad child")))?;
            stack.push((c, world, depth + 1));
        }
    }
    if parts.is_empty() {
        warnings.push("the scene has no triangle meshes: the model is empty".into());
    }
    Ok(Imported {
        model: Model { parts },
        warnings,
    })
}

/// Extensions a file *requires* cannot be skipped: refuse them by name.
fn check_extensions(json: &Json, warnings: &mut Vec<String>) -> Result<(), GltfError> {
    if let Some(req) = json.get("extensionsRequired") {
        let names: Vec<&str> = req.items().iter().filter_map(Json::as_str).collect();
        if !names.is_empty() {
            return Err(GltfError::Unsupported(format!(
                "the file requires {} (turn off compression in Blender's glTF export)",
                names.join(", ")
            )));
        }
    }
    if let Some(used) = json.get("extensionsUsed") {
        for name in used.items().iter().filter_map(Json::as_str) {
            if !matches!(
                name,
                "KHR_materials_emissive_strength"
                    | "KHR_materials_transmission"
                    | "KHR_materials_ior"
                    | "KHR_materials_volume"
            ) {
                warnings.push(format!("extension {name} is ignored"));
            }
        }
    }
    Ok(())
}

fn top_level_warnings(json: &Json, warnings: &mut Vec<String>) {
    let count = |k: &str| json.get(k).map_or(0, |a| a.items().len());
    let skins = count("skins");
    if skins > 0 {
        warnings.push(format!(
            "skinning is not supported: {skins} skin(s) ignored, meshes imported in their rest pose"
        ));
    }
    let anims = count("animations");
    if anims > 0 {
        warnings.push(format!("{anims} animation(s) ignored"));
    }
    let cams = count("cameras");
    if cams > 0 {
        warnings.push(format!("{cams} camera(s) ignored"));
    }
    let images = count("images");
    if images > 0 {
        warnings.push(format!(
            "{images} texture image(s) ignored: only material colour, roughness and metalness are imported"
        ));
    }
}

fn roots(json: &Json) -> Result<Vec<usize>, GltfError> {
    let scenes = json.get("scenes").map(Json::items).unwrap_or(&[]);
    if !scenes.is_empty() {
        let s = json.get("scene").and_then(Json::as_usize).unwrap_or(0);
        let scene = scenes
            .get(s)
            .ok_or_else(|| GltfError::Invalid(format!("scene {s} does not exist")))?;
        return scene
            .get("nodes")
            .map(Json::items)
            .unwrap_or(&[])
            .iter()
            .map(|n| {
                n.as_usize()
                    .ok_or_else(|| GltfError::Invalid("a scene lists a bad node".into()))
            })
            .collect();
    }
    // No scenes: every node that is nobody's child is a root.
    let nodes = json.get("nodes").map(Json::items).unwrap_or(&[]);
    let mut is_child = vec![false; nodes.len()];
    for n in nodes {
        for c in n.get("children").map(Json::items).unwrap_or(&[]) {
            if let Some(c) = c.as_usize().filter(|c| *c < nodes.len()) {
                is_child[c] = true;
            }
        }
    }
    Ok((0..nodes.len()).filter(|i| !is_child[*i]).collect())
}

/// A node's own transform: its `matrix`, or T·R·S.
fn local_transform(node: &Json, n: usize) -> Result<Mat4, GltfError> {
    if let Some(m) = node.get("matrix") {
        let m = m
            .floats::<16>()
            .ok_or_else(|| GltfError::Invalid(format!("node {n} has a bad matrix")))?;
        // glTF matrices are column-major, the same as Mat4.
        return Ok(Mat4 { m });
    }
    let bad = |what: &str| GltfError::Invalid(format!("node {n} has a bad {what}"));
    let t = match node.get("translation") {
        Some(v) => v.floats::<3>().ok_or_else(|| bad("translation"))?,
        None => [0.0; 3],
    };
    let r = match node.get("rotation") {
        Some(v) => v.floats::<4>().ok_or_else(|| bad("rotation"))?,
        None => [0.0, 0.0, 0.0, 1.0],
    };
    let s = match node.get("scale") {
        Some(v) => v.floats::<3>().ok_or_else(|| bad("scale"))?,
        None => [1.0; 3],
    };
    // glTF stores quaternions as (x, y, z, w).
    let q = Quat::new(r[3], r[0], r[1], r[2]).normalize();
    Ok(Mat4::translation(Vec3::new(t[0], t[1], t[2]))
        * Mat4::rotation(q)
        * Mat4::scale(Vec3::new(s[0], s[1], s[2])))
}

fn part_material(
    glb: &Glb,
    material: Option<usize>,
    warnings: &mut Vec<String>,
) -> Result<PartMaterial, GltfError> {
    let Some(i) = material else {
        return Ok(PartMaterial::default());
    };
    let m = glb.item("materials", i)?;
    let name = m.get("name").and_then(Json::as_str).unwrap_or("unnamed");
    let mut out = PartMaterial::default();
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
            if pbr.get(tex).is_some() {
                warnings.push(format!("material \"{name}\": {tex} ignored, factors kept"));
            }
        }
    }
    for tex in ["normalTexture", "occlusionTexture", "emissiveTexture"] {
        if m.get(tex).is_some() {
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
    Ok(out)
}

#[cfg(test)]
#[path = "import_mesh_tests.rs"]
mod tests;
