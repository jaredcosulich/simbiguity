//! Flattens outdoor and instanced [`Scene`] layers (`instance_sets`, `instances`,
//! `grass`, `terrain`, `ocean`, and alpha-tested foliage/impostors) into
//! [`TraceTriangle`]s and [`TraceMaterial`]s so CPU and WebGPU path-traced
//! references cover outdoor flagship scenes faithfully.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use simbiguity_geometry::Aabb;
use simbiguity_math::{float, Mat4, Vec3};

use crate::mesh::Mesh;
use crate::pathtrace::basis;
use crate::scene::{GrassLayer, InstanceSet, Material, Scene, Shading, Texture, TextureId};
use crate::trace::bsdf::Bsdf;
use crate::trace::outdoor_ocean::append_ocean_layer;
use crate::trace::outdoor_surfaces::append_terrain_clipmap;
use crate::trace::scene::{append_node_triangles, TraceMaterial, TraceTriangle};

/// Default alpha cutout threshold matching `site/js/shaders/impostor.frag`.
pub const FOLIAGE_ALPHA_CUTOFF: f32 = 0.45;
/// Bit 1 in packed `Triangle.flags` (`e1_flg.w`) signalling that bits `2..32`
/// store a 10-cell 3-bit barycentric alpha coverage grid (`N = 4`).
pub const TRI_ALPHA_MASK_BIT: u32 = 2;

/// Mutable triangle/material buffers accumulated during [`crate::trace::TraceScene::from_scene`].
pub(super) struct TraceBuilder<'a> {
    pub triangles: &'a mut Vec<TraceTriangle>,
    pub tangents: &'a mut Vec<([Vec3; 3], f64)>,
    pub alpha_masks: &'a mut Vec<u32>,
    pub boxes: &'a mut Vec<Aabb>,
    pub materials: &'a mut Vec<TraceMaterial>,
    pub casts_shadow: &'a mut Vec<bool>,
    pub alpha_cutoffs: &'a mut Vec<f32>,
    pub transmission_diffuse: &'a mut Vec<f32>,
    pub needs_lut: &'a mut bool,
}

impl TraceBuilder<'_> {
    pub(super) fn push_material(
        &mut self,
        mat: &Material,
        exp: f64,
        casts_shadow: bool,
        alpha_cutoff: f32,
    ) -> usize {
        let idx = self.materials.len();
        let emission = match mat.shading {
            Shading::Unlit => mat.color.map(|c| f64::from(c) / exp),
            _ if mat.emissive > 0.0 => mat
                .color
                .map(|c| f64::from(c) * f64::from(mat.emissive) / exp),
            _ => [0.0; 3],
        };
        if mat.multiscatter {
            *self.needs_lut = true;
        }
        self.materials.push(TraceMaterial {
            bsdf: Bsdf::from_material(mat),
            emission,
            #[cfg(not(target_arch = "wasm32"))]
            measured: None,
        });
        self.casts_shadow.push(casts_shadow);
        self.alpha_cutoffs.push(alpha_cutoff);
        self.transmission_diffuse.push(mat.transmission_diffuse);
        idx
    }

    pub(super) fn push_triangle(&mut self, p: [Vec3; 3], n: [Vec3; 3], material: usize) {
        self.push_triangle_with_alpha(p, n, material, 0);
    }

    pub(super) fn push_triangle_with_alpha(
        &mut self,
        p: [Vec3; 3],
        n: [Vec3; 3],
        material: usize,
        alpha_mask: u32,
    ) {
        let face = (p[1] - p[0]).cross(p[2] - p[0]);
        let Some(face_normal) = face.normalize() else {
            return;
        };
        let fix = |v: Vec3| v.normalize().unwrap_or(face_normal);
        self.triangles.push(TraceTriangle {
            p,
            n: [fix(n[0]), fix(n[1]), fix(n[2])],
            face_normal,
            material,
        });
        let (t, _) = basis(face_normal);
        self.tangents.push(([t, t, t], 1.0));
        self.alpha_masks.push(alpha_mask);
        self.boxes.push(Aabb::around(p));
    }
}

/// Detects whether `tex_id` carries alpha-tested transparency (at least 5% of
/// sampled texels with alpha `< 128`) and returns [`FOLIAGE_ALPHA_CUTOFF`] or `0.0`.
pub(super) fn detect_alpha_cutoff(textures: &[Texture], tex_id: Option<TextureId>) -> f32 {
    let Some(id) = tex_id else {
        return 0.0;
    };
    let Some(tex) = textures.get(id.0 as usize) else {
        return 0.0;
    };
    let px_count = tex.pixels.len() / 4;
    if px_count == 0 {
        return 0.0;
    }
    let step = (px_count / 1024).max(1);
    let mut transparent = 0usize;
    let mut sampled = 0usize;
    let mut i = 0usize;
    while i < px_count {
        if tex.pixels[i * 4 + 3] < 128 {
            transparent += 1;
        }
        sampled += 1;
        i += step;
    }
    if sampled > 0 && transparent * 20 >= sampled {
        FOLIAGE_ALPHA_CUTOFF
    } else {
        0.0
    }
}

fn sample_tex_alpha(tex: &Texture, uv: [f64; 2]) -> f32 {
    if tex.width == 0 || tex.height == 0 || tex.pixels.len() < 4 {
        return 1.0;
    }
    let u = uv[0] - float::floor(uv[0]);
    let v = uv[1] - float::floor(uv[1]);
    let x = ((u * f64::from(tex.width)) as usize).min(tex.width as usize - 1);
    let y = ((v * f64::from(tex.height)) as usize).min(tex.height as usize - 1);
    let idx = (y * tex.width as usize + x) * 4 + 3;
    f32::from(tex.pixels.get(idx).copied().unwrap_or(255)) / 255.0
}

/// Encodes a 10-cell 3-bit barycentric alpha grid (`N = 4`) into bits `2..32`
/// with [`TRI_ALPHA_MASK_BIT`] set, returning `(mask, any_opaque, any_transparent)`.
pub(super) fn encode_triangle_alpha_mask(
    tex: &Texture,
    uvs: [[f64; 2]; 3],
    cutoff: f32,
) -> (u32, bool, bool) {
    let mut mask = TRI_ALPHA_MASK_BIT;
    let mut any_opaque = false;
    let mut any_transparent = false;
    for iu in 0..4usize {
        for iv in 0..(4 - iu) {
            let u = (iu as f64 + 0.33) / 4.0;
            let v = (iv as f64 + 0.33) / 4.0;
            let w = 1.0 - u - v;
            let uv = [
                uvs[0][0] * w + uvs[1][0] * u + uvs[2][0] * v,
                uvs[0][1] * w + uvs[1][1] * u + uvs[2][1] * v,
            ];
            let a = sample_tex_alpha(tex, uv).clamp(0.0, 1.0);
            let q = ((a * 7.0) + 0.5) as u32 & 7;
            if (q as f32 / 7.0) >= cutoff {
                any_opaque = true;
            } else {
                any_transparent = true;
            }
            let cell = (iu * (9 - iu)) / 2 + iv;
            mask |= q << (2 + cell * 3);
        }
    }
    (mask, any_opaque, any_transparent)
}

/// Evaluates a packed triangle alpha mask at barycentric `(u, v)` against `cutoff`,
/// matching `triangle_alpha_passes` in `site/js/shaders/pathtrace.wgsl`.
pub fn alpha_mask_passes(alpha_mask: u32, cutoff: f32, u: f64, v: f64) -> bool {
    if cutoff <= 0.0 || (alpha_mask & TRI_ALPHA_MASK_BIT) == 0 {
        return true;
    }
    let iu = ((u.max(0.0) * 4.0) as usize).min(3);
    let iv = ((v.max(0.0) * 4.0) as usize).min(3 - iu);
    let cell = (iu * (9 - iu)) / 2 + iv;
    let q = (alpha_mask >> (2 + cell * 3)) & 7;
    (q as f32 / 7.0) >= cutoff
}

struct AlphaSubtriCtx<'a> {
    tex: &'a Texture,
    cutoff: f32,
    material: usize,
}

fn emit_alpha_subtri(
    p: [Vec3; 3],
    n: [Vec3; 3],
    uvs: [[f64; 2]; 3],
    ctx: &AlphaSubtriCtx<'_>,
    depth: u8,
    out: &mut TraceBuilder<'_>,
) {
    let (mask, any_opaque, any_transparent) = encode_triangle_alpha_mask(ctx.tex, uvs, ctx.cutoff);
    if !any_opaque {
        return;
    }
    if !any_transparent || depth == 0 {
        out.push_triangle_with_alpha(p, n, ctx.material, if any_transparent { mask } else { 0 });
        return;
    }
    let mid_p = |a: Vec3, b: Vec3| (a + b) * 0.5;
    let mid_n = |a: Vec3, b: Vec3| (a + b).normalize().unwrap_or(a);
    let mid_uv = |a: [f64; 2], b: [f64; 2]| [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    let p01 = mid_p(p[0], p[1]);
    let p12 = mid_p(p[1], p[2]);
    let p20 = mid_p(p[2], p[0]);
    let n01 = mid_n(n[0], n[1]);
    let n12 = mid_n(n[1], n[2]);
    let n20 = mid_n(n[2], n[0]);
    let u01 = mid_uv(uvs[0], uvs[1]);
    let u12 = mid_uv(uvs[1], uvs[2]);
    let u20 = mid_uv(uvs[2], uvs[0]);
    let next = depth - 1;
    for (sp, sn, suv) in [
        ([p[0], p01, p20], [n[0], n01, n20], [uvs[0], u01, u20]),
        ([p01, p[1], p12], [n01, n[1], n12], [u01, uvs[1], u12]),
        ([p20, p12, p[2]], [n20, n12, n[2]], [u20, u12, uvs[2]]),
        ([p01, p12, p20], [n01, n12, n20], [u01, u12, u20]),
    ] {
        emit_alpha_subtri(sp, sn, suv, ctx, next, out);
    }
}

/// Appends triangles of `mesh` under `transform`, subdividing alpha-tested
/// triangles across cutout boundaries and packing per-triangle barycentric
/// alpha masks for both CPU and WebGPU path tracing.
pub(super) fn append_alpha_tested_triangles(
    mesh: &Mesh,
    transform: &Mat4,
    material: usize,
    alpha_tex: Option<&Texture>,
    alpha_cutoff: f32,
    out: &mut TraceBuilder<'_>,
) {
    let Some(tex) = alpha_tex.filter(|_| alpha_cutoff > 0.0 && mesh.has_surface()) else {
        append_node_triangles(
            mesh,
            transform,
            material,
            out.triangles,
            out.tangents,
            out.boxes,
        );
        out.alpha_masks.resize(out.triangles.len(), 0);
        return;
    };
    let normal_mat = transform
        .inverse()
        .map(|inv| inv.transpose())
        .unwrap_or(*transform);
    let ctx = AlphaSubtriCtx {
        tex,
        cutoff: alpha_cutoff,
        material,
    };
    for tri in mesh.indices.chunks_exact(3) {
        let [i0, i1, i2] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let uvs = [mesh.uv(i0), mesh.uv(i1), mesh.uv(i2)];
        let p = [
            transform.transform_point(mesh.position(i0)),
            transform.transform_point(mesh.position(i1)),
            transform.transform_point(mesh.position(i2)),
        ];
        let xn = |idx: usize| normal_mat.transform_vector(mesh.normal(idx));
        let n = [xn(i0), xn(i1), xn(i2)];
        emit_alpha_subtri(p, n, uvs, &ctx, 2, out);
    }
}

fn quantize_tint(tint: [f32; 4]) -> [u8; 3] {
    [
        (tint[0].clamp(0.0, 2.0) * 16.0) as u8,
        (tint[1].clamp(0.0, 2.0) * 16.0) as u8,
        (tint[2].clamp(0.0, 2.0) * 16.0) as u8,
    ]
}

fn apply_tint(mut mat: Material, tint: [f32; 4]) -> Material {
    mat.color = [
        (mat.color[0] * tint[0]).clamp(0.0, 1.0),
        (mat.color[1] * tint[1]).clamp(0.0, 1.0),
        (mat.color[2] * tint[2]).clamp(0.0, 1.0),
    ];
    mat
}

fn pick_instance_mesh<'a>(scene: &'a Scene, set: &InstanceSet) -> Option<&'a Mesh> {
    if set.transforms.len() > 256 {
        if let Some(last_lod) = set.lods.last() {
            if let Some(m) = scene.meshes.get(last_lod.mesh.0 as usize) {
                if !m.indices.is_empty() {
                    return Some(m);
                }
            }
        }
    }
    scene.meshes.get(set.mesh.0 as usize)
}

fn append_instance_sets(
    scene: &Scene,
    tex_means: &[[f32; 3]],
    exp: f64,
    out: &mut TraceBuilder<'_>,
) {
    for set in &scene.instance_sets {
        if set.transforms.is_empty() || set.material.shading == Shading::Glow {
            continue;
        }
        let base_mat = crate::scene::resolve_textured_material(set.material, tex_means);
        let mesh = pick_instance_mesh(scene, set);
        let use_impostor_quad = !mesh.is_some_and(|m| !m.indices.is_empty());
        let (active_mesh, alpha_tex_id) = if use_impostor_quad {
            let Some(imp) = &set.impostor else {
                continue;
            };
            let Some(qm) = scene.meshes.get(imp.quad_mesh.0 as usize) else {
                continue;
            };
            (qm, Some(imp.atlas))
        } else if let Some(m) = mesh {
            (m, set.material.maps.albedo)
        } else {
            continue;
        };

        let alpha_cutoff = if use_impostor_quad {
            if set.material.alpha_cutoff > 0.0 {
                set.material.alpha_cutoff
            } else {
                FOLIAGE_ALPHA_CUTOFF
            }
        } else if set.material.alpha_cutoff > 0.0 {
            set.material.alpha_cutoff
        } else if set.material.maps.packed_surface {
            0.0
        } else {
            detect_alpha_cutoff(&scene.textures, alpha_tex_id)
        };
        let alpha_tex = alpha_tex_id.and_then(|id| scene.textures.get(id.0 as usize));

        let mut tint_mats: BTreeMap<[u8; 3], usize> = BTreeMap::new();
        for tr in &set.transforms {
            let key = quantize_tint(tr.tint);
            let mat_idx = *tint_mats.entry(key).or_insert_with(|| {
                let tinted = apply_tint(base_mat, tr.tint);
                out.push_material(&tinted, exp, set.casts_shadow, alpha_cutoff)
            });
            let scale = if use_impostor_quad {
                let r = set.impostor.map_or(1.0, |i| i.radius);
                tr.scale * r
            } else {
                tr.scale
            };
            let xform = Mat4::translation(tr.translation)
                * Mat4::rotation(tr.rotation)
                * Mat4::scale(Vec3::new(scale, scale, scale));
            append_alpha_tested_triangles(
                active_mesh,
                &xform,
                mat_idx,
                alpha_tex,
                alpha_cutoff,
                out,
            );
        }
    }
}

fn append_particle_instances(
    scene: &Scene,
    tex_means: &[[f32; 3]],
    exp: f64,
    out: &mut TraceBuilder<'_>,
) {
    for inst in &scene.instances {
        if inst.offsets.is_empty() || inst.material.shading == Shading::Glow {
            continue;
        }
        let Some(mesh) = scene.meshes.get(inst.mesh.0 as usize) else {
            continue;
        };
        let mat = crate::scene::resolve_textured_material(inst.material, tex_means);
        let mat_idx = out.push_material(&mat, exp, false, 0.0);
        let s = inst.scale;
        let scale_mat = Mat4::scale(Vec3::new(s, s, s));
        for &offset in &inst.offsets {
            let xform = Mat4::translation(offset) * scale_mat;
            append_node_triangles(
                mesh,
                &xform,
                mat_idx,
                out.triangles,
                out.tangents,
                out.boxes,
            );
            out.alpha_masks.resize(out.triangles.len(), 0);
        }
    }
}

fn sample_grass_bend(grass: &GrassLayer, x: f64, z: f64) -> (f64, f64) {
    if grass.bend_texels.is_empty() || grass.grid_width == 0 || grass.grid_height == 0 {
        return (0.0, 0.0);
    }
    let u = ((x - grass.origin_xz[0]) / grass.span_xz[0].max(1e-6)).clamp(0.0, 1.0);
    let v = ((z - grass.origin_xz[1]) / grass.span_xz[1].max(1e-6)).clamp(0.0, 1.0);
    let gx = ((u * f64::from(grass.grid_width)) as usize).min(grass.grid_width as usize - 1);
    let gz = ((v * f64::from(grass.grid_height)) as usize).min(grass.grid_height as usize - 1);
    let word = grass
        .bend_texels
        .get(gz * grass.grid_width as usize + gx)
        .copied()
        .unwrap_or(0xFF00_8080);
    let r = (word & 0xFF) as f64;
    let g = ((word >> 8) & 0xFF) as f64;
    let max_b = f64::from(grass.max_bend);
    (((r - 128.0) / 127.0) * max_b, ((g - 128.0) / 127.0) * max_b)
}

fn append_grass_layer(scene: &Scene, tex_means: &[[f32; 3]], exp: f64, out: &mut TraceBuilder<'_>) {
    let Some(grass) = &scene.grass else {
        return;
    };
    if grass.transforms.is_empty() {
        return;
    }
    let Some(mesh) = scene.meshes.get(grass.mesh.0 as usize) else {
        return;
    };
    let base_mat = crate::scene::resolve_textured_material(grass.material, tex_means);
    let mut tint_mats: BTreeMap<[u8; 3], usize> = BTreeMap::new();

    for tr in &grass.transforms {
        let key = quantize_tint(tr.tint);
        let mat_idx = *tint_mats.entry(key).or_insert_with(|| {
            let tinted = apply_tint(base_mat, tr.tint);
            out.push_material(&tinted, exp, false, 0.0)
        });
        let (bx, bz) = sample_grass_bend(grass, tr.translation.x, tr.translation.z);
        let bend_mag2 = bx * bx + bz * bz;
        let droop = (0.42 * bend_mag2).min(0.55);
        let q = tr.rotation.normalize();
        let h = tr.scale;

        let xform_p = |idx: usize| -> (Vec3, Vec3, f64) {
            let local_p = mesh.position(idx);
            let t = local_p.y.clamp(0.0, 1.0);
            let t2h = t * t * h;
            let p = tr.translation
                + q.rotate(local_p * h)
                + Vec3::new(bx * t2h, -droop * t2h, bz * t2h);
            let n0 = q.rotate(mesh.normal(idx));
            (p, n0, t)
        };

        for tri in mesh.indices.chunks_exact(3) {
            let (p0, mut n0, t0) = xform_p(tri[0] as usize);
            let (p1, mut n1, t1) = xform_p(tri[1] as usize);
            let (p2, mut n2, t2) = xform_p(tri[2] as usize);
            let face_n = (p1 - p0).cross(p2 - p0).normalize().unwrap_or(Vec3::Y);
            // Align vertex normal to each triangle's geometric side before
            // blending upward sky tilt so double-sided tufts never flip to -Y.
            let blend_n = |nv: &mut Vec3, t: f64| {
                if nv.dot(face_n) < 0.0 {
                    *nv = -*nv;
                }
                (*nv * 0.42 + Vec3::Y * 0.58 + Vec3::new(-bx * 0.65 * t, 0.0, -bz * 0.65 * t))
                    .normalize()
                    .unwrap_or(Vec3::Y)
            };
            let ns = [
                blend_n(&mut n0, t0),
                blend_n(&mut n1, t1),
                blend_n(&mut n2, t2),
            ];
            out.push_triangle([p0, p1, p2], ns, mat_idx);
        }
    }
}

/// Flattens every outdoor and instanced layer on `scene` into `out` after
/// regular `scene.nodes` have been emitted.
pub(super) fn append_outdoor_geometry(
    scene: &Scene,
    tex_means: &[[f32; 3]],
    exp: f64,
    out: &mut TraceBuilder<'_>,
) {
    append_instance_sets(scene, tex_means, exp, out);
    append_particle_instances(scene, tex_means, exp, out);
    append_grass_layer(scene, tex_means, exp, out);
    append_terrain_clipmap(scene, tex_means, exp, out);
    append_ocean_layer(scene, tex_means, exp, out);
}
