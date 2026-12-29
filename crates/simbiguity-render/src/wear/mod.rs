//! Scene-wide lived-in per-vertex wear bake and real-time slider restyling.
//!
//! Computes deterministic per-vertex geometry terms (world up-facing normal,
//! short-range ambient occlusion, discrete mean curvature, window daylight
//! factor, and horizontal distance to floor walking-traffic paths) once into a
//! [`WearGeometry`] cache, then encodes four RGBA8 wear channels
//! (`[dust, worn, smudge, tint]`) into [`Scene::mesh_wear`]. Moving the Age or
//! Use sliders calls [`restyle_scene_wear`] to recombine the cached terms into
//! fresh bytes with no ray casts and no mesh rebuilds.

mod sampling;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_geometry::{Aabb, Opening, TriMesh};
use simbiguity_math::{clamp_f32, Vec3};
use simbiguity_texture::{vertex_wear, LivedIn, Noise, VertexWearGeometry, WearFamily};

use crate::scene::{
    resolve_textured_material, texture_means, Material, MeshId, NodeId, Scene, Shading,
};

pub use sampling::{compute_daylight_factor, min_traffic_distance};
use sampling::{
    compute_daylight_factor_rects, compute_vertex_ao, vertex_hash, WearBvh, WindowRect,
};

/// Room-level inputs governing a scene-wide lived-in wear bake.
#[derive(Debug, Clone, PartialEq)]
pub struct WearInputs {
    /// Target lived-in aging parameters (age in years, occupancy use level, environment).
    pub lived_in: LivedIn,
    /// Floor walking-traffic polylines in world XZ metres (`[x, z]`).
    pub traffic: Vec<Vec<[f64; 2]>>,
    /// Window openings through which exterior diffuse daylight enters [`Self::room`].
    pub windows: Vec<Opening>,
    /// Interior world-space bounding box of the room (used to locate window rectangles).
    pub room: Aabb,
    /// Deterministic noise seed for wear breakup.
    pub seed: u64,
}

/// Summary statistics returned by [`bake_scene_wear`] and [`bake_wear_geometry`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WearStats {
    /// Number of opaque PBR nodes that received per-vertex wear streams.
    pub baked_nodes: usize,
    /// Total vertices across all baked wear streams.
    pub vertex_count: usize,
    /// Total RGBA8 bytes written to [`Scene::mesh_wear`] (`4 × vertex_count`).
    pub stream_bytes: usize,
}

/// Cached per-node geometric wear data allowing [`restyle_scene_wear`] to
/// recompute all RGBA8 streams without casting rays or rebuilding meshes.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeWearGeometry {
    /// Scene node receiving the material targets (`wear_bare`, `wear_tint`).
    pub node: NodeId,
    /// Mesh id whose `Scene::mesh_wear` slot holds this node's RGBA8 bytes.
    pub mesh: MeshId,
    /// Material wear family driving dust, edge wear, smudge, tarnish and fade.
    pub family: WearFamily,
    /// Resolved base linear RGB albedo (including texture means) used to derive shader targets.
    pub base_rgb: [f32; 3],
    /// Per-vertex geometric quantities in mesh vertex order.
    pub vertices: Vec<VertexWearGeometry>,
}

/// Scene-wide cache of baked geometric wear quantities.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WearGeometry {
    /// Per-node baked vertex geometry.
    pub nodes: Vec<NodeWearGeometry>,
    /// Noise seed used during restyling.
    pub seed: u64,
}

impl WearGeometry {
    /// Total vertices cached across all baked nodes.
    pub fn vertex_count(&self) -> usize {
        self.nodes.iter().map(|n| n.vertices.len()).sum()
    }

    /// Total wear stream bytes (`4 × vertex_count`).
    pub fn stream_bytes(&self) -> usize {
        self.vertex_count() * 4
    }
}

/// Infers a [`WearFamily`] when a material has no explicit catalog tag.
fn infer_wear_family(mat: &Material) -> WearFamily {
    if let Some(fam) = mat.wear_family {
        return fam;
    }
    if mat.metallic > 0.5 {
        WearFamily::Metal
    } else if mat.sheen_color[0] + mat.sheen_color[1] + mat.sheen_color[2] > 0.05 {
        WearFamily::Fabric
    } else if mat.clearcoat > 0.1 || mat.roughness < 0.72 {
        WearFamily::VarnishedWood
    } else {
        WearFamily::Plaster
    }
}

/// Returns `true` when `scene.nodes[node_idx]` is eligible for lived-in vertex wear.
pub(super) fn is_wear_node(scene: &Scene, node_idx: usize) -> bool {
    let Some(node) = scene.nodes.get(node_idx) else {
        return false;
    };
    if !node.visible
        || node.material.shading != Shading::Pbr
        || node.material.is_blended()
        || node.material.is_transmissive()
        || node.material.emissive > 0.0
    {
        return false;
    }
    scene
        .meshes
        .get(node.mesh.0 as usize)
        .is_some_and(|m| m.triangle_count() > 0 && m.vertex_count() > 0)
}

fn split_shared_wear_meshes(scene: &mut Scene) -> bool {
    let mut seen_meshes = vec![false; scene.meshes.len()];
    let mut any = false;
    for ni in 0..scene.nodes.len() {
        if !is_wear_node(scene, ni) {
            continue;
        }
        any = true;
        let mid = scene.nodes[ni].mesh.0 as usize;
        if mid < seen_meshes.len() && seen_meshes[mid] {
            let cloned = scene.meshes[mid].clone();
            let cloned_lm = scene
                .mesh_lightmap_uvs
                .get(mid)
                .cloned()
                .unwrap_or_default();
            let new_id = scene.add_mesh(cloned);
            if !cloned_lm.is_empty() {
                scene.set_mesh_lightmap_uvs(new_id, cloned_lm);
            }
            scene.nodes[ni].mesh = new_id;
            seen_meshes.push(true);
        } else if mid < seen_meshes.len() {
            seen_meshes[mid] = true;
        }
    }
    any
}

#[allow(clippy::too_many_arguments)]
fn sample_node_wear_vertices(
    occ: &WearBvh,
    rects: &[WindowRect],
    inputs: &WearInputs,
    ni: usize,
    mesh: &crate::mesh::Mesh,
    tf: simbiguity_math::Mat4,
    family: WearFamily,
    positions: &mut Vec<Vec3>,
    ray_keys: &mut [u64],
    ray_vals: &mut [f32],
) -> Vec<VertexWearGeometry> {
    let high_res_dl = matches!(family, WearFamily::Fabric);
    let vcount = mesh.vertex_count();
    let is_id = tf == simbiguity_math::Mat4::IDENTITY;
    let normal_m = if is_id {
        tf
    } else {
        tf.inverse().map(|inv| inv.transpose()).unwrap_or(tf)
    };
    positions.clear();
    let mut flat_mesh = true;
    let mut n0 = [0.0f32; 3];
    for (vi, v) in mesh.vertices.chunks_exact(6).enumerate() {
        let raw = Vec3::new(f64::from(v[0]), f64::from(v[1]), f64::from(v[2]));
        positions.push(if is_id { raw } else { tf.transform_point(raw) });
        if vi == 0 {
            n0 = [v[3], v[4], v[5]];
        } else if flat_mesh
            && ((v[3] - n0[0]).abs() > 1e-3
                || (v[4] - n0[1]).abs() > 1e-3
                || (v[5] - n0[2]).abs() > 1e-3)
        {
            flat_mesh = false;
        }
    }
    let curvatures = if flat_mesh || matches!(family, WearFamily::Fabric | WearFamily::Plaster) {
        Vec::new()
    } else {
        TriMesh::vertex_curvature_from_parts(positions, &mesh.indices)
    };
    let cache_scale = if flat_mesh { 4.0 } else { 6.0 };
    let dl_bit = if high_res_dl { 1u64 << 63 } else { 0u64 };
    let mask = ray_keys.len() - 1;

    let mut verts = Vec::with_capacity(vcount);
    for (vi, v) in mesh.vertices.chunks_exact(6).enumerate() {
        let pos = positions[vi];
        let raw_n = Vec3::new(f64::from(v[3]), f64::from(v[4]), f64::from(v[5]));
        let n = if is_id {
            raw_n
        } else {
            normal_m
                .transform_vector(raw_n)
                .normalize()
                .unwrap_or(Vec3::Y)
        };
        let (ao, daylight_factor) = if n.y < -0.7 && flat_mesh {
            (1.0, 0.0)
        } else {
            let q = |v: f64| (v * cache_scale) as i32 as u64;
            let qn = u64::from(n.x > 0.5)
                | (u64::from(n.y > 0.5) << 1)
                | (u64::from(n.z > 0.5) << 2)
                | (u64::from(n.x < -0.5) << 3)
                | (u64::from(n.y < -0.5) << 4)
                | (u64::from(n.z < -0.5) << 5);
            let need_dl = !matches!(family, WearFamily::Metal);
            let mut key = (q(pos.x).wrapping_mul(0x9e37_79b9_7f4a_7c15))
                ^ (q(pos.y).wrapping_mul(0xbf58_476d_1ce4_e5b9))
                ^ (q(pos.z).wrapping_mul(0x94d0_49bb_1331_11eb))
                ^ (qn << 1)
                ^ u64::from(need_dl)
                ^ dl_bit;
            if key == 0 {
                key = 1;
            }
            let slot = (key as usize) & mask;
            if ray_keys[slot] == key {
                (
                    f64::from(ray_vals[slot * 2]),
                    f64::from(ray_vals[slot * 2 + 1]),
                )
            } else {
                let h = vertex_hash(inputs.seed, ni, vi);
                let a = compute_vertex_ao(occ, pos, n, h);
                let d = if need_dl {
                    compute_daylight_factor_rects(occ, pos, n, rects, high_res_dl)
                } else {
                    0.0
                };
                ray_keys[slot] = key;
                ray_vals[slot * 2] = a as f32;
                ray_vals[slot * 2 + 1] = d as f32;
                (a, d)
            }
        };
        let traffic_distance_m = if pos.y < 0.15 {
            min_traffic_distance(pos.x, pos.z, &inputs.traffic)
        } else {
            10.0
        };
        verts.push(VertexWearGeometry {
            position: [pos.x, pos.y, pos.z],
            normal: [n.x, n.y, n.z],
            ao,
            curvature: curvatures.get(vi).copied().unwrap_or(0.0),
            daylight_factor,
            traffic_distance_m,
        });
    }
    verts
}

/// Bakes scene-wide lived-in wear into `scene.mesh_wear` and returns both the
/// reusable [`WearGeometry`] cache (for cheap [`restyle_scene_wear`] calls when
/// Age/Use sliders move) and [`WearStats`].
#[inline(never)]
pub fn bake_wear_geometry(scene: &mut Scene, inputs: &WearInputs) -> (WearGeometry, WearStats) {
    if !split_shared_wear_meshes(scene) {
        return (
            WearGeometry {
                nodes: Vec::new(),
                seed: inputs.seed,
            },
            WearStats::default(),
        );
    }

    let occ = WearBvh::from_scene(scene);
    let tex_means = texture_means(&scene.textures);
    let rects: Vec<WindowRect> = inputs
        .windows
        .iter()
        .map(|o| WindowRect::from_opening(o, &inputs.room))
        .collect();

    let mut cached_nodes = Vec::new();
    let mut total_verts = 0usize;
    let mut positions = Vec::new();
    let mut ray_keys = vec![0u64; 8192];
    let mut ray_vals = vec![0.0f32; 16384];

    for ni in 0..scene.nodes.len() {
        if !is_wear_node(scene, ni) {
            continue;
        }
        let node = &scene.nodes[ni];
        let mid = node.mesh;
        let mesh = &scene.meshes[mid.0 as usize];
        let family = infer_wear_family(&node.material);
        let verts = sample_node_wear_vertices(
            &occ,
            &rects,
            inputs,
            ni,
            mesh,
            node.transform,
            family,
            &mut positions,
            &mut ray_keys,
            &mut ray_vals,
        );
        let resolved = resolve_textured_material(node.material, &tex_means);
        total_verts += verts.len();
        cached_nodes.push(NodeWearGeometry {
            node: NodeId(ni),
            mesh: mid,
            family,
            base_rgb: resolved.color,
            vertices: verts,
        });
    }

    let geo = WearGeometry {
        nodes: cached_nodes,
        seed: inputs.seed,
    };
    restyle_scene_wear(scene, &geo, inputs.lived_in);
    let stats = WearStats {
        baked_nodes: geo.nodes.len(),
        vertex_count: total_verts,
        stream_bytes: total_verts * 4,
    };
    (geo, stats)
}

/// Bakes scene-wide lived-in wear into `scene` for `inputs` and returns [`WearStats`].
pub fn bake_scene_wear(scene: &mut Scene, inputs: &WearInputs) -> WearStats {
    bake_wear_geometry(scene, inputs).1
}

/// Recombines cached [`WearGeometry`] with new [`LivedIn`] Age/Use parameters,
/// rewriting `scene.mesh_wear` and per-material `wear_bare`/`wear_tint` targets
/// without tracing rays or rebuilding meshes.
#[inline(never)]
pub fn restyle_scene_wear(scene: &mut Scene, geo: &WearGeometry, lived_in: LivedIn) {
    let noise = Noise::new(geo.seed);
    if scene.mesh_wear.len() < scene.meshes.len() {
        scene.mesh_wear.resize_with(scene.meshes.len(), Vec::new);
    }
    for ngeo in &geo.nodes {
        let (bare, tint, _is_metal) = ngeo.family.targets(ngeo.base_rgb);
        if let Some(node) = scene.nodes.get_mut(ngeo.node.0) {
            node.material.wear_family = Some(ngeo.family);
            node.material.wear_bare = bare;
            node.material.wear_tint = tint;
        }
        let mid = ngeo.mesh.0 as usize;
        let buf = &mut scene.mesh_wear[mid];
        let byte_len = ngeo.vertices.len() * 4;
        buf.resize(byte_len, 0);
        if lived_in.age_years <= 0.0 || !lived_in.age_years.is_finite() {
            buf.fill(0);
            continue;
        }
        for (vi, vgeo) in ngeo.vertices.iter().enumerate() {
            let w = vertex_wear(ngeo.family, lived_in, vgeo, &noise);
            buf[vi * 4..vi * 4 + 4].copy_from_slice(&w);
        }
    }
}

#[inline(never)]
fn mix3_f32(a: &mut [f32; 3], b: [f32; 3], t: f32) {
    for i in 0..3 {
        a[i] += (b[i] - a[i]) * t;
    }
}

/// Applies normalized per-vertex/per-triangle wear `[dust, worn, smudge, tint]`
/// (`0..=1`) onto a resolved [`Material`] using the exact four-mix equations
/// evaluated in `site/js/shaders/pbr.frag` and `site/js/shaders/wgsl/pbr.wgsl`.
#[inline(never)]
pub fn apply_wear_to_material(mut mat: Material, wear: [f32; 4]) -> Material {
    let mut w = [0.0f32; 4];
    let mut sum = 0.0f32;
    for i in 0..4 {
        w[i] = clamp_f32(wear[i], 0.0, 1.0);
        sum += w[i];
    }
    if sum <= 0.001 {
        return mat;
    }
    let [w_dust, w_worn, w_smudge, w_tint] = w;
    let is_metal = matches!(mat.wear_family, Some(WearFamily::Metal))
        || (mat.wear_family.is_none() && mat.metallic > 0.5);

    mix3_f32(&mut mat.color, mat.wear_tint, 0.72 * w_tint);
    if is_metal {
        mat.roughness += (0.78 - mat.roughness) * (0.65 * w_tint);
        mat.metallic *= 1.0 - 0.70 * w_tint;
    }
    mix3_f32(&mut mat.color, mat.wear_bare, 0.65 * w_worn);
    mat.roughness += (mat.roughness.max(0.82) - mat.roughness) * (0.60 * w_worn);
    mat.clearcoat *= 1.0 - 0.90 * w_worn;
    mat.roughness += (0.44 - mat.roughness) * (0.70 * w_smudge);
    mat.clearcoat_roughness = clamp_f32(mat.clearcoat_roughness + 0.25 * w_smudge, 0.045, 1.0);
    mix3_f32(&mut mat.color, [0.56, 0.53, 0.47], 0.78 * w_dust);
    mat.roughness += (0.96 - mat.roughness) * (0.85 * w_dust);
    mat.metallic *= 1.0 - 0.85 * w_dust;
    mat.clearcoat *= 1.0 - 0.90 * w_dust;

    for c in &mut mat.color {
        *c = clamp_f32(*c, 0.0, 1.0);
    }
    mat.roughness = clamp_f32(mat.roughness, 0.045, 1.0);
    mat.metallic = clamp_f32(mat.metallic, 0.0, 1.0);
    mat.clearcoat = clamp_f32(mat.clearcoat, 0.0, 1.0);
    mat
}

/// Folds the mean RGBA8 vertex wear of `wear_bytes` onto `mat` (used by coarse
/// box/triangle probe scenes in [`crate::probes::GiScene`]).
#[inline(never)]
pub fn apply_mean_mesh_wear(mat: Material, wear_bytes: &[u8]) -> Material {
    if wear_bytes.len() < 4 {
        return mat;
    }
    let mut sum = [0u32; 4];
    let cnt = wear_bytes.len() / 4;
    for px in wear_bytes.chunks_exact(4) {
        for c in 0..4 {
            sum[c] += u32::from(px[c]);
        }
    }
    let inv = 1.0 / (cnt as f32 * 255.0);
    apply_wear_to_material(
        mat,
        [
            sum[0] as f32 * inv,
            sum[1] as f32 * inv,
            sum[2] as f32 * inv,
            sum[3] as f32 * inv,
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::OrbitCamera;
    use crate::commands::{Command, CommandBuffer};
    use crate::frame::{encode_frame, FrameBuf};
    use crate::mesh::Mesh;
    use crate::trace::scene::TraceScene;
    use simbiguity_geometry::Wall;
    use simbiguity_math::Mat4;
    use simbiguity_texture::Environment;

    /// Acceptance value (`open_plane_daylight_factor_is_one`): an upward point
    /// on an open floor with no walls or ceiling reaches sky on every cosine
    /// hemisphere ray (`1.0 ± 0.02`).
    #[test]
    fn open_plane_daylight_factor_is_one() {
        let mut scene = Scene::new();
        let floor = scene.add_mesh(Mesh::cuboid(Vec3::new(10.0, 0.2, 10.0)));
        scene.add_node(
            floor,
            Mat4::translation(Vec3::new(0.0, -0.1, 0.0)),
            Material::pbr([0.5; 3], 0.8, 0.0),
        );
        let trace = TraceScene::from_scene(&scene);
        let room = Aabb {
            min: Vec3::new(-5.0, 0.0, -5.0),
            max: Vec3::new(5.0, 3.0, 5.0),
        };
        let df =
            compute_daylight_factor(&trace, Vec3::new(0.0, 0.001, 0.0), Vec3::Y, &[], &room, 7);
        assert!(
            (df - 1.0).abs() <= 0.02,
            "expected open-plane daylight factor 1.0 ± 0.02, got {df}"
        );
    }

    /// Acceptance value (`point_facing_blank_wall_daylight_factor_is_zero`):
    /// inside an enclosed windowless room with no openings, every ray hits a
    /// wall or ceiling and the daylight factor is exact `0.0`.
    #[test]
    fn point_facing_blank_wall_daylight_factor_is_zero() {
        let mut scene = Scene::new();
        let slab = scene.add_mesh(Mesh::cuboid(Vec3::new(4.0, 0.2, 4.0)));
        let wall_x = scene.add_mesh(Mesh::cuboid(Vec3::new(0.2, 3.0, 4.0)));
        let wall_z = scene.add_mesh(Mesh::cuboid(Vec3::new(4.0, 3.0, 0.2)));
        let mat = Material::pbr([0.7; 3], 0.9, 0.0);
        scene.add_node(slab, Mat4::translation(Vec3::new(0.0, -0.1, 0.0)), mat);
        scene.add_node(slab, Mat4::translation(Vec3::new(0.0, 3.1, 0.0)), mat);
        scene.add_node(wall_x, Mat4::translation(Vec3::new(-2.1, 1.5, 0.0)), mat);
        scene.add_node(wall_x, Mat4::translation(Vec3::new(2.1, 1.5, 0.0)), mat);
        scene.add_node(wall_z, Mat4::translation(Vec3::new(0.0, 1.5, -2.1)), mat);
        scene.add_node(wall_z, Mat4::translation(Vec3::new(0.0, 1.5, 2.1)), mat);
        let trace = TraceScene::from_scene(&scene);
        let room = Aabb {
            min: Vec3::new(-2.0, 0.0, -2.0),
            max: Vec3::new(2.0, 3.0, 2.0),
        };
        let df = compute_daylight_factor(
            &trace,
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            &[],
            &room,
            11,
        );
        assert_eq!(
            df, 0.0,
            "expected 0.0 daylight factor in closed room, got {df}"
        );
    }

    /// Acceptance value (`wear_stream_not_resent_per_frame`): after static wear
    /// streams are baked onto a scene, encoding frames 2..=60 sends zero mesh
    /// or wear-stream upload traffic (`UpdateMesh` count == 0).
    #[test]
    fn wear_stream_not_resent_per_frame() {
        let mut scene = Scene::new();
        let cube = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        scene.add_node(
            cube,
            Mat4::translation(Vec3::new(0.0, 0.5, 0.0)),
            Material::pbr([0.6, 0.4, 0.2], 0.5, 0.0),
        );
        let stats = bake_scene_wear(
            &mut scene,
            &WearInputs {
                lived_in: LivedIn::DEFAULT,
                traffic: vec![vec![[-2.0, 0.0], [2.0, 0.0]]],
                windows: vec![Opening {
                    wall: Wall::PlusX,
                    centre: 0.0,
                    bottom: 0.5,
                    width: 1.0,
                    height: 1.0,
                }],
                room: Aabb {
                    min: Vec3::new(-2.0, 0.0, -2.0),
                    max: Vec3::new(2.0, 3.0, 2.0),
                },
                seed: 101,
            },
        );
        assert!(stats.stream_bytes > 0);
        let cam = OrbitCamera::default();
        let mut buf = FrameBuf::new();
        let mut out = CommandBuffer::new();
        let mut resent_bytes = 0usize;
        for frame in 1..=60 {
            encode_frame(&scene, &cam, 320, 200, &mut buf, &mut out);
            if frame >= 2 {
                let cmds = CommandBuffer::decode(out.words()).expect("decode frame");
                for cmd in cmds {
                    if let Command::UpdateMesh { vertices, .. } = cmd {
                        resent_bytes += vertices.len() * 4;
                    }
                }
            }
        }
        assert_eq!(
            resent_bytes, 0,
            "static wear stream must not be re-sent in frames 2..=60"
        );
    }

    /// Acceptance value (`wear_restyle_cost_ratio`): restyling cached
    /// `WearGeometry` across ~5,000 vertices stays within `1.25×` of the
    /// calibrated reference work loop (`SameRunRatio`).
    #[test]
    #[ignore = "same_run_ratio"]
    fn wear_restyle_cost_ratio() {
        let mut scene = Scene::new();
        let m = scene.add_mesh(Mesh::sphere(0.8, 32, 64));
        scene.add_node(m, Mat4::IDENTITY, Material::pbr([0.5, 0.3, 0.2], 0.6, 0.0));
        let (geo, stats) = bake_wear_geometry(
            &mut scene,
            &WearInputs {
                lived_in: LivedIn::DEFAULT,
                traffic: vec![vec![[-1.0, 0.0], [1.0, 0.0]]],
                windows: Vec::new(),
                room: Aabb {
                    min: Vec3::new(-2.0, -2.0, -2.0),
                    max: Vec3::new(2.0, 2.0, 2.0),
                },
                seed: 7,
            },
        );
        assert!(stats.vertex_count > 1_000);
        assert_eq!(geo.vertex_count(), stats.vertex_count);
        assert_eq!(geo.stream_bytes(), stats.stream_bytes);

        // Warm up before timing.
        restyle_scene_wear(&mut scene, &geo, LivedIn::DEFAULT);

        const REF_ITERS: u32 = 12_000_000;
        const MAX_RATIO: f64 = 1.25;
        let measurement = simbiguity_core::timing::measure_interleaved_ratio(
            5,
            || {
                restyle_scene_wear(
                    &mut scene,
                    &geo,
                    LivedIn {
                        age_years: 75.0,
                        use_level: 0.8,
                        environment: Environment::DryRoom,
                    },
                );
            },
            || {
                let _ = simbiguity_core::timing::reference_work_loop(REF_ITERS);
            },
        );
        if let Err(msg) = simbiguity_core::timing::check_ratio_budget(
            &measurement,
            MAX_RATIO,
            cfg!(not(coverage)),
            "wear_restyle_cost_ratio",
        ) {
            panic!("{msg}");
        }
    }

    /// Exercises `apply_wear_to_material`, `apply_mean_mesh_wear`,
    /// `min_traffic_distance`, shared-mesh cloning in `bake_wear_geometry`,
    /// and `LivedIn::NEW` zeroing in `restyle_scene_wear`.
    #[test]
    fn wear_material_blending_and_helpers() {
        let base = Material::pbr([0.8, 0.6, 0.2], 0.2, 1.0)
            .with_wear_family(WearFamily::Metal)
            .with_wear_targets([0.85, 0.65, 0.22], [0.24, 0.21, 0.16]);
        assert_eq!(base.wear_bare, [0.85, 0.65, 0.22]);
        assert_eq!(base.wear_tint, [0.24, 0.21, 0.16]);
        let unchanged = apply_wear_to_material(base, [0.0; 4]);
        assert_eq!(unchanged.color, base.color);
        let dusty = apply_wear_to_material(base, [1.0, 0.0, 0.0, 0.0]);
        assert!(dusty.roughness > 0.8 && dusty.metallic < 0.2);
        let tarnished = apply_wear_to_material(base, [0.0, 0.0, 0.0, 1.0]);
        assert!(tarnished.roughness > base.roughness && tarnished.metallic < base.metallic);
        let smudged = apply_wear_to_material(base, [0.0, 0.5, 1.0, 0.0]);
        assert!(smudged.roughness > base.roughness);

        assert_eq!(apply_mean_mesh_wear(base, &[]).color, base.color);
        let mean_dust = apply_mean_mesh_wear(base, &[255, 0, 0, 0, 255, 0, 0, 0]);
        assert!(mean_dust.roughness > 0.8);

        assert_eq!(min_traffic_distance(0.0, 0.0, &[]), 10.0);
        let d = min_traffic_distance(0.0, 1.0, &[vec![[-2.0, 0.0], [2.0, 0.0]]]);
        assert!((d - 1.0).abs() <= 1e-9);

        // Two nodes sharing one mesh must be split so each gets its own wear stream.
        let mut scene = Scene::new();
        assert!(!scene.has_wear());
        let cube = scene.add_mesh(Mesh::cuboid(Vec3::new(0.5, 0.5, 0.5)));
        scene.set_mesh_wear(cube, vec![12, 34, 56, 78]);
        assert!(scene.has_wear());
        assert_eq!(scene.mesh_wear(cube), &[12, 34, 56, 78]);
        let n0 = scene.add_node(cube, Mat4::translation(Vec3::new(-1.0, 0.25, 0.0)), base);
        let n1 = scene.add_node(cube, Mat4::translation(Vec3::new(1.0, 0.25, 0.0)), base);
        let (geo, stats) = bake_wear_geometry(
            &mut scene,
            &WearInputs {
                lived_in: LivedIn::DEFAULT,
                traffic: Vec::new(),
                windows: Vec::new(),
                room: Aabb {
                    min: Vec3::new(-2.0, 0.0, -2.0),
                    max: Vec3::new(2.0, 2.0, 2.0),
                },
                seed: 5,
            },
        );
        assert_eq!(stats.baked_nodes, 2);
        assert_ne!(scene.nodes[n0.0].mesh, scene.nodes[n1.0].mesh);
        restyle_scene_wear(&mut scene, &geo, LivedIn::NEW);
        assert!(scene
            .mesh_wear(scene.nodes[n0.0].mesh)
            .iter()
            .all(|&b| b == 0));
    }
}
