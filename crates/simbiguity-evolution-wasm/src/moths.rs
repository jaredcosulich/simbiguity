//! Sculpted 3D peppered moth (*Biston betularia*) mesh (both instanced and
//! 3-bone GPU-skinned), resting slot layout flush on tree bark, morph tinting,
//! and predation wing-flutter cues.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_evolution::{predation_survival, MothMorph, PredatorModel};
use simbiguity_math::float::{cos, sin};
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_plants::{BranchSegment, SpeciesKind};
use simbiguity_render::{pack_skin_buffer, BonePalette, InstanceTransform, Mesh, SkinVertex};

use crate::woodland::TrunkPlacement;

/// Number of instanced moths resting across the woodland trunks.
pub const MOTH_COUNT: usize = 400;

/// One moth resting slot anchored on a tree trunk's bark surface.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MothSlot {
    /// World-space attachment point flush on the bark surface.
    pub position: Vec3,
    /// Outward surface normal pointing away from the trunk axis.
    pub normal: Vec3,
    /// Base orientation aligning the moth wings flat against the bark.
    pub rotation: Quat,
    /// Slight size variation (`0.84..1.18`).
    pub scale: f64,
    /// Deme or line group index associated with this trunk.
    pub group: usize,
    /// Deterministic uniform threshold in `[0, 1)` used to map allele/morph
    /// frequency cleanly onto this slot without flickering.
    pub morph_key: f64,
    /// Deterministic predation key in `[0, 1)` for eaten wing-flutter cues.
    pub eat_key: f64,
}

/// Compact static vertex table for the dorsal thorax, tapered abdomen, head, and antennae.
const BODY_VERTS: [([f32; 3], [f32; 2]); 14] = [
    ([0.0, 0.048, 0.011], [0.50, 0.88]),     // 0: head
    ([0.0, 0.022, 0.021], [0.50, 0.70]),     // 1: thorax crest
    ([-0.014, 0.016, 0.012], [0.44, 0.66]),  // 2: thorax L
    ([0.014, 0.016, 0.012], [0.56, 0.66]),   // 3: thorax R
    ([0.0, -0.010, 0.016], [0.50, 0.45]),    // 4: waist crest
    ([-0.010, -0.012, 0.008], [0.46, 0.44]), // 5: waist L
    ([0.010, -0.012, 0.008], [0.54, 0.44]),  // 6: waist R
    ([0.0, -0.056, 0.004], [0.50, 0.10]),    // 7: abdomen tip
    ([-0.004, 0.044, 0.010], [0.50, 0.90]),  // 8: L antenna base
    ([-0.016, 0.068, 0.008], [0.50, 0.96]),  // 9: L antenna tip
    ([-0.022, 0.063, 0.007], [0.50, 0.95]),  // 10: L antenna barb
    ([0.004, 0.044, 0.010], [0.50, 0.90]),   // 11: R antenna base
    ([0.016, 0.068, 0.008], [0.50, 0.96]),   // 12: R antenna tip
    ([0.022, 0.063, 0.007], [0.50, 0.95]),   // 13: R antenna barb
];

const BODY_TRIS: [u32; 36] = [
    0, 2, 1, 0, 1, 3, 1, 2, 5, 1, 5, 4, 1, 4, 6, 1, 6, 3, 4, 5, 7, 4, 7, 6, 8, 10, 9, 8, 9, 10, 11,
    12, 13, 11, 13, 12,
];

/// Compact half-wing profile (`+x` mirrored by `side = ±1`): `(x, y, z, du, v, wing_weight)`.
const WING_HALF: [([f32; 3], [f32; 2], f32); 11] = [
    ([0.012, 0.028, 0.013], [0.06, 0.78], 0.35),  // 0: r_fore
    ([0.011, 0.002, 0.012], [0.05, 0.56], 0.35),  // 1: r_mid
    ([0.008, -0.032, 0.007], [0.04, 0.28], 0.35), // 2: r_hind
    ([0.056, 0.038, 0.009], [0.28, 0.86], 0.85),  // 3: m_costa
    ([0.048, 0.004, 0.008], [0.24, 0.55], 0.85),  // 4: m_center
    ([0.036, -0.036, 0.005], [0.18, 0.22], 0.85), // 5: m_hind
    ([0.106, 0.032, 0.002], [0.49, 0.84], 1.00),  // 6: o_apex
    ([0.092, 0.004, 0.002], [0.44, 0.56], 1.00),  // 7: o_upper
    ([0.070, -0.018, 0.002], [0.34, 0.38], 1.00), // 8: o_notch
    ([0.058, -0.048, 0.001], [0.28, 0.14], 1.00), // 9: o_hind
    ([0.024, -0.054, 0.002], [0.12, 0.10], 0.85), // 10: o_inner
];

const WING_TRIS: [(u32, u32, u32); 11] = [
    (0, 3, 4),
    (0, 4, 1),
    (3, 6, 7),
    (3, 7, 4),
    (4, 7, 8),
    (1, 4, 5),
    (1, 5, 2),
    (4, 8, 9),
    (4, 9, 5),
    (5, 9, 10),
    (2, 5, 10),
];

/// Builds a detailed 3D peppered moth (*Biston betularia*) mesh together with
/// its 3-bone GPU skinning weights (`0 = thorax/abdomen/head`, `1 = left wing`,
/// `2 = right wing`) and full UV + tangent attributes.
#[inline(never)]
pub(crate) fn build_skinned_moth_mesh() -> (Mesh, Vec<f32>) {
    let mut pos: Vec<[f32; 3]> = Vec::with_capacity(36);
    let mut uvs: Vec<[f32; 2]> = Vec::with_capacity(36);
    let mut skins: Vec<SkinVertex> = Vec::with_capacity(36);
    let mut indices: Vec<u32> = Vec::with_capacity(102);

    for &(p, uv) in &BODY_VERTS {
        pos.push(p);
        uvs.push(uv);
        skins.push(SkinVertex::rigid(0));
    }
    indices.extend_from_slice(&BODY_TRIS);

    for &(side, bone) in &[(-1.0f32, 1u16), (1.0f32, 2u16)] {
        let base = pos.len() as u32;
        for &(p, uv, w) in &WING_HALF {
            pos.push([side * p[0], p[1], p[2]]);
            uvs.push([0.5 + side * uv[0], uv[1]]);
            skins.push(SkinVertex::blend2(0, bone, w));
        }
        for &(a, b, c) in &WING_TRIS {
            if side > 0.0 {
                indices.extend_from_slice(&[base + a, base + c, base + b]);
            } else {
                indices.extend_from_slice(&[base + a, base + b, base + c]);
            }
        }
    }

    let n = pos.len();
    let mut normals = vec![[0.0f32; 3]; n];
    for tri in indices.chunks_exact(3) {
        let (a, b, c) = (
            pos[tri[0] as usize],
            pos[tri[1] as usize],
            pos[tri[2] as usize],
        );
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let fn_v = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        for &idx in tri {
            let dst = &mut normals[idx as usize];
            dst[0] += fn_v[0];
            dst[1] += fn_v[1];
            dst[2] += fn_v[2];
        }
    }

    let mut vertices = Vec::with_capacity(n * 6);
    let mut surface = Vec::with_capacity(n * 6);
    for i in 0..n {
        let nm = normals[i];
        let len = (nm[0] * nm[0] + nm[1] * nm[1] + nm[2] * nm[2]).sqrt();
        let (nx, ny, nz) = if len > 1e-6 {
            (nm[0] / len, nm[1] / len, nm[2] / len)
        } else {
            (0.0, 0.0, 1.0)
        };
        vertices.extend_from_slice(&[pos[i][0], pos[i][1], pos[i][2], nx, ny, nz]);
        surface.extend_from_slice(&[uvs[i][0], uvs[i][1], 1.0, 0.0, 0.0, 1.0]);
    }

    (
        Mesh {
            vertices,
            indices,
            surface,
        },
        pack_skin_buffer(&skins),
    )
}

/// Builds the instanced sculpted 3D peppered moth mesh lying in the XY plane
/// facing `+Z` (outward from the bark).
pub(crate) fn build_moth_mesh() -> Mesh {
    build_skinned_moth_mesh().0
}

/// Computes a 3-bone GPU skinning [`BonePalette`] (`0 = body`, `1 = left wing`,
/// `2 = right wing`) rotating the wings symmetrically by `flap_rad` around the
/// dorsal hinge (`±x = 0.011`).
#[inline(never)]
pub(crate) fn moth_wing_palette(flap_rad: f64) -> BonePalette {
    let hinge_l = Vec3::new(-0.011, 0.0, 0.011);
    let hinge_r = Vec3::new(0.011, 0.0, 0.011);
    let left = Mat4::translation(hinge_l)
        * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, flap_rad))
        * Mat4::translation(-hinge_l);
    let right = Mat4::translation(hinge_r)
        * Mat4::rotation(Quat::from_axis_angle(Vec3::Y, -flap_rad))
        * Mat4::translation(-hinge_r);
    BonePalette::from_mat4s(&[Mat4::IDENTITY, left, right])
}

/// Generates [`MOTH_COUNT`] deterministic moth slots resting flush on the
/// front-facing bark of the placed trees.
pub(crate) fn generate_moth_slots(
    placements: &[TrunkPlacement],
    birch_segs: &[BranchSegment],
    oak_segs: &[BranchSegment],
    seed: u64,
) -> Vec<MothSlot> {
    let mut rng = Rng::new(seed);
    let mut slots = Vec::with_capacity(MOTH_COUNT);
    if placements.is_empty() {
        return slots;
    }

    for i in 0..MOTH_COUNT {
        let p_idx = if placements.len() == 8 && i < 280 {
            i % 4
        } else {
            i % placements.len()
        };
        let tr = placements[p_idx];
        let segs = if tr.species == SpeciesKind::Birch {
            birch_segs
        } else {
            oak_segs
        };
        let seg = segs[rng.range_u32(0, segs.len().max(1) as u32) as usize % segs.len()];
        let frac = rng.range(0.05, 0.95);
        let local_center = seg.start + (seg.end - seg.start) * frac;

        // Place on the camera-facing arc (-1.15..+1.15 rad around +Z) so every
        // foreground moth sits clearly on the visible face of the trunk.
        let theta = rng.range(-1.15, 1.15);
        let nx = sin(theta);
        let nz = cos(theta);
        let normal = Vec3::new(nx, 0.0, nz);

        let rot_y = Quat::from_axis_angle(Vec3::Y, tr.yaw);
        let world_center = tr.position + rot_y.rotate(local_center * tr.scale);
        let world_r = seg.radius * tr.scale + 0.005;
        let position = world_center + normal * world_r;

        let yaw_align = Quat::from_axis_angle(Vec3::Y, theta);
        let roll = Quat::from_axis_angle(Vec3::Z, rng.range(-0.45, 0.45));
        let rotation = yaw_align * roll;

        slots.push(MothSlot {
            position,
            normal,
            rotation,
            scale: rng.range(0.84, 1.18),
            group: tr.group,
            morph_key: rng.next_f64(),
            eat_key: rng.next_f64(),
        });
    }

    slots
}

/// Linear RGB tint for a resting peppered moth morph.
pub(crate) fn morph_tint(morph: MothMorph) -> [f32; 4] {
    match morph {
        MothMorph::Typica => [0.84, 0.82, 0.76, 1.0],
        MothMorph::Insularia => [0.38, 0.37, 0.34, 1.0],
        MothMorph::Carbonaria => [0.055, 0.055, 0.064, 1.0],
    }
}

/// Builds per-instance transforms for living moths resting on bark AND lifted
/// wing-flutter markers showing conspicuous moths recently eaten by birds.
pub(crate) fn build_moth_instances(
    slots: &[MothSlot],
    group_allele_p: &dyn Fn(usize) -> f64,
    group_bark_l: &dyn Fn(usize) -> f64,
    dominance: f64,
    predator: PredatorModel,
    generation: u64,
) -> (Vec<InstanceTransform>, Vec<InstanceTransform>) {
    let mut resting = Vec::with_capacity(slots.len());
    let mut eaten = Vec::new();
    let phase = (generation as f64) * 0.618_033_988_7;

    for slot in slots {
        let p = group_allele_p(slot.group).clamp(0.0, 1.0);
        let q = 1.0 - p;
        let p_cc = p * p;
        let p_het = 2.0 * p * q;

        let morph = if slot.morph_key < p_cc {
            MothMorph::Carbonaria
        } else if slot.morph_key < p_cc + p_het {
            if dominance >= 0.72 {
                MothMorph::Carbonaria
            } else if dominance <= 0.28 {
                MothMorph::Typica
            } else {
                MothMorph::Insularia
            }
        } else {
            MothMorph::Typica
        };

        let bark_l = group_bark_l(slot.group);
        let surv = predation_survival(bark_l, morph, predator);
        let mortality = (1.0 - surv).clamp(0.0, 1.0);

        let k = (slot.eat_key + phase) % 1.0;
        let is_eaten_flash = mortality > 0.06 && k < (mortality * 0.32);

        if is_eaten_flash {
            let tilt = Quat::from_axis_angle(Vec3::X, 0.55) * Quat::from_axis_angle(Vec3::Z, 0.65);
            let tint = match morph {
                MothMorph::Typica => [1.0, 0.85, 0.48, 1.0],
                MothMorph::Insularia => [0.92, 0.68, 0.38, 1.0],
                MothMorph::Carbonaria => [0.85, 0.42, 0.26, 1.0],
            };
            eaten.push(InstanceTransform {
                translation: slot.position + slot.normal * 0.16 + Vec3::new(0.0, 0.05, 0.0),
                rotation: slot.rotation * tilt,
                scale: slot.scale * 1.25,
                tint,
            });
        } else {
            resting.push(InstanceTransform {
                translation: slot.position,
                rotation: slot.rotation,
                scale: slot.scale,
                tint: morph_tint(morph),
            });
        }
    }

    (resting, eaten)
}
