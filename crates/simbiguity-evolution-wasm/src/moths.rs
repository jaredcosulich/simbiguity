//! Instanced peppered moth (*Biston betularia*) mesh, resting slot layout on
//! tree bark, morph tinting, and predation wing-flutter cues.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_evolution::{predation_survival, MothMorph, PredatorModel};
use simbiguity_math::float::{cos, sin};
use simbiguity_math::{Quat, Vec3};
use simbiguity_plants::{BranchSegment, SpeciesKind};
use simbiguity_render::{InstanceTransform, Mesh};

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

/// Builds a swept-wing peppered moth (*Biston betularia*) mesh lying in the
/// XY plane facing `+Z` (outward from the bark), ~`0.22 m` wingspan so resting
/// light/dark moths and eaten-flutter cues read clearly on the tree trunks.
pub(crate) fn build_moth_mesh() -> Mesh {
    let pts: [[f32; 3]; 7] = [
        [0.0, 0.044, 0.008],     // 0: head
        [0.0, -0.048, 0.006],    // 1: abdomen tip
        [-0.088, 0.020, 0.004],  // 2: left forewing outer tip
        [-0.054, -0.042, 0.003], // 3: left hindwing tip
        [0.088, 0.020, 0.004],   // 4: right forewing outer tip
        [0.054, -0.042, 0.003],  // 5: right hindwing tip
        [0.0, 0.003, 0.016],     // 6: dorsal thorax crest
    ];
    let norms: [[f32; 3]; 7] = [
        [0.0, 0.14, 0.99],
        [0.0, -0.14, 0.99],
        [-0.16, 0.08, 0.98],
        [-0.14, -0.12, 0.98],
        [0.16, 0.08, 0.98],
        [0.14, -0.12, 0.98],
        [0.0, 0.0, 1.0],
    ];
    let mut vertices = Vec::with_capacity(pts.len() * 6);
    for (p, n) in pts.iter().zip(norms.iter()) {
        vertices.extend_from_slice(&[p[0], p[1], p[2], n[0], n[1], n[2]]);
    }
    let indices = vec![0, 2, 6, 6, 2, 3, 6, 3, 1, 0, 6, 4, 6, 5, 4, 6, 1, 5];
    Mesh {
        vertices,
        indices,
        surface: Vec::new(),
    }
}

/// Generates [`MOTH_COUNT`] deterministic moth slots resting on the front-facing
/// bark of the placed trees.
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
        let world_r = seg.radius * tr.scale + 0.018;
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
        MothMorph::Typica => [0.80, 0.78, 0.72, 1.0],
        MothMorph::Insularia => [0.34, 0.33, 0.30, 1.0],
        MothMorph::Carbonaria => [0.045, 0.045, 0.052, 1.0],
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
