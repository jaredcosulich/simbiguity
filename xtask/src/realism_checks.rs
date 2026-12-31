//! Fast plausibility checks computed directly from rendered sRGB frames,
//! G-buffers, encoded draw commands, and scene geometry.

use std::collections::HashSet;

use simbiguity_geometry::{Aabb, Bvh, Ray};
use simbiguity_math::Vec3;
use simbiguity_render::camera::Camera;
use simbiguity_render::commands::{Command, CommandBuffer};
use simbiguity_render::scene::{LightSource, Scene, Shading, MAX_LIGHTS};
use simbiguity_render::shadow::{ARRAY_TARGET, MAX_SHADOWS};
use simbiguity_render::shadow_pass::casts_shadow;
use simbiguity_render::{encode_frame, FrameBuf};

use crate::realism_image::RgbImage;

/// Share of pixels with clipped highlights (all RGB channels `>= 0.995`).
pub fn clipped_fraction(image: &RgbImage) -> f64 {
    if image.pixels.is_empty() {
        return 0.0;
    }
    let clipped = image
        .pixels
        .iter()
        .filter(|p| p[0] >= 0.995 && p[1] >= 0.995 && p[2] >= 0.995)
        .count();
    clipped as f64 / image.pixels.len() as f64
}

/// Share of pixels with crushed blacks (all RGB channels `<= 0.01`).
pub fn crushed_fraction(image: &RgbImage) -> f64 {
    if image.pixels.is_empty() {
        return 0.0;
    }
    let crushed = image
        .pixels
        .iter()
        .filter(|p| p[0] <= 0.01 && p[1] <= 0.01 && p[2] <= 0.01)
        .count();
    crushed as f64 / image.pixels.len() as f64
}

/// Luminance histogram and natural-range judgement for an sRGB image.
#[derive(Debug, Clone, PartialEq)]
pub struct LuminanceStats {
    /// 16 normalized bins across `[0, 1]` sRGB luminance (sum = 1.0).
    pub histogram: [f64; 16],
    /// Median sRGB luminance.
    pub median: f64,
    /// 5th percentile luminance.
    pub p05: f64,
    /// 95th percentile luminance.
    pub p95: f64,
    /// `true` when the frame is neither collapsed to black/white nor flat.
    pub in_natural_range: bool,
}

/// Computes the 16-bin luminance histogram and natural-range check.
pub fn luminance_stats(image: &RgbImage) -> LuminanceStats {
    let mut histogram = [0.0; 16];
    if image.pixels.is_empty() {
        return LuminanceStats {
            histogram,
            median: 0.0,
            p05: 0.0,
            p95: 0.0,
            in_natural_range: false,
        };
    }
    let mut lumas = Vec::with_capacity(image.pixels.len());
    for &[r, g, b] in &image.pixels {
        let y = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
        let bin = ((y * 16.0).floor() as usize).min(15);
        histogram[bin] += 1.0;
        lumas.push(y);
    }
    let n = lumas.len() as f64;
    for b in &mut histogram {
        *b /= n;
    }
    lumas.sort_by(f64::total_cmp);
    let q = |p: f64| -> f64 {
        let idx = ((p * (lumas.len() - 1) as f64).round() as usize).min(lumas.len() - 1);
        lumas[idx]
    };
    let p05 = q(0.05);
    let median = q(0.50);
    let p95 = q(0.95);
    let in_natural_range = (0.04..=0.88).contains(&median) && (p95 - p05) >= 0.08;
    LuminanceStats {
        histogram,
        median,
        p05,
        p95,
        in_natural_range,
    }
}

pub use simbiguity_reference::GBuffer;
#[cfg(test)]
pub use simbiguity_reference::GBufferPixel;

/// Share of covered (non-sky) pixels hitting an opaque material that carries
/// no texture maps (`albedo`, `normal`, `metal_rough`, `height` all `None`).
pub fn untextured_area_fraction(scene: &Scene, gbuffer: &GBuffer) -> f64 {
    let mut covered = 0usize;
    let mut untextured = 0usize;
    for px in &gbuffer.pixels {
        let Some(node_idx) = px.node else {
            continue;
        };
        let Some(node) = scene.nodes.get(node_idx) else {
            continue;
        };
        if node.material.shading == Shading::Unlit || node.material.shading == Shading::Glow {
            continue;
        }
        covered += 1;
        let m = &node.material.maps;
        let has_map = m.albedo.is_some()
            || m.normal.is_some()
            || m.metal_rough.is_some()
            || m.height.is_some();
        if !has_map {
            untextured += 1;
        }
    }
    if covered == 0 {
        0.0
    } else {
        untextured as f64 / covered as f64
    }
}

fn light_is_active(light: &LightSource) -> bool {
    match light.without_spectrum() {
        LightSource::Sun { lux, .. } => lux > 0.0,
        LightSource::Point { lumens, .. }
        | LightSource::Spot { lumens, .. }
        | LightSource::Area { lumens, .. } => lumens > 0.0,
        LightSource::Projector { lux, .. } => lux > 0.0,
        LightSource::Spectral { .. } => false,
    }
}

/// Counts active lights in `scene` that do not cast a shadow in the encoded
/// frame (`encode_frame` + `CommandBuffer::decode`).
///
/// A light counts as unshadowed when it is missing from `scene.shadows` or
/// when the encoded command buffer binds fewer shadow slots than the active
/// lights within `MAX_SHADOWS`.
pub fn lights_without_shadow(
    scene: &Scene,
    camera: &impl Camera,
    width: u32,
    height: u32,
) -> usize {
    let mut buf = FrameBuf::new();
    let mut cmd_buf = CommandBuffer::new();
    encode_frame(scene, camera, width, height, &mut buf, &mut cmd_buf);
    let commands = CommandBuffer::decode(cmd_buf.words()).unwrap_or_default();

    let mut encoded_lights = 0usize;
    let mut bound_shadow_slots: HashSet<u32> = HashSet::new();
    let mut drawn_flat_layers: HashSet<u32> = HashSet::new();
    let mut flat_array_bound = false;
    for cmd in &commands {
        match cmd {
            Command::SetLights(lights) => {
                encoded_lights = encoded_lights.max(lights.len());
            }
            Command::BindShadowLayer { target, layer } if *target == ARRAY_TARGET => {
                drawn_flat_layers.insert(*layer);
            }
            Command::BindShadow { target, .. } if *target == ARRAY_TARGET => {
                flat_array_bound = true;
            }
            Command::BindShadow { slot, .. } => {
                bound_shadow_slots.insert(*slot);
            }
            _ => {}
        }
    }
    if flat_array_bound {
        bound_shadow_slots.extend(drawn_flat_layers);
    }

    let active_indices: Vec<usize> = scene
        .lights
        .iter()
        .enumerate()
        .filter_map(|(i, l)| light_is_active(l).then_some(i))
        .collect();

    let missing_config = active_indices
        .iter()
        .filter(|&&idx| !scene.shadows.iter().any(|s| s.light == idx))
        .count();

    // `shadow_pass` intentionally skips allocating shadow maps when a scene has
    // no shadow-casting meshes or instance sets (e.g. pure clipmap terrain +
    // emissive overlays). In that case every active light still needs a
    // `scene.shadows` entry (`missing_config`), without requiring empty passes.
    let has_shadow_casters = scene.nodes.iter().any(|n| {
        casts_shadow(n)
            && scene
                .meshes
                .get(n.mesh.0 as usize)
                .is_some_and(|m| !m.indices.is_empty())
    }) || scene
        .instance_sets
        .iter()
        .any(|s| s.casts_shadow && !s.transforms.is_empty());

    let missing_bound = if has_shadow_casters {
        let expected_bound = active_indices
            .len()
            .min(encoded_lights.max(active_indices.len().min(MAX_LIGHTS)))
            .min(MAX_SHADOWS);
        expected_bound.saturating_sub(bound_shadow_slots.len())
    } else {
        0
    };

    missing_config.max(missing_bound)
}

/// World-space triangle linked to its source `Scene::nodes` index.
struct SceneTri {
    p: [Vec3; 3],
    node: usize,
}

fn build_node_bvh(scene: &Scene) -> (Vec<SceneTri>, Bvh) {
    let mut tris = Vec::new();
    let mut boxes = Vec::new();
    for (node_idx, node) in scene.nodes.iter().enumerate() {
        if !node.visible || node.material.shading == Shading::Glow {
            continue;
        }
        let Some(mesh) = scene.meshes.get(node.mesh.0 as usize) else {
            continue;
        };
        for tri in mesh.indices.chunks_exact(3) {
            let p0 = node
                .transform
                .transform_point(mesh.position(tri[0] as usize));
            let p1 = node
                .transform
                .transform_point(mesh.position(tri[1] as usize));
            let p2 = node
                .transform
                .transform_point(mesh.position(tri[2] as usize));
            if (p1 - p0).cross(p2 - p0).length_squared() < 1e-18 {
                continue;
            }
            tris.push(SceneTri {
                p: [p0, p1, p2],
                node: node_idx,
            });
            boxes.push(Aabb::around([p0, p1, p2]));
        }
    }
    let bvh = Bvh::build(&boxes);
    (tris, bvh)
}

fn nearest_other_node(
    tris: &[SceneTri],
    bvh: &Bvh,
    ray: &Ray,
    skip_node: usize,
    max_t: f64,
) -> Option<f64> {
    bvh.nearest(ray, |i| {
        let tri = &tris[i];
        if tri.node == skip_node {
            return None;
        }
        let h = ray.intersect_triangle(tri.p[0], tri.p[1], tri.p[2])?;
        (h.t >= 0.0 && h.t < max_t).then_some(h.t)
    })
    .map(|(_, d)| d)
}

/// Collects world-space bounding boxes for every visible, opaque, non-emissive
/// node in `scene`.
fn collect_solid_node_bounds(scene: &Scene) -> Vec<(usize, Aabb)> {
    let mut node_bounds = Vec::new();
    for (i, node) in scene.nodes.iter().enumerate() {
        if !node.visible
            || node.material.shading == Shading::Glow
            || node.material.shading == Shading::Unlit
            || node.material.emissive > 0.0
        {
            continue;
        }
        let Some(mesh) = scene.meshes.get(node.mesh.0 as usize) else {
            continue;
        };
        let b = mesh.bounds().transformed(&node.transform);
        if b.is_empty() {
            continue;
        }
        node_bounds.push((i, b));
    }
    node_bounds
}

/// Probes downward from a 3×3 grid across a node's bottom face and returns the
/// smallest vertical gap to another solid surface (`f64::INFINITY` if none).
fn min_downward_gap(tris: &[SceneTri], bvh: &Bvh, idx: usize, b: Aabb, max_gap: f64) -> f64 {
    let ext = b.max - b.min;
    let mut min_gap = f64::INFINITY;
    for gx in 0..3 {
        let fx = 0.15 + 0.35 * (gx as f64);
        for gz in 0..3 {
            let fz = 0.15 + 0.35 * (gz as f64);
            let origin = Vec3::new(b.min.x + ext.x * fx, b.min.y + 1e-4, b.min.z + ext.z * fz);
            let ray = Ray::new(origin, -Vec3::Y);
            if let Some(d) = nearest_other_node(tris, bvh, &ray, idx, max_gap + 1e-3) {
                let gap = (d - 1e-4).max(0.0);
                min_gap = min_gap.min(gap);
            }
        }
    }
    min_gap
}

/// Returns `true` when another solid touches `b` on its top or any of its four
/// sides within `tol` (e.g., ceiling fixtures, wall brackets, doorway lintels).
fn is_attached_to_neighbor(idx: usize, b: Aabb, node_bounds: &[(usize, Aabb)], tol: f64) -> bool {
    let expanded = Aabb {
        min: b.min - Vec3::new(tol, 0.0, tol),
        max: b.max + Vec3::new(tol, tol, tol),
    };
    node_bounds.iter().any(|&(other_idx, ob)| {
        if other_idx == idx {
            return false;
        }
        let overlap_x = expanded.min.x <= ob.max.x && expanded.max.x >= ob.min.x;
        let overlap_y = b.min.y <= ob.max.y && expanded.max.y >= ob.min.y;
        let overlap_z = expanded.min.z <= ob.max.z && expanded.max.z >= ob.min.z;
        overlap_x && overlap_y && overlap_z
    })
}

/// Detects objects that hover above a floor/support with no contact and no
/// contact shadow grounding them.
///
/// An opaque, non-emissive node is counted as floating when:
/// - there is another solid surface directly beneath its footprint;
/// - the vertical gap from its bottom to the highest surface underneath is
///   strictly above the contact tolerance (`1.5 cm`) and within `2.0 m`;
/// - no side or top face of the node touches another solid (so wall-mounted
///   or ceiling-hung fixtures are not flagged).
pub fn floating_objects(scene: &Scene) -> usize {
    const CONTACT_TOL: f64 = 0.015;
    const MAX_GAP: f64 = 2.0;

    let (tris, bvh) = build_node_bvh(scene);
    if tris.is_empty() {
        return 0;
    }

    let node_bounds = collect_solid_node_bounds(scene);
    let mut floating = 0usize;
    for &(idx, b) in &node_bounds {
        let ext = b.max - b.min;
        if ext.x < 1e-3 || ext.y < 1e-3 || ext.z < 1e-3 {
            continue;
        }

        let gap = min_downward_gap(&tris, &bvh, idx, b, MAX_GAP);
        if !gap.is_finite() || gap <= CONTACT_TOL || gap > MAX_GAP {
            continue;
        }
        if is_attached_to_neighbor(idx, b, &node_bounds, CONTACT_TOL) {
            continue;
        }
        floating += 1;
    }

    floating
}
