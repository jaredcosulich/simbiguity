//! Outdoor instanced impostor and distance-thinned grass draw-command encoding
//! extracted from [`crate::frame`].

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::commands::{CommandBuffer, Cull, Uniform, INSTANCE_TRANSFORM_STRIDE};
use crate::cull::{Frustum, Plane, CULL_EPSILON};
use crate::scene::{GrassLayer, Impostor, Material, NO_TEXTURE};

/// Emits material/foliage/impostor uniforms and the instanced quad draw for `imp`.
#[inline(never)]
pub(crate) fn encode_impostor_draw(
    out: &mut CommandBuffer,
    material: &Material,
    imp: &Impostor,
    quad_count: u32,
    instances: &[[f32; INSTANCE_TRANSFORM_STRIDE]],
) {
    out.push_vec4(
        Uniform::Color,
        [material.color[0], material.color[1], material.color[2], 1.0],
    );
    out.push_vec4(
        Uniform::Surface,
        [
            material.roughness,
            material.metallic,
            material.transmission,
            material.ior,
        ],
    );
    out.push_vec4(
        Uniform::Sheen,
        [
            material.sheen_color[0],
            material.sheen_color[1],
            material.sheen_color[2],
            material.sheen_roughness,
        ],
    );
    out.push_f32(Uniform::TransmissionDiffuse, material.transmission_diffuse);
    let foliage_glow = if material.transmission_diffuse > 0.0 {
        0.85
    } else {
        0.0
    };
    out.push_vec4(
        Uniform::Foliage,
        [
            if material.alpha_cutoff > 0.0 {
                material.alpha_cutoff
            } else {
                0.45
            },
            foliage_glow,
            1.0,
            0.0,
        ],
    );
    out.push_vec4(
        Uniform::Impostor,
        [
            imp.grid as f32,
            imp.radius as f32,
            if imp.normal_depth_atlas.is_some() {
                1.0
            } else {
                0.0
            },
            imp.center_y_offset as f32,
        ],
    );
    out.push_op3(
        14,
        imp.atlas.0,
        NO_TEXTURE,
        imp.normal_depth_atlas.map_or(NO_TEXTURE, |t| t.0),
    );
    out.push_op1(25, Cull::Off as u32);
    out.push_op1(7, imp.quad_mesh.0);
    out.push_draw_instanced_transforms(quad_count, instances);
    out.push_op1(25, Cull::Back as u32);
}

/// Frustum-culls and distance-thins `grass.transforms` into `packed`, returning
/// `(thin_active, thin_end)`.
///
/// Surviving instances inside the thinning band `[thin_start, thin_end]` carry
/// a width multiplier `1 / keep` (clamped to `<= 3.0`) in packed tint alpha
/// (`row[11]`), keeping ground cover approximately constant while instance
/// count drops with distance. Instances inside the near field carry alpha `1.0`.
#[cfg(test)]
#[inline(never)]
pub(crate) fn pack_grass_instances(
    grass: &GrassLayer,
    frustum: &Frustum,
    world_eye: Vec3,
    origin: Vec3,
    packed: &mut Vec<[f32; INSTANCE_TRANSFORM_STRIDE]>,
) -> (bool, f64) {
    pack_grass_instances_multi(
        grass,
        core::slice::from_ref(frustum),
        world_eye,
        origin,
        packed,
    )
}

/// Tests whether the axis-aligned cube `[center - r, center + r]` lies on the
/// kept side of `plane`, bit-identical to `Plane::keeps_aabb` without building an `Aabb`.
#[inline(always)]
fn plane_keeps_cube(p: &Plane, c: Vec3, r: f64) -> bool {
    let n = p.normal;
    let px = if n.x >= 0.0 { c.x + r } else { c.x - r };
    let py = if n.y >= 0.0 { c.y + r } else { c.y - r };
    let pz = if n.z >= 0.0 { c.z + r } else { c.z - r };
    (n.x * px + n.y * py + n.z * pz) + p.d >= -CULL_EPSILON
}

/// Tests whether the cube `[center - r, center + r]` intersects any frustum in `frustums`.
#[inline(always)]
fn frustums_keep_cube(frustums: &[Frustum], center: Vec3, r: f64) -> bool {
    frustums
        .iter()
        .any(|f| f.planes.iter().all(|p| plane_keeps_cube(p, center, r)))
}

/// Evaluates distance-band thinning for grass instance `idx`, returning `Some(width_scale)`
/// for kept tufts or `None` when thinned/beyond `thin_end`.
#[inline(always)]
fn grass_thin_width_scale(
    idx: usize,
    pos: Vec3,
    world_eye: Vec3,
    thin_start: f64,
    thin_start_sq: f64,
    thin_end_sq: f64,
    inv_thin_band: f64,
) -> Option<f32> {
    let delta = pos - world_eye;
    let dist_sq = delta.dot(delta);
    if dist_sq > thin_end_sq {
        return None;
    }
    if dist_sq <= thin_start_sq {
        return Some(1.0_f32);
    }
    let d = simbiguity_math::float::sqrt(dist_sq);
    let frac = simbiguity_math::float::clamp_f64((d - thin_start) * inv_thin_band, 0.0, 1.0);
    // Keep drops smoothly from 1.0 to 1/3 so 1/keep <= 3.0 stays exact.
    let keep = 1.0 - (2.0 / 3.0) * frac;
    let hash = f64::from((idx as u32).wrapping_mul(2_654_435_761) >> 16) / 65_536.0;
    if hash > keep {
        return None;
    }
    Some((1.0 / keep).min(3.0) as f32)
}

#[inline(never)]
pub(crate) fn pack_grass_instances_multi(
    grass: &GrassLayer,
    frustums: &[Frustum],
    world_eye: Vec3,
    origin: Vec3,
    packed: &mut Vec<[f32; INSTANCE_TRANSFORM_STRIDE]>,
) -> (bool, f64) {
    packed.clear();
    let max_span = grass.span_xz[0].max(grass.span_xz[1]);
    let thin_active = grass.transforms.len() > 2500 || max_span > 45.0;
    let thin_start = if grass.thin_start > 0.0 {
        grass.thin_start
    } else {
        crate::meadow::DEFAULT_GRASS_THIN_START
    };
    let thin_end = (thin_start + 82.0).max(110.0);
    let thin_start_sq = thin_start * thin_start;
    let thin_end_sq = thin_end * thin_end;
    let inv_thin_band = 1.0 / (thin_end - thin_start);

    for (idx, t) in grass.transforms.iter().enumerate() {
        let r = (t.scale.max(0.25) * 1.4).max(0.5);
        if !frustums_keep_cube(frustums, t.translation, r) {
            continue;
        }
        let width_scale = if thin_active {
            match grass_thin_width_scale(
                idx,
                t.translation,
                world_eye,
                thin_start,
                thin_start_sq,
                thin_end_sq,
                inv_thin_band,
            ) {
                Some(w) => w,
                None => continue,
            }
        } else {
            1.0_f32
        };
        let mut row = t.pack(origin);
        row[11] = width_scale;
        packed.push(row);
    }
    (thin_active, thin_end)
}

/// Emits grass bounds, thinning parameters, mesh bind, and instanced draw commands.
#[inline(never)]
pub(crate) fn encode_grass_draw(
    out: &mut CommandBuffer,
    grass: &GrassLayer,
    origin: Vec3,
    thin_active: bool,
    thin_end: f64,
    index_count: u32,
    packed: &[[f32; INSTANCE_TRANSFORM_STRIDE]],
) {
    let rel_min_x = (grass.origin_xz[0] - origin.x) as f32;
    let rel_min_z = (grass.origin_xz[1] - origin.z) as f32;
    let inv_sx = (1.0 / grass.span_xz[0].max(1e-4)) as f32;
    let inv_sz = (1.0 / grass.span_xz[1].max(1e-4)) as f32;
    out.push_vec4(Uniform::GrassBounds, [rel_min_x, rel_min_z, inv_sx, inv_sz]);
    let grass_params = if thin_active {
        [
            grass.max_bend,
            (thin_end - 15.0) as f32,
            thin_end as f32,
            0.0,
        ]
    } else {
        [grass.max_bend, 0.0, 0.0, 0.0]
    };
    out.push_vec4(Uniform::GrassParams, grass_params);
    out.push_op1(25, Cull::Off as u32);
    out.push_op1(7, grass.mesh.0);
    out.push_draw_instanced_transforms(index_count, packed);
    out.push_op1(25, Cull::Back as u32);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::OrbitCamera;
    use crate::commands::Command;
    use crate::scene::{InstanceTransform, Maps, MeshId, TextureId};
    use alloc::vec;
    use simbiguity_math::Quat;

    /// Verifies octahedral impostor draw encoding emits foliage glow, normal+depth
    /// atlas binding, and two-sided culling commands.
    #[test]
    fn encode_impostor_draw_emits_foliage_and_normal_depth_uniforms() {
        let mut out = CommandBuffer::new();
        let mat = Material::textured(Maps::NONE, 0.6, 0.0)
            .with_alpha_cutoff(0.45)
            .with_transmission_diffuse(0.5);
        let imp = Impostor {
            atlas: TextureId(3),
            normal_depth_atlas: Some(TextureId(4)),
            quad_mesh: MeshId(9),
            grid: 6,
            radius: 0.7,
            center_y_offset: 0.5,
            below_pixels: 12.0,
        };
        let inst = InstanceTransform {
            translation: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::IDENTITY,
            scale: 4.0,
            tint: [1.0; 4],
        }
        .pack(Vec3::ZERO);

        encode_impostor_draw(&mut out, &mat, &imp, 6, &[inst]);
        let cmds = CommandBuffer::decode(out.words()).unwrap();
        assert!(cmds.iter().any(|c| matches!(
            c,
            Command::SetUniformVec4(Uniform::Foliage, v) if v[0] > 0.4 && v[1] > 0.5
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            Command::SetUniformVec4(Uniform::Impostor, v) if (v[0] - 6.0).abs() < 1e-4 && (v[2] - 1.0).abs() < 1e-4 && (v[3] - 0.5).abs() < 1e-4
        )));
        assert!(cmds
            .iter()
            .any(|c| matches!(c, Command::BindTextures([3, _, 4]))));
        assert!(cmds
            .iter()
            .any(|c| matches!(c, Command::DrawInstancedTransforms { count: 6, .. })));
    }

    /// Verifies grass instance packing thins distant tufts on wide spans and
    /// emits valid GrassBounds/GrassParams uniform commands.
    #[test]
    fn grass_pack_and_draw_thin_distant_tufts_and_emit_bounds() {
        let mut transforms = Vec::new();
        for i in 0..200 {
            let z = -(i as f64) * 0.6;
            transforms.push(InstanceTransform {
                translation: Vec3::new(0.0, 0.0, z),
                rotation: Quat::IDENTITY,
                scale: 0.8,
                tint: [0.3, 0.6, 0.2, 1.0],
            });
        }
        let grass = GrassLayer {
            mesh: MeshId(1),
            material: Material::lit([0.2, 0.5, 0.1]),
            origin_xz: [-10.0, -130.0],
            span_xz: [60.0, 140.0],
            max_bend: 0.72,
            thin_start: 28.0,
            grid_width: 2,
            grid_height: 2,
            bend_texels: vec![0xFF00_8080; 4],
            transforms,
        };
        let cam = OrbitCamera {
            target: Vec3::new(0.0, 1.0, -20.0),
            yaw: 0.0,
            pitch: 0.15,
            distance: 20.0,
            fov_y: 50f64.to_radians(),
            near: 0.2,
            far: 200.0,
            ..OrbitCamera::default()
        };
        let vp = cam.projection(1.6) * cam.view();
        let frustum = Frustum::from_view_projection(&vp);
        let mut packed = Vec::new();
        let (thin_active, thin_end) =
            pack_grass_instances(&grass, &frustum, cam.eye(), Vec3::ZERO, &mut packed);
        assert!(thin_active);
        assert!(packed.len() < grass.transforms.len() && !packed.is_empty());

        let mut out = CommandBuffer::new();
        encode_grass_draw(
            &mut out,
            &grass,
            Vec3::ZERO,
            thin_active,
            thin_end,
            15,
            &packed,
        );
        let cmds = CommandBuffer::decode(out.words()).unwrap();
        assert!(cmds
            .iter()
            .any(|c| matches!(c, Command::SetUniformVec4(Uniform::GrassBounds, _))));
        assert!(cmds.iter().any(|c| matches!(
            c,
            Command::SetUniformVec4(Uniform::GrassParams, v) if v[0] > 0.5 && v[2] > 50.0
        )));
    }

    /// Verifies `frustums_keep_cube` matches `Frustum::intersects_aabb` across
    /// interior, edge, and exterior points and handles empty and multi-frustum slices.
    #[test]
    fn fast_frustum_matches_aabb_culling_and_handles_multi_frustums() {
        use crate::pick::Aabb;
        let cam = OrbitCamera {
            target: Vec3::new(0.0, 1.0, 0.0),
            yaw: 0.35,
            pitch: 0.2,
            distance: 10.0,
            fov_y: 45f64.to_radians(),
            near: 0.1,
            far: 80.0,
            ..OrbitCamera::default()
        };
        let vp = cam.projection(16.0 / 9.0) * cam.view();
        let frustum = Frustum::from_view_projection(&vp);
        assert!(!frustums_keep_cube(&[], Vec3::ZERO, 0.75));
        let single = core::slice::from_ref(&frustum);
        let multi = [frustum.clone(), frustum.clone()];

        for ix in -15..=15 {
            for iz in -15..=15 {
                let c = Vec3::new(f64::from(ix) * 3.0, 0.5, f64::from(iz) * 3.0);
                let r = 0.75;
                let ext = Vec3::new(r, r, r);
                let aabb = Aabb {
                    min: c - ext,
                    max: c + ext,
                };
                let want = frustum.intersects_aabb(&aabb);
                assert_eq!(
                    frustums_keep_cube(single, c, r),
                    want,
                    "single frustum diverged at {c:?}"
                );
                assert_eq!(
                    frustums_keep_cube(&multi, c, r),
                    want,
                    "multi frustum diverged at {c:?}"
                );
            }
        }
    }

    /// Verifies `grass_thin_width_scale` returns 1.0 inside near field, `None` beyond
    /// `thin_end`, and width compensation in `[1.0, 3.0]` inside the thinning band.
    #[test]
    fn grass_thin_width_scale_covers_near_band_and_far_zones() {
        let eye = Vec3::ZERO;
        let thin_start = 30.0;
        let thin_end = 112.0;
        let inv_band = 1.0 / (thin_end - thin_start);
        assert_eq!(
            grass_thin_width_scale(
                0,
                Vec3::new(10.0, 0.0, 0.0),
                eye,
                thin_start,
                thin_start * thin_start,
                thin_end * thin_end,
                inv_band
            ),
            Some(1.0)
        );
        assert_eq!(
            grass_thin_width_scale(
                0,
                Vec3::new(120.0, 0.0, 0.0),
                eye,
                thin_start,
                thin_start * thin_start,
                thin_end * thin_end,
                inv_band
            ),
            None
        );
        let mut kept = 0usize;
        let mut dropped = 0usize;
        for idx in 0..200 {
            match grass_thin_width_scale(
                idx,
                Vec3::new(90.0, 0.0, 0.0),
                eye,
                thin_start,
                thin_start * thin_start,
                thin_end * thin_end,
                inv_band,
            ) {
                Some(w) => {
                    assert!((1.0..=3.0).contains(&w));
                    kept += 1;
                }
                None => dropped += 1,
            }
        }
        assert!(kept > 0 && dropped > 0);
    }
}
