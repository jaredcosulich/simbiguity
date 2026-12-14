//! Deterministic `WGPT` binary scene packer for the WebGPU compute path-tracer prototype.
//!
//! Serializes a `TraceScene` (SAH BVH nodes, leaf-ordered triangles, BSDF materials,
//! spectral Fresnel LUTs, analytic lights, MIS spherical area lights, `E_ss` LUT, and
//! IES profiles) into 16-byte-aligned little-endian sections for direct WGSL upload.

use simbiguity_math::Vec3;
use simbiguity_render::brdf::{multiscatter_lut, spectral_fresnel, PI};
use simbiguity_render::scene::{LightShape, LightSource, Material, Scene, Shading};
use simbiguity_render::trace::{Bsdf, TraceMaterial, TraceScene, TraceTriangle};

use crate::webgpu_bvh::{build_gpu_bvh, GpuBvhNode};

/// Magic word for `scene.bin` ("WGPT" in little-endian).
pub(crate) const MAGIC: u32 = 0x5747_5054;
/// Binary format version for `scene.bin`.
pub(crate) const VERSION: u32 = 1;
/// Polar samples per packed 1D IES profile (`0..=180` deg padded to 192 floats).
pub(crate) const IES_SAMPLES: usize = 192;
/// Angular samples per packed spectral Fresnel LUT (`cos_theta` in `0..=1`).
pub(crate) const FRESNEL_LUT_SAMPLES: usize = 64;

fn push_f32(buf: &mut Vec<u8>, v: f32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

/// Summary statistics of a packed `TraceScene`.
#[derive(Debug, Clone)]
pub(crate) struct SceneExportStats {
    pub tri_count: usize,
    pub bvh_node_count: usize,
    pub bvh_max_depth: usize,
    pub mat_count: usize,
    pub light_count: usize,
    pub area_light_count: usize,
    pub fresnel_lut_count: usize,
    pub ies_profile_count: usize,
    pub total_bytes: usize,
    pub bsdf_counts: [usize; 9],
}

/// Computes `casts_shadow` per `TraceScene::materials` entry using the exact
/// same promoted-bulb logic as `TraceScene::from_scene`.
pub(crate) fn compute_casts_shadow_flags(scene: &Scene, expected_mats: usize) -> Vec<bool> {
    let mut promoted = vec![false; scene.nodes.len()];
    for &light in &scene.lights {
        let pos = match light {
            LightSource::Point { position, .. } | LightSource::Spot { position, .. } => {
                Some(position)
            }
            LightSource::Area {
                position,
                shape: LightShape::Sphere { .. },
                ies: None,
                ..
            } => Some(position),
            _ => None,
        };
        if let Some(position) = pos {
            for (i, node) in scene.nodes.iter().enumerate() {
                if promoted[i] || !node.visible || node.material.shading != Shading::Unlit {
                    continue;
                }
                let Some(mesh) = scene.meshes.get(node.mesh.0 as usize) else {
                    continue;
                };
                let bounds = mesh.bounds().transformed(&node.transform);
                let ext = (bounds.max - bounds.min) * 0.5;
                let radius = (ext.x + ext.y + ext.z) / 3.0;
                if (bounds.centre() - position).length() <= 0.01 && radius > 1e-4 && radius < 0.5 {
                    promoted[i] = true;
                    break;
                }
            }
        }
    }
    let mut out = Vec::with_capacity(expected_mats);
    for (idx, node) in scene.nodes.iter().enumerate() {
        if !node.visible || promoted[idx] || node.material.shading == Shading::Glow {
            continue;
        }
        if scene.meshes.get(node.mesh.0 as usize).is_some() {
            out.push(!(node.material.shading == Shading::Unlit && node.material.emissive > 0.0));
        }
    }
    out.resize(expected_mats, true);
    out
}

/// Packs 32-byte `GpuBvhNode` records (emitting a zero placeholder when empty).
pub(crate) fn pack_bvh_nodes(nodes: &[GpuBvhNode]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(nodes.len().max(1) * 32);
    if nodes.is_empty() {
        for _ in 0..8 {
            push_u32(&mut buf, 0);
        }
        return buf;
    }
    for n in nodes {
        push_f32(&mut buf, n.bmin[0]);
        push_f32(&mut buf, n.bmin[1]);
        push_f32(&mut buf, n.bmin[2]);
        push_u32(&mut buf, n.left_or_start);
        push_f32(&mut buf, n.bmax[0]);
        push_f32(&mut buf, n.bmax[1]);
        push_f32(&mut buf, n.bmax[2]);
        push_u32(&mut buf, n.right_or_count);
    }
    buf
}

/// Packs triangles reordered in BVH leaf order (112 bytes / 28 words per triangle).
pub(crate) fn pack_triangles(
    triangles: &[TraceTriangle],
    order: &[u32],
    casts_shadow: &[bool],
) -> Vec<u8> {
    let mut buf = Vec::with_capacity(order.len().max(1) * 112);
    if order.is_empty() {
        for _ in 0..28 {
            push_u32(&mut buf, 0);
        }
        return buf;
    }
    for &orig_idx in order {
        let t = &triangles[orig_idx as usize];
        let p0 = t.p[0];
        let e1 = t.p[1] - p0;
        let e2 = t.p[2] - p0;
        let flags = u32::from(casts_shadow.get(t.material).copied().unwrap_or(true));
        // vec4 0: p0.xyz, mat_idx
        push_f32(&mut buf, p0.x as f32);
        push_f32(&mut buf, p0.y as f32);
        push_f32(&mut buf, p0.z as f32);
        push_u32(&mut buf, t.material as u32);
        // vec4 1: e1.xyz, flags
        push_f32(&mut buf, e1.x as f32);
        push_f32(&mut buf, e1.y as f32);
        push_f32(&mut buf, e1.z as f32);
        push_u32(&mut buf, flags);
        // vec4 2: e2.xyz, orig_idx
        push_f32(&mut buf, e2.x as f32);
        push_f32(&mut buf, e2.y as f32);
        push_f32(&mut buf, e2.z as f32);
        push_u32(&mut buf, orig_idx);
        // vec4 3..5: n0, n1, n2
        for nv in &t.n {
            push_f32(&mut buf, nv.x as f32);
            push_f32(&mut buf, nv.y as f32);
            push_f32(&mut buf, nv.z as f32);
            push_f32(&mut buf, 0.0);
        }
        // vec4 6: face_normal.xyz, 0
        push_f32(&mut buf, t.face_normal.x as f32);
        push_f32(&mut buf, t.face_normal.y as f32);
        push_f32(&mut buf, t.face_normal.z as f32);
        push_f32(&mut buf, 0.0);
    }
    buf
}

struct PackedMaterialFields {
    kind: u32,
    roughness: f32,
    metallic: f32,
    ior: f32,
    color: [f32; 3],
    clearcoat: f32,
    clearcoat_roughness: f32,
    sheen_color: [f32; 3],
    sheen_roughness: f32,
    sigma_a: [f32; 3],
    dispersion: f32,
    sigma_s: [f32; 3],
    sss_g: f32,
    anisotropy: f32,
    aniso_rot: f32,
    multiscatter: f32,
    fresnel_lut_idx: f32,
}

fn encode_bsdf_record(
    bsdf: Bsdf,
    fresnel_bytes: &mut Vec<u8>,
    fresnel_lut_count: &mut usize,
) -> PackedMaterialFields {
    let mut rec = PackedMaterialFields {
        kind: 0,
        roughness: 0.5,
        metallic: 0.0,
        ior: 1.5,
        color: [0.0; 3],
        clearcoat: 0.0,
        clearcoat_roughness: 0.0,
        sheen_color: [0.0; 3],
        sheen_roughness: 0.5,
        sigma_a: [0.0; 3],
        dispersion: 0.0,
        sigma_s: [0.0; 3],
        sss_g: 0.0,
        anisotropy: 0.0,
        aniso_rot: 0.0,
        multiscatter: 0.0,
        fresnel_lut_idx: -1.0,
    };

    match bsdf {
        Bsdf::Lambert { albedo } => {
            rec.kind = 0;
            rec.color = albedo.map(|c| c as f32);
        }
        Bsdf::Ggx {
            color,
            roughness,
            metallic,
        } => {
            rec.kind = 1;
            rec.color = color.map(|v| v as f32);
            rec.roughness = roughness as f32;
            rec.metallic = metallic as f32;
        }
        Bsdf::Dielectric {
            ior,
            roughness,
            sigma_a,
            dispersion,
        } => {
            rec.kind = 2;
            rec.color = [1.0; 3];
            rec.ior = ior as f32;
            rec.roughness = roughness as f32;
            rec.sigma_a = sigma_a.map(|v| v as f32);
            rec.dispersion = dispersion as f32;
        }
        Bsdf::Clearcoat {
            color,
            roughness,
            metallic,
            clearcoat,
            clearcoat_roughness,
            multiscatter,
        } => {
            rec.kind = 3;
            rec.color = color.map(|v| v as f32);
            rec.roughness = roughness as f32;
            rec.metallic = metallic as f32;
            rec.clearcoat = clearcoat as f32;
            rec.clearcoat_roughness = clearcoat_roughness as f32;
            rec.multiscatter = if multiscatter { 1.0 } else { 0.0 };
        }
        Bsdf::Sheen {
            color,
            roughness,
            metallic,
            sheen_color,
            sheen_roughness,
        } => {
            rec.kind = 4;
            rec.color = color.map(|v| v as f32);
            rec.roughness = roughness as f32;
            rec.metallic = metallic as f32;
            rec.sheen_color = sheen_color.map(|v| v as f32);
            rec.sheen_roughness = sheen_roughness as f32;
        }
        Bsdf::AnisoGgx {
            color,
            roughness,
            metallic,
            anisotropy,
            anisotropy_rotation,
            multiscatter,
        } => {
            rec.kind = 5;
            rec.color = color.map(|v| v as f32);
            rec.roughness = roughness as f32;
            rec.metallic = metallic as f32;
            rec.anisotropy = anisotropy as f32;
            rec.aniso_rot = anisotropy_rotation as f32;
            rec.multiscatter = if multiscatter { 1.0 } else { 0.0 };
        }
        Bsdf::Layered {
            color,
            roughness,
            metallic,
            clearcoat,
            clearcoat_roughness,
            sheen_color,
            sheen_roughness,
            anisotropy,
            anisotropy_rotation,
            multiscatter,
        } => {
            rec.kind = 6;
            rec.color = color.map(|v| v as f32);
            rec.roughness = roughness as f32;
            rec.metallic = metallic as f32;
            rec.clearcoat = clearcoat as f32;
            rec.clearcoat_roughness = clearcoat_roughness as f32;
            rec.sheen_color = sheen_color.map(|v| v as f32);
            rec.sheen_roughness = sheen_roughness as f32;
            rec.anisotropy = anisotropy as f32;
            rec.aniso_rot = anisotropy_rotation as f32;
            rec.multiscatter = if multiscatter { 1.0 } else { 0.0 };
        }
        Bsdf::Spectral {
            color,
            roughness,
            metallic,
            optical_metal,
            film_thickness_nm,
            film_ior,
            substrate_ior,
            multiscatter,
        } => {
            rec.kind = 7;
            rec.color = color.map(|v| v as f32);
            rec.roughness = roughness as f32;
            rec.metallic = metallic as f32;
            rec.ior = substrate_ior as f32;
            rec.multiscatter = if multiscatter { 1.0 } else { 0.0 };
            let mut tmp = Material::pbr(rec.color, rec.roughness, rec.metallic)
                .with_ior(rec.ior)
                .with_multiscatter(multiscatter);
            tmp.optical_metal = optical_metal;
            tmp.film_thickness_nm = film_thickness_nm as f32;
            tmp.film_ior = film_ior as f32;
            rec.fresnel_lut_idx = *fresnel_lut_count as f32;
            *fresnel_lut_count += 1;
            for s in 0..FRESNEL_LUT_SAMPLES {
                let cos_t = s as f64 / (FRESNEL_LUT_SAMPLES - 1) as f64;
                let fr = spectral_fresnel(&tmp, cos_t).unwrap_or([0.04; 3]);
                push_f32(fresnel_bytes, fr[0] as f32);
                push_f32(fresnel_bytes, fr[1] as f32);
                push_f32(fresnel_bytes, fr[2] as f32);
                push_f32(fresnel_bytes, 1.0);
            }
        }
        Bsdf::Subsurface {
            sigma_s,
            sigma_a,
            g,
            ior,
            roughness,
        } => {
            rec.kind = 8;
            rec.sigma_s = sigma_s.map(|v| v as f32);
            rec.sigma_a = sigma_a.map(|v| v as f32);
            rec.sss_g = g as f32;
            rec.ior = ior as f32;
            rec.roughness = roughness as f32;
        }
    }
    rec
}

/// Packs 128-byte material records plus any spectral Fresnel LUT tables.
pub(crate) fn pack_materials_and_fresnel_luts(
    materials: &[TraceMaterial],
    casts_shadow: &[bool],
) -> (Vec<u8>, Vec<u8>, usize, [usize; 9]) {
    let mut mat_bytes = Vec::with_capacity(materials.len().max(1) * 128);
    let mut fresnel_bytes = Vec::new();
    let mut fresnel_lut_count = 0usize;
    let mut bsdf_counts = [0usize; 9];

    if materials.is_empty() {
        for _ in 0..32 {
            push_f32(&mut mat_bytes, 0.0);
        }
    } else {
        for (mi, mat) in materials.iter().enumerate() {
            let cs = if casts_shadow.get(mi).copied().unwrap_or(true) {
                1.0f32
            } else {
                0.0f32
            };
            let rec = encode_bsdf_record(mat.bsdf, &mut fresnel_bytes, &mut fresnel_lut_count);
            bsdf_counts[rec.kind as usize] += 1;
            let em = mat.emission.map(|v| v as f32);

            // v0: kind, roughness, metallic, ior
            push_f32(&mut mat_bytes, rec.kind as f32);
            push_f32(&mut mat_bytes, rec.roughness);
            push_f32(&mut mat_bytes, rec.metallic);
            push_f32(&mut mat_bytes, rec.ior);
            // v1: color.rgb, clearcoat
            for v in rec.color {
                push_f32(&mut mat_bytes, v);
            }
            push_f32(&mut mat_bytes, rec.clearcoat);
            // v2: emission.rgb, clearcoat_roughness
            for v in em {
                push_f32(&mut mat_bytes, v);
            }
            push_f32(&mut mat_bytes, rec.clearcoat_roughness);
            // v3: sheen_color.rgb, sheen_roughness
            for v in rec.sheen_color {
                push_f32(&mut mat_bytes, v);
            }
            push_f32(&mut mat_bytes, rec.sheen_roughness);
            // v4: sigma_a.rgb, dispersion
            for v in rec.sigma_a {
                push_f32(&mut mat_bytes, v);
            }
            push_f32(&mut mat_bytes, rec.dispersion);
            // v5: sigma_s.rgb, sss_g
            for v in rec.sigma_s {
                push_f32(&mut mat_bytes, v);
            }
            push_f32(&mut mat_bytes, rec.sss_g);
            // v6: anisotropy, aniso_rot, multiscatter, casts_shadow
            push_f32(&mut mat_bytes, rec.anisotropy);
            push_f32(&mut mat_bytes, rec.aniso_rot);
            push_f32(&mut mat_bytes, rec.multiscatter);
            push_f32(&mut mat_bytes, cs);
            // v7: fresnel_lut_idx, 0, 0, 0
            push_f32(&mut mat_bytes, rec.fresnel_lut_idx);
            push_f32(&mut mat_bytes, 0.0);
            push_f32(&mut mat_bytes, 0.0);
            push_f32(&mut mat_bytes, 0.0);
        }
    }

    if fresnel_bytes.is_empty() {
        for _ in 0..4 {
            push_f32(&mut fresnel_bytes, 0.0);
        }
    }
    (mat_bytes, fresnel_bytes, fresnel_lut_count, bsdf_counts)
}

struct PackedLightFields {
    kind: f32,
    p0: [f32; 3],
    col: [f32; 3],
    intensity: f32,
    p2: [f32; 3],
    w_or_r: f32,
    p3: [f32; 3],
    h_or_in: f32,
    range: f32,
    outer: f32,
    ies_p1: f32,
}

fn encode_analytic_light(light: LightSource) -> PackedLightFields {
    let finite_range = |r: f64| if r.is_finite() { r as f32 } else { 0.0 };
    match light {
        LightSource::Sun {
            direction,
            lux,
            color,
        } => {
            let d = direction.normalize().unwrap_or(Vec3::Y);
            PackedLightFields {
                kind: 0.0,
                p0: [d.x as f32, d.y as f32, d.z as f32],
                col: color,
                intensity: lux as f32,
                p2: [0.0; 3],
                w_or_r: 0.0,
                p3: [0.0; 3],
                h_or_in: 0.0,
                range: 0.0,
                outer: 0.0,
                ies_p1: 0.0,
            }
        }
        LightSource::Point {
            position,
            lumens,
            range,
            color,
        } => PackedLightFields {
            kind: 1.0,
            p0: [position.x as f32, position.y as f32, position.z as f32],
            col: color,
            intensity: lumens as f32,
            p2: [0.0; 3],
            w_or_r: 0.0,
            p3: [0.0; 3],
            h_or_in: 0.0,
            range: finite_range(range),
            outer: 0.0,
            ies_p1: 0.0,
        },
        LightSource::Spot {
            position,
            direction,
            lumens,
            inner,
            outer,
            range,
            color,
        } => {
            let d = direction.normalize().unwrap_or(-Vec3::Y);
            PackedLightFields {
                kind: 2.0,
                p0: [position.x as f32, position.y as f32, position.z as f32],
                col: color,
                intensity: lumens as f32,
                p2: [d.x as f32, d.y as f32, d.z as f32],
                w_or_r: 0.0,
                p3: [0.0; 3],
                h_or_in: inner as f32,
                range: finite_range(range),
                outer: outer as f32,
                ies_p1: 0.0,
            }
        }
        LightSource::Area {
            position,
            shape,
            lumens,
            range,
            color,
            axis,
            ies,
        } => {
            let ies_p1 = ies.map_or(0.0f32, |id| (id.0 + 1) as f32);
            let aim = axis.normalize().unwrap_or(-Vec3::Y);
            let p0 = [position.x as f32, position.y as f32, position.z as f32];
            let rng = finite_range(range);
            match shape {
                LightShape::Rect {
                    right,
                    up,
                    width,
                    height,
                } => {
                    let rn = right.normalize().unwrap_or(Vec3::X);
                    let un = up.normalize().unwrap_or(Vec3::Y);
                    PackedLightFields {
                        kind: 3.0,
                        p0,
                        col: color,
                        intensity: lumens as f32,
                        p2: [rn.x as f32, rn.y as f32, rn.z as f32],
                        w_or_r: width as f32,
                        p3: [un.x as f32, un.y as f32, un.z as f32],
                        h_or_in: height as f32,
                        range: rng,
                        outer: 0.0,
                        ies_p1,
                    }
                }
                LightShape::Sphere { radius } => PackedLightFields {
                    kind: 4.0,
                    p0,
                    col: color,
                    intensity: lumens as f32,
                    p2: [aim.x as f32, aim.y as f32, aim.z as f32],
                    w_or_r: radius as f32,
                    p3: [0.0; 3],
                    h_or_in: 0.0,
                    range: rng,
                    outer: 0.0,
                    ies_p1,
                },
                LightShape::Point => PackedLightFields {
                    kind: 1.0,
                    p0,
                    col: color,
                    intensity: lumens as f32,
                    p2: [aim.x as f32, aim.y as f32, aim.z as f32],
                    w_or_r: 0.0,
                    p3: [0.0; 3],
                    h_or_in: 0.0,
                    range: rng,
                    outer: 0.0,
                    ies_p1,
                },
                LightShape::Tube {
                    axis: tube_axis,
                    length,
                    radius,
                } => {
                    let ta = tube_axis.normalize().unwrap_or(Vec3::X);
                    PackedLightFields {
                        kind: 5.0,
                        p0,
                        col: color,
                        intensity: lumens as f32,
                        p2: [ta.x as f32, ta.y as f32, ta.z as f32],
                        w_or_r: length as f32,
                        p3: [aim.x as f32, aim.y as f32, aim.z as f32],
                        h_or_in: radius as f32,
                        range: rng,
                        outer: 0.0,
                        ies_p1,
                    }
                }
            }
        }
        LightSource::Projector {
            position,
            direction,
            lux,
            range,
            color,
            ..
        } => {
            let d = direction.normalize().unwrap_or(-Vec3::Z);
            PackedLightFields {
                kind: 1.0,
                p0: [position.x as f32, position.y as f32, position.z as f32],
                col: color,
                intensity: lux as f32,
                p2: [d.x as f32, d.y as f32, d.z as f32],
                w_or_r: 0.0,
                p3: [0.0; 3],
                h_or_in: 0.0,
                range: finite_range(range),
                outer: 0.0,
                ies_p1: 0.0,
            }
        }
    }
}

/// Packs analytic lights (5 `vec4<f32>` = 80 bytes per light).
pub(crate) fn pack_analytic_lights(lights: &[LightSource]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(lights.len().max(1) * 80);
    if lights.is_empty() {
        for _ in 0..20 {
            push_f32(&mut buf, 0.0);
        }
        return buf;
    }
    for &light in lights {
        let f = encode_analytic_light(light);
        for v in f.p0 {
            push_f32(&mut buf, v);
        }
        push_f32(&mut buf, f.kind);
        for v in f.col {
            push_f32(&mut buf, v);
        }
        push_f32(&mut buf, f.intensity);
        for v in f.p2 {
            push_f32(&mut buf, v);
        }
        push_f32(&mut buf, f.w_or_r);
        for v in f.p3 {
            push_f32(&mut buf, v);
        }
        push_f32(&mut buf, f.h_or_in);
        push_f32(&mut buf, f.range);
        push_f32(&mut buf, f.outer);
        push_f32(&mut buf, f.ies_p1);
        push_f32(&mut buf, 0.0);
    }
    buf
}

/// Packs spherical MIS area lights (4 `vec4<f32>` = 64 bytes per light).
pub(crate) fn pack_area_lights(trace: &TraceScene) -> Vec<u8> {
    let mut buf = Vec::with_capacity(trace.area_lights.len().max(1) * 64);
    if trace.area_lights.is_empty() {
        for _ in 0..16 {
            push_f32(&mut buf, 0.0);
        }
        return buf;
    }
    for al in &trace.area_lights {
        push_f32(&mut buf, al.center.x as f32);
        push_f32(&mut buf, al.center.y as f32);
        push_f32(&mut buf, al.center.z as f32);
        push_f32(&mut buf, al.radius as f32);
        push_f32(&mut buf, al.radiance[0] as f32);
        push_f32(&mut buf, al.radiance[1] as f32);
        push_f32(&mut buf, al.radiance[2] as f32);
        push_f32(
            &mut buf,
            if al.range.is_finite() {
                al.range as f32
            } else {
                0.0
            },
        );
        let (ax, has_spot, inner, outer) = match al.spot {
            Some((a, i, o)) => (
                [a.x as f32, a.y as f32, a.z as f32],
                1.0f32,
                i as f32,
                o as f32,
            ),
            None => ([0.0, -1.0, 0.0], 0.0f32, 0.0f32, 0.0f32),
        };
        for v in ax {
            push_f32(&mut buf, v);
        }
        push_f32(&mut buf, has_spot);
        push_f32(&mut buf, inner);
        push_f32(&mut buf, outer);
        push_f32(&mut buf, 0.0);
        push_f32(&mut buf, 0.0);
    }
    buf
}

/// Packs the 32×32 `E_ss` multiscatter LUT into 1024 little-endian `f32`s.
pub(crate) fn pack_ess_lut(trace: &TraceScene) -> Vec<u8> {
    let ess_tex = trace.ess_lut.clone().unwrap_or_else(multiscatter_lut);
    let mut buf = Vec::with_capacity(1024 * 4);
    for px in ess_tex.pixels.chunks_exact(4).take(1024) {
        push_f32(&mut buf, f32::from(px[0]) / 255.0);
    }
    while buf.len() < 1024 * 4 {
        push_f32(&mut buf, 1.0);
    }
    buf
}

/// Packs IES polar multiplier tables (`IES_SAMPLES` floats per profile).
pub(crate) fn pack_ies_profiles(trace: &TraceScene) -> Vec<u8> {
    let mut buf = Vec::new();
    if trace.ies_profiles.is_empty() {
        for _ in 0..4 {
            push_f32(&mut buf, 1.0);
        }
        return buf;
    }
    for prof in &trace.ies_profiles {
        let avg_cd = prof.total_lumens() / (4.0 * PI);
        for deg in 0..IES_SAMPLES {
            let theta = (deg.min(180) as f64).to_radians();
            let mult = if avg_cd > 1e-12 {
                prof.candela_at(theta, 0.0) / avg_cd
            } else {
                0.0
            };
            push_f32(&mut buf, mult as f32);
        }
    }
    buf
}

/// Writes the 20-word (80-byte) `WGPT` header before the packed buffer sections.
#[allow(clippy::too_many_arguments)]
fn write_scene_header(out: &mut Vec<u8>, stats: &SceneExportStats, offsets: [usize; 8]) {
    push_u32(out, MAGIC);
    push_u32(out, VERSION);
    push_u32(out, stats.bvh_node_count as u32);
    push_u32(out, stats.tri_count as u32);
    push_u32(out, stats.mat_count as u32);
    push_u32(out, stats.light_count as u32);
    push_u32(out, stats.area_light_count as u32);
    push_u32(out, stats.fresnel_lut_count as u32);
    push_u32(out, 1024);
    push_u32(out, stats.ies_profile_count as u32);
    for off in offsets {
        push_u32(out, off as u32);
    }
    push_u32(out, stats.total_bytes as u32);
    push_u32(out, 0);
}

/// Packs `trace` (from `scene`) into the binary `scene.bin` buffer.
pub(crate) fn pack_trace_scene(scene: &Scene, trace: &TraceScene) -> (Vec<u8>, SceneExportStats) {
    let (nodes, order, max_depth) = build_gpu_bvh(&trace.triangles);
    let casts_shadow = compute_casts_shadow_flags(scene, trace.materials.len());

    let bvh_bytes = pack_bvh_nodes(&nodes);
    let tri_bytes = pack_triangles(&trace.triangles, &order, &casts_shadow);
    let (mat_bytes, fresnel_bytes, fresnel_lut_count, bsdf_counts) =
        pack_materials_and_fresnel_luts(&trace.materials, &casts_shadow);
    let light_bytes = pack_analytic_lights(&trace.lights);
    let area_bytes = pack_area_lights(trace);
    let ess_bytes = pack_ess_lut(trace);
    let ies_bytes = pack_ies_profiles(trace);

    let header_bytes = 20 * 4;
    let bvh_off = header_bytes;
    let tri_off = bvh_off + bvh_bytes.len();
    let mat_off = tri_off + tri_bytes.len();
    let light_off = mat_off + mat_bytes.len();
    let area_off = light_off + light_bytes.len();
    let fresnel_off = area_off + area_bytes.len();
    let ess_off = fresnel_off + fresnel_bytes.len();
    let ies_off = ess_off + ess_bytes.len();
    let total_bytes = ies_off + ies_bytes.len();

    let stats = SceneExportStats {
        tri_count: order.len(),
        bvh_node_count: nodes.len(),
        bvh_max_depth: max_depth,
        mat_count: trace.materials.len(),
        light_count: trace.lights.len(),
        area_light_count: trace.area_lights.len(),
        fresnel_lut_count,
        ies_profile_count: trace.ies_profiles.len(),
        total_bytes,
        bsdf_counts,
    };

    let mut out = Vec::with_capacity(total_bytes);
    write_scene_header(
        &mut out,
        &stats,
        [
            bvh_off,
            tri_off,
            mat_off,
            light_off,
            area_off,
            fresnel_off,
            ess_off,
            ies_off,
        ],
    );
    out.extend_from_slice(&bvh_bytes);
    out.extend_from_slice(&tri_bytes);
    out.extend_from_slice(&mat_bytes);
    out.extend_from_slice(&light_bytes);
    out.extend_from_slice(&area_bytes);
    out.extend_from_slice(&fresnel_bytes);
    out.extend_from_slice(&ess_bytes);
    out.extend_from_slice(&ies_bytes);

    (out, stats)
}
