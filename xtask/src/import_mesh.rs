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

use std::path::Path;

use simbiguity_geometry::LodSpec;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::mesh::Mesh;
use simbiguity_render::sbmesh::{Model, Part};

use crate::gltf::{Glb, GltfError};
use crate::import_mesh_lod::{
    decimate_lod0_parts, generate_lod_chain, generate_lowest_lod_collider, normalize_parts,
};
pub use crate::import_mesh_materials::infer_catalog_material;
#[cfg(test)]
use crate::import_mesh_materials::part_material;
use crate::import_mesh_materials::part_material_with_hint;
use crate::import_prim::mesh_primitives;
use repo_rules::json::Json;

/// Default two-level coarse LOD chain (35% and 12% of LOD 0 triangles,
/// bounded to `<= 1.0 px` screen-space error at switch).
pub fn default_lod_specs() -> Vec<LodSpec> {
    vec![
        LodSpec {
            ratio: 0.35,
            min_triangles: 32,
            max_error_px: 1.0,
        },
        LodSpec {
            ratio: 0.12,
            min_triangles: 16,
            max_error_px: 1.0,
        },
    ]
}

/// Controls optional LOD generation, collider export, catalog material
/// mapping, and normalisation during glTF/GLB import.
#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    /// Optional triangle cap for LOD 0 (decimates ultra-dense scans cleanly
    /// via QEM before building the LOD chain).
    pub max_lod0_triangles: Option<usize>,
    /// Coarser LOD specs to generate below LOD 0 (empty = no LOD chain).
    pub lod_specs: Vec<LodSpec>,
    /// When `true`, builds a lightweight physics collider from the lowest LOD.
    pub generate_collider: bool,
    /// Maximum triangle count for the exported lowest-LOD physics collider.
    pub max_collider_triangles: usize,
    /// When `true`, maps each glTF material to its matching catalog material
    /// id from `simbiguity-materials` / `scanned_material` and stores it in
    /// `Model::catalog_materials`.
    pub map_catalog_materials: bool,
    /// Optional explicit catalog material id overriding auto-inference for
    /// every part in the model.
    pub catalog_material_override: Option<String>,
    /// Optional uniform scale applied to the imported model (0 or negative = 1.0).
    pub scale: f64,
    /// Optional target bounding-sphere radius (metres); when set, uniformly
    /// scales the model so its bounding radius equals this value.
    pub target_radius_m: Option<f64>,
    /// Optional target bounding-box height (metres); when set, uniformly
    /// scales the model so `bounds.max.y - bounds.min.y` equals this value.
    pub target_height_m: Option<f64>,
    /// When `true`, centres the footprint in XZ around 0 and rests `min.y` on `y = 0`.
    pub floor_center: bool,
    /// When `true`, centres the bounding box around `(0, 0, 0)` (useful for rocks).
    pub origin_center: bool,
}

impl ImportOptions {
    /// Full scanned-asset pipeline defaults: QEM LOD chain, lowest-LOD
    /// collider (≤ 64 tris), and catalog material mapping.
    #[allow(dead_code)]
    pub fn scanned_pipeline() -> ImportOptions {
        ImportOptions {
            max_lod0_triangles: None,
            lod_specs: default_lod_specs(),
            generate_collider: true,
            max_collider_triangles: 64,
            map_catalog_materials: true,
            catalog_material_override: None,
            scale: 1.0,
            target_radius_m: None,
            target_height_m: None,
            floor_center: false,
            origin_center: false,
        }
    }
}

/// Summary of one generated LOD level for import logs and license manifests.
#[derive(Debug, Clone)]
pub struct ImportedLodInfo {
    /// LOD index (`0` = base, `1..` = coarser stand-ins).
    pub level: usize,
    /// Total triangles across parts at this LOD.
    pub triangles: usize,
    /// Total vertices across parts at this LOD.
    pub vertices: usize,
    /// Measured geometric deviation from LOD 0 (metres; `0.0` for LOD 0).
    pub error_m: f64,
    /// Screen height threshold (pixels) below which this LOD activates (`None` for LOD 0).
    pub below_pixels: Option<f64>,
}

/// What an import produced.
#[derive(Debug, Clone)]
pub struct Imported {
    /// The model, ready to [`Model::encode`].
    pub model: Model,
    /// Everything that was skipped or approximated, one sentence each.
    pub warnings: Vec<String>,
    /// Per-LOD triangle/vertex counts and error metrics (always starts with LOD 0).
    pub lod_info: Vec<ImportedLodInfo>,
    /// Triangle count of the lowest-LOD physics collider (`0` if none generated).
    pub collider_triangles: usize,
}

/// Imports the default scene of a `.glb` file's bytes with default options.
#[allow(dead_code)]
pub fn import_glb(bytes: &[u8]) -> Result<Imported, GltfError> {
    import_glb_with_options(bytes, &ImportOptions::default())
}

/// Imports a `.glb` byte slice with full LOD, collider, and catalog-material options.
#[allow(dead_code)]
pub fn import_glb_with_options(bytes: &[u8], opts: &ImportOptions) -> Result<Imported, GltfError> {
    let glb = Glb::parse(bytes)?;
    import_parsed_with_options(&glb, opts)
}

/// Imports a `.glb` or `.gltf` (with companion `.bin`) file from disk.
pub fn import_gltf_path_with_options(
    path: &Path,
    opts: &ImportOptions,
) -> Result<Imported, GltfError> {
    let glb = Glb::from_path(path)?;
    import_parsed_with_options(&glb, opts)
}

fn import_parsed_with_options(glb: &Glb, opts: &ImportOptions) -> Result<Imported, GltfError> {
    let mut warnings = Vec::new();
    check_extensions(&glb.json, &mut warnings)?;
    top_level_warnings(&glb.json, &mut warnings);

    // Material index (None = glTF's default material) → part index.
    let mut keys: Vec<Option<usize>> = Vec::new();
    let mut parts: Vec<Part> = Vec::new();
    let mut mat_hints: Vec<(String, Option<String>)> = Vec::new();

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
            for (material, m) in mesh_primitives(glb, mesh, &world, &mut warnings)? {
                let slot = match keys.iter().position(|k| *k == material) {
                    Some(s) => s,
                    None => {
                        keys.push(material);
                        let (pm, name, tex_hint) =
                            part_material_with_hint(glb, material, &mut warnings)?;
                        parts.push(Part {
                            mesh: Mesh::default(),
                            material: pm,
                        });
                        mat_hints.push((name, tex_hint));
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

    let mut parts = normalize_parts(parts, opts);
    decimate_lod0_parts(&mut parts, opts.max_lod0_triangles);

    let catalog_materials: Vec<String> = if opts.map_catalog_materials
        || opts.catalog_material_override.is_some()
    {
        parts
            .iter()
            .zip(&mat_hints)
            .map(|(part, (name, tex_hint))| {
                if let Some(override_id) = &opts.catalog_material_override {
                    override_id.clone()
                } else {
                    infer_catalog_material(name, tex_hint.as_deref(), &part.material).to_string()
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    let mut model = Model {
        parts,
        lods: Vec::new(),
        collider: None,
        catalog_materials,
    };
    let lod_info = generate_lod_chain(&mut model, opts);
    let collider_triangles = generate_lowest_lod_collider(&mut model, opts);

    Ok(Imported {
        model,
        warnings,
        lod_info,
        collider_triangles,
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

#[cfg(test)]
#[path = "import_mesh_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "import_mesh_blender_tests.rs"]
mod blender_tests;
