//! Procedurally sculpted GPU-skinned quadruped mesh builder (horse, dog, cat)
//! decomposed into spine/neck/head, ears/mane/tail, and smoothly blended legs.

use std::vec;
use std::vec::Vec;

use simbiguity_locomotion::{BodyPlan, Species};
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{BonePaletteId, Scene, SkinVertex};

use crate::body_meshes::{AnimalRig, SpeciesMaterials};
use crate::skin_builder::{LoftRing, SkinnedMeshBuilder};

struct QuadrupedLegMeta {
    foot_sole_bind_points: [Vec3; 4],
    foot_bone_indices: [usize; 4],
    leg_upper_bones: [usize; 4],
    leg_lower_bones: [usize; 4],
}

/// Lofts a sculpted equine/canine/feline hoof or paw whose sole sits at `y = foot_pos.y`.
fn add_quadruped_foot(
    b: &mut SkinnedMeshBuilder,
    species: Species,
    foot_pos: Vec3,
    l0: f64,
    bone: u16,
) {
    let skin = SkinVertex::rigid(bone);
    let (h, rx_sole, rz_sole, rx_top, rz_top, fwd_shift) = match species {
        Species::Horse => (0.095, 0.068, 0.060, 0.052, 0.048, 0.014),
        Species::Dog => (0.046, 0.048, 0.036, 0.030, 0.026, 0.016),
        Species::Cat => {
            let s = l0 / 0.45;
            (
                0.038 * s,
                0.040 * s,
                0.030 * s,
                0.024 * s,
                0.020 * s,
                0.012 * s,
            )
        }
        Species::Human => (0.085, 0.11, 0.05, 0.07, 0.045, 0.04),
    };
    let rings = [
        LoftRing {
            center: foot_pos + Vec3::new(fwd_shift, 0.0, 0.0),
            rx: rz_sole * 0.94,
            ry_top: rx_sole * 0.94,
            ry_bot: rx_sole * 0.94,
            skin,
        },
        LoftRing {
            center: foot_pos + Vec3::new(fwd_shift * 0.85, 0.25 * h, 0.0),
            rx: rz_sole,
            ry_top: rx_sole,
            ry_bot: rx_sole,
            skin,
        },
        LoftRing {
            center: foot_pos + Vec3::new(fwd_shift * 0.35, 0.72 * h, 0.0),
            rx: rz_top * 1.05,
            ry_top: rx_top * 1.05,
            ry_bot: rx_top * 1.05,
            skin,
        },
        LoftRing {
            center: foot_pos + Vec3::new(0.0, h, 0.0),
            rx: rz_top,
            ry_top: rx_top,
            ry_bot: rx_top,
            skin,
        },
    ];
    b.add_loft(&rings, 12, Vec3::X, 4.0);
}

/// Lofts the continuous rump -> barrel -> withers -> arched neck -> head -> muzzle spine.
fn add_quadruped_spine(coat: &mut SkinnedMeshBuilder, plan: &BodyPlan) -> Vec3 {
    let l0 = plan.leg_length_m;
    let half_t = 0.5 * plan.torso_length_m;
    let is_horse = plan.species == Species::Horse;
    let is_cat = plan.species == Species::Cat;

    let neck_top = if is_horse {
        Vec3::new(half_t + 0.42 * l0, 0.62 * l0, 0.0)
    } else {
        Vec3::new(half_t + 0.30 * l0, 0.42 * l0, 0.0)
    };
    let muzzle_tip = if is_horse {
        Vec3::new(half_t + 0.70 * l0, 0.38 * l0, 0.0)
    } else if is_cat {
        Vec3::new(half_t + 0.48 * l0, 0.37 * l0, 0.0)
    } else {
        Vec3::new(half_t + 0.58 * l0, 0.34 * l0, 0.0)
    };

    let spine_rings = if is_horse {
        vec![
            LoftRing {
                center: Vec3::new(-half_t - 0.34 * l0, 0.12 * l0, 0.0),
                rx: 0.06 * l0,
                ry_top: 0.07 * l0,
                ry_bot: 0.06 * l0,
                skin: SkinVertex::rigid(2),
            },
            LoftRing {
                center: Vec3::new(-half_t - 0.24 * l0, 0.14 * l0, 0.0),
                rx: 0.18 * l0,
                ry_top: 0.18 * l0,
                ry_bot: 0.17 * l0,
                skin: SkinVertex::rigid(2),
            },
            LoftRing {
                center: Vec3::new(-half_t - 0.06 * l0, 0.15 * l0, 0.0),
                rx: 0.245 * l0,
                ry_top: 0.22 * l0,
                ry_bot: 0.21 * l0,
                skin: SkinVertex::rigid(2),
            },
            LoftRing {
                center: Vec3::new(-half_t * 0.55, 0.13 * l0, 0.0),
                rx: 0.225 * l0,
                ry_top: 0.195 * l0,
                ry_bot: 0.215 * l0,
                skin: SkinVertex::blend2(2, 0, 0.55),
            },
            LoftRing {
                center: Vec3::new(-0.08 * half_t, 0.11 * l0, 0.0),
                rx: 0.235 * l0,
                ry_top: 0.185 * l0,
                ry_bot: 0.275 * l0,
                skin: SkinVertex::rigid(0),
            },
            LoftRing {
                center: Vec3::new(0.28 * half_t, 0.11 * l0, 0.0),
                rx: 0.245 * l0,
                ry_top: 0.215 * l0,
                ry_bot: 0.290 * l0,
                skin: SkinVertex::blend2(0, 1, 0.45),
            },
            LoftRing {
                center: Vec3::new(0.68 * half_t, 0.13 * l0, 0.0),
                rx: 0.245 * l0,
                ry_top: 0.255 * l0,
                ry_bot: 0.270 * l0,
                skin: SkinVertex::rigid(1),
            },
            LoftRing {
                center: Vec3::new(half_t + 0.04 * l0, 0.14 * l0, 0.0),
                rx: 0.215 * l0,
                ry_top: 0.225 * l0,
                ry_bot: 0.220 * l0,
                skin: SkinVertex::blend2(1, 3, 0.40),
            },
            LoftRing {
                center: Vec3::new(half_t + 0.15 * l0, 0.27 * l0, 0.0),
                rx: 0.135 * l0,
                ry_top: 0.175 * l0,
                ry_bot: 0.145 * l0,
                skin: SkinVertex::blend2(1, 3, 0.78),
            },
            LoftRing {
                center: Vec3::new(half_t + 0.27 * l0, 0.44 * l0, 0.0),
                rx: 0.105 * l0,
                ry_top: 0.145 * l0,
                ry_bot: 0.115 * l0,
                skin: SkinVertex::rigid(3),
            },
            LoftRing {
                center: Vec3::new(half_t + 0.36 * l0, 0.56 * l0, 0.0),
                rx: 0.090 * l0,
                ry_top: 0.118 * l0,
                ry_bot: 0.095 * l0,
                skin: SkinVertex::blend2(3, 4, 0.45),
            },
            LoftRing {
                center: neck_top + Vec3::new(0.01 * l0, 0.02 * l0, 0.0),
                rx: 0.096 * l0,
                ry_top: 0.110 * l0,
                ry_bot: 0.125 * l0,
                skin: SkinVertex::rigid(4),
            },
            LoftRing {
                center: neck_top + Vec3::new(0.11 * l0, -0.06 * l0, 0.0),
                rx: 0.082 * l0,
                ry_top: 0.082 * l0,
                ry_bot: 0.105 * l0,
                skin: SkinVertex::rigid(4),
            },
            LoftRing {
                center: neck_top + Vec3::new(0.20 * l0, -0.14 * l0, 0.0),
                rx: 0.064 * l0,
                ry_top: 0.064 * l0,
                ry_bot: 0.068 * l0,
                skin: SkinVertex::rigid(4),
            },
            LoftRing {
                center: muzzle_tip - Vec3::new(0.03 * l0, -0.02 * l0, 0.0),
                rx: 0.058 * l0,
                ry_top: 0.056 * l0,
                ry_bot: 0.058 * l0,
                skin: SkinVertex::rigid(4),
            },
            LoftRing {
                center: muzzle_tip,
                rx: 0.032 * l0,
                ry_top: 0.032 * l0,
                ry_bot: 0.032 * l0,
                skin: SkinVertex::rigid(4),
            },
        ]
    } else {
        let belly_tuck = if is_cat { 0.16 * l0 } else { 0.15 * l0 };
        let chest_depth = if is_cat { 0.20 * l0 } else { 0.27 * l0 };
        let snout_w = if is_cat { 0.062 * l0 } else { 0.068 * l0 };
        vec![
            LoftRing {
                center: Vec3::new(-half_t - 0.28 * l0, 0.12 * l0, 0.0),
                rx: 0.05 * l0,
                ry_top: 0.06 * l0,
                ry_bot: 0.05 * l0,
                skin: SkinVertex::rigid(2),
            },
            LoftRing {
                center: Vec3::new(-half_t - 0.12 * l0, 0.14 * l0, 0.0),
                rx: 0.21 * l0,
                ry_top: 0.19 * l0,
                ry_bot: 0.17 * l0,
                skin: SkinVertex::rigid(2),
            },
            LoftRing {
                center: Vec3::new(-half_t * 0.45, 0.13 * l0, 0.0),
                rx: 0.18 * l0,
                ry_top: 0.17 * l0,
                ry_bot: belly_tuck,
                skin: SkinVertex::blend2(2, 0, 0.55),
            },
            LoftRing {
                center: Vec3::new(0.05 * half_t, 0.12 * l0, 0.0),
                rx: 0.21 * l0,
                ry_top: 0.19 * l0,
                ry_bot: 0.22 * l0,
                skin: SkinVertex::rigid(0),
            },
            LoftRing {
                center: Vec3::new(0.65 * half_t, 0.13 * l0, 0.0),
                rx: 0.23 * l0,
                ry_top: 0.22 * l0,
                ry_bot: chest_depth,
                skin: SkinVertex::rigid(1),
            },
            LoftRing {
                center: Vec3::new(half_t + 0.04 * l0, 0.17 * l0, 0.0),
                rx: 0.18 * l0,
                ry_top: 0.19 * l0,
                ry_bot: 0.18 * l0,
                skin: SkinVertex::blend2(1, 3, 0.45),
            },
            LoftRing {
                center: Vec3::new(half_t + 0.19 * l0, 0.30 * l0, 0.0),
                rx: 0.13 * l0,
                ry_top: 0.14 * l0,
                ry_bot: 0.13 * l0,
                skin: SkinVertex::rigid(3),
            },
            LoftRing {
                center: neck_top,
                rx: 0.135 * l0,
                ry_top: 0.145 * l0,
                ry_bot: 0.125 * l0,
                skin: SkinVertex::rigid(4),
            },
            LoftRing {
                center: neck_top + (muzzle_tip - neck_top) * 0.45,
                rx: 0.105 * l0,
                ry_top: 0.095 * l0,
                ry_bot: 0.090 * l0,
                skin: SkinVertex::rigid(4),
            },
            LoftRing {
                center: neck_top + (muzzle_tip - neck_top) * 0.85,
                rx: snout_w,
                ry_top: snout_w * 0.88,
                ry_bot: snout_w * 0.82,
                skin: SkinVertex::rigid(4),
            },
            LoftRing {
                center: muzzle_tip,
                rx: snout_w * 0.45,
                ry_top: snout_w * 0.42,
                ry_bot: snout_w * 0.42,
                skin: SkinVertex::rigid(4),
            },
        ]
    };
    coat.add_loft(&spine_rings, 18, Vec3::Y, 1.4);
    muzzle_tip
}

/// Lofts pointed ears, equine mane / carnivore nose tip, and articulated tail.
fn add_quadruped_ears_mane_tail(
    coat: &mut SkinnedMeshBuilder,
    dark: &mut SkinnedMeshBuilder,
    plan: &BodyPlan,
    muzzle_tip: Vec3,
) {
    let l0 = plan.leg_length_m;
    let half_t = 0.5 * plan.torso_length_m;
    let is_horse = plan.species == Species::Horse;
    let is_cat = plan.species == Species::Cat;

    let (ear_base_x, ear_base_y, ear_z, ear_h, ear_w) = if is_horse {
        (
            half_t + 0.40 * l0,
            0.69 * l0,
            0.075 * l0,
            0.18 * l0,
            0.036 * l0,
        )
    } else if is_cat {
        (
            half_t + 0.27 * l0,
            0.51 * l0,
            0.085 * l0,
            0.18 * l0,
            0.048 * l0,
        )
    } else {
        (
            half_t + 0.27 * l0,
            0.50 * l0,
            0.098 * l0,
            0.19 * l0,
            0.052 * l0,
        )
    };
    for side in [-1.0f64, 1.0] {
        let eb = Vec3::new(ear_base_x, ear_base_y, side * ear_z);
        let em = Vec3::new(
            ear_base_x + 0.01 * l0,
            ear_base_y + 0.55 * ear_h,
            side * (ear_z + 0.018 * l0),
        );
        let et = Vec3::new(
            ear_base_x + 0.02 * l0,
            ear_base_y + ear_h,
            side * (ear_z + 0.026 * l0),
        );
        let ear_rings = [
            LoftRing {
                center: eb,
                rx: ear_w,
                ry_top: ear_w * 0.65,
                ry_bot: ear_w * 0.65,
                skin: SkinVertex::rigid(4),
            },
            LoftRing {
                center: em,
                rx: ear_w * 0.72,
                ry_top: ear_w * 0.42,
                ry_bot: ear_w * 0.42,
                skin: SkinVertex::rigid(4),
            },
            LoftRing {
                center: et,
                rx: ear_w * 0.18,
                ry_top: ear_w * 0.14,
                ry_bot: ear_w * 0.14,
                skin: SkinVertex::rigid(4),
            },
        ];
        if is_horse {
            coat.add_loft(&ear_rings, 10, Vec3::X, 4.0);
        } else {
            dark.add_loft(&ear_rings, 10, Vec3::X, 4.0);
        }
    }

    if is_horse {
        let mane_rings = [
            LoftRing {
                center: Vec3::new(half_t + 0.39 * l0, 0.73 * l0, 0.0),
                rx: 0.032 * l0,
                ry_top: 0.048 * l0,
                ry_bot: 0.025 * l0,
                skin: SkinVertex::rigid(4),
            },
            LoftRing {
                center: Vec3::new(half_t + 0.31 * l0, 0.64 * l0, 0.0),
                rx: 0.045 * l0,
                ry_top: 0.072 * l0,
                ry_bot: 0.035 * l0,
                skin: SkinVertex::blend2(3, 4, 0.45),
            },
            LoftRing {
                center: Vec3::new(half_t + 0.21 * l0, 0.50 * l0, 0.0),
                rx: 0.048 * l0,
                ry_top: 0.082 * l0,
                ry_bot: 0.038 * l0,
                skin: SkinVertex::rigid(3),
            },
            LoftRing {
                center: Vec3::new(half_t + 0.09 * l0, 0.38 * l0, 0.0),
                rx: 0.042 * l0,
                ry_top: 0.070 * l0,
                ry_bot: 0.032 * l0,
                skin: SkinVertex::blend2(1, 3, 0.65),
            },
            LoftRing {
                center: Vec3::new(half_t - 0.04 * l0, 0.32 * l0, 0.0),
                rx: 0.024 * l0,
                ry_top: 0.036 * l0,
                ry_bot: 0.018 * l0,
                skin: SkinVertex::rigid(1),
            },
        ];
        dark.add_loft(&mane_rings, 10, Vec3::Y, 3.0);
    } else {
        dark.add_ellipsoid(
            muzzle_tip + Vec3::new(0.01 * l0, 0.0, 0.0),
            0.028 * l0,
            0.025 * l0,
            0.032 * l0,
            6,
            10,
            SkinVertex::rigid(4),
        );
    }

    let t0 = Vec3::new(-half_t - 0.08 * l0, 0.20 * l0, 0.0);
    let (t1, t2) = if is_horse {
        (
            Vec3::new(-half_t - 0.34 * l0, -0.02 * l0, 0.0),
            Vec3::new(-half_t - 0.52 * l0, -0.40 * l0, 0.0),
        )
    } else {
        (
            Vec3::new(-half_t - 0.28 * l0, 0.36 * l0, 0.0),
            Vec3::new(-half_t - 0.46 * l0, 0.54 * l0, 0.0),
        )
    };
    let tail_rings = if is_horse {
        vec![
            LoftRing {
                center: t0 + Vec3::new(0.04 * l0, 0.02 * l0, 0.0),
                rx: 0.055 * l0,
                ry_top: 0.055 * l0,
                ry_bot: 0.055 * l0,
                skin: SkinVertex::rigid(2),
            },
            LoftRing {
                center: t0 * 0.55 + t1 * 0.45,
                rx: 0.068 * l0,
                ry_top: 0.075 * l0,
                ry_bot: 0.075 * l0,
                skin: SkinVertex::blend2(2, 5, 0.65),
            },
            LoftRing {
                center: t1,
                rx: 0.072 * l0,
                ry_top: 0.078 * l0,
                ry_bot: 0.078 * l0,
                skin: SkinVertex::blend2(5, 6, 0.50),
            },
            LoftRing {
                center: t1 * 0.45 + t2 * 0.55,
                rx: 0.062 * l0,
                ry_top: 0.066 * l0,
                ry_bot: 0.066 * l0,
                skin: SkinVertex::rigid(6),
            },
            LoftRing {
                center: t2 - Vec3::new(0.04 * l0, 0.14 * l0, 0.0),
                rx: 0.020 * l0,
                ry_top: 0.022 * l0,
                ry_bot: 0.022 * l0,
                skin: SkinVertex::rigid(6),
            },
        ]
    } else {
        vec![
            LoftRing {
                center: t0,
                rx: 0.050 * l0,
                ry_top: 0.050 * l0,
                ry_bot: 0.050 * l0,
                skin: SkinVertex::rigid(2),
            },
            LoftRing {
                center: t0 * 0.5 + t1 * 0.5,
                rx: 0.044 * l0,
                ry_top: 0.044 * l0,
                ry_bot: 0.044 * l0,
                skin: SkinVertex::rigid(5),
            },
            LoftRing {
                center: t1,
                rx: 0.038 * l0,
                ry_top: 0.038 * l0,
                ry_bot: 0.038 * l0,
                skin: SkinVertex::blend2(5, 6, 0.50),
            },
            LoftRing {
                center: t2,
                rx: 0.018 * l0,
                ry_top: 0.018 * l0,
                ry_bot: 0.018 * l0,
                skin: SkinVertex::rigid(6),
            },
        ]
    };
    if is_horse {
        dark.add_loft(&tail_rings, 12, Vec3::X, 2.5);
    } else {
        coat.add_loft(&tail_rings, 10, Vec3::X, 2.5);
    }
}

/// Lofts four smoothly blended quadruped legs and hooves/paws, returning bone metadata.
fn add_quadruped_legs(
    coat: &mut SkinnedMeshBuilder,
    dark: &mut SkinnedMeshBuilder,
    feet: &mut SkinnedMeshBuilder,
    plan: &BodyPlan,
) -> QuadrupedLegMeta {
    let l0 = plan.leg_length_m;
    let half_t = 0.5 * plan.torso_length_m;
    let half_w = plan.hip_half_width_m;
    let is_horse = plan.species == Species::Horse;

    let hip_offsets = [
        (Vec3::new(half_t, 0.0, -half_w), 1u16, 7u16, 8u16, 9u16),
        (Vec3::new(half_t, 0.0, half_w), 1u16, 10u16, 11u16, 12u16),
        (Vec3::new(-half_t, 0.0, -half_w), 2u16, 13u16, 14u16, 15u16),
        (Vec3::new(-half_t, 0.0, half_w), 2u16, 16u16, 17u16, 18u16),
    ];

    let mut meta = QuadrupedLegMeta {
        foot_sole_bind_points: [Vec3::ZERO; 4],
        foot_bone_indices: [0usize; 4],
        leg_upper_bones: [0usize; 4],
        leg_lower_bones: [0usize; 4],
    };

    for (idx, &(hip, body_bone, upper_b, lower_b, foot_b)) in hip_offsets.iter().enumerate() {
        let knee = hip + Vec3::new(0.0, -plan.upper_leg_m, 0.0);
        let foot = hip + Vec3::new(0.0, -(plan.upper_leg_m + plan.lower_leg_m), 0.0);
        meta.foot_sole_bind_points[idx] = foot;
        meta.foot_bone_indices[idx] = foot_b as usize;
        meta.leg_upper_bones[idx] = upper_b as usize;
        meta.leg_lower_bones[idx] = lower_b as usize;

        let (r_top, r_mid_u, r_knee, r_cannon, r_fetlock) = match plan.species {
            Species::Horse => (0.148, 0.098, 0.064, 0.044, 0.050),
            Species::Dog => (0.062, 0.044, 0.032, 0.025, 0.026),
            Species::Cat => (0.036, 0.026, 0.020, 0.015, 0.016),
            Species::Human => (0.09, 0.07, 0.055, 0.045, 0.042),
        };
        let top_fore_scale = if idx >= 2 { 1.32 } else { 1.18 };

        let upper_rings = [
            LoftRing {
                center: hip + Vec3::new(0.0, 0.14 * l0, 0.0),
                rx: r_top * 0.92,
                ry_top: r_top * top_fore_scale,
                ry_bot: r_top * top_fore_scale,
                skin: SkinVertex::blend2(body_bone, upper_b, 0.45),
            },
            LoftRing {
                center: hip,
                rx: r_top * 0.88,
                ry_top: r_top * top_fore_scale * 0.95,
                ry_bot: r_top * top_fore_scale * 0.95,
                skin: SkinVertex::blend2(body_bone, upper_b, 0.78),
            },
            LoftRing {
                center: hip + Vec3::new(0.0, -0.45 * plan.upper_leg_m, 0.0),
                rx: r_mid_u * 0.92,
                ry_top: r_mid_u * 1.08,
                ry_bot: r_mid_u * 1.08,
                skin: SkinVertex::rigid(upper_b),
            },
            LoftRing {
                center: knee + Vec3::new(0.0, 0.04 * plan.upper_leg_m, 0.0),
                rx: r_knee * 0.96,
                ry_top: r_knee * 1.06,
                ry_bot: r_knee * 1.06,
                skin: SkinVertex::blend2(upper_b, lower_b, 0.35),
            },
            LoftRing {
                center: knee,
                rx: r_knee * 0.92,
                ry_top: r_knee,
                ry_bot: r_knee,
                skin: SkinVertex::blend2(upper_b, lower_b, 0.50),
            },
        ];
        coat.add_loft(&upper_rings, 14, Vec3::X, 2.5);

        let foot_h = if is_horse { 0.090 } else { 0.040 * (l0 / 0.45) };
        let lower_rings = [
            LoftRing {
                center: knee + Vec3::new(0.0, 0.015 * l0, 0.0),
                rx: r_knee * 0.94,
                ry_top: r_knee * 1.02,
                ry_bot: r_knee * 1.02,
                skin: SkinVertex::blend2(upper_b, lower_b, 0.50),
            },
            LoftRing {
                center: knee + Vec3::new(0.0, -0.18 * plan.lower_leg_m, 0.0),
                rx: r_cannon * 1.08,
                ry_top: r_cannon * 1.16,
                ry_bot: r_cannon * 1.16,
                skin: SkinVertex::rigid(lower_b),
            },
            LoftRing {
                center: knee + Vec3::new(0.0, -0.62 * plan.lower_leg_m, 0.0),
                rx: r_cannon * 0.92,
                ry_top: r_cannon * 1.05,
                ry_bot: r_cannon * 1.05,
                skin: SkinVertex::rigid(lower_b),
            },
            LoftRing {
                center: knee + Vec3::new(0.0, -0.80 * plan.lower_leg_m, 0.0),
                rx: r_fetlock,
                ry_top: r_fetlock * 1.08,
                ry_bot: r_fetlock * 1.08,
                skin: SkinVertex::blend2(lower_b, foot_b, 0.25),
            },
            LoftRing {
                center: foot + Vec3::new(0.0, foot_h * 0.90, 0.0),
                rx: r_cannon * 1.02,
                ry_top: r_cannon * 1.05,
                ry_bot: r_cannon * 1.05,
                skin: SkinVertex::blend2(lower_b, foot_b, 0.70),
            },
        ];
        if is_horse {
            dark.add_loft(&lower_rings, 12, Vec3::X, 3.0);
        } else {
            coat.add_loft(&lower_rings, 12, Vec3::X, 3.0);
        }

        add_quadruped_foot(feet, plan.species, foot, l0, foot_b);
    }
    meta
}

/// Builds a complete GPU-skinned quadruped rig (horse, dog, or cat) on `scene`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_skinned_quadruped(
    scene: &mut Scene,
    plan: &BodyPlan,
    mats: &SpeciesMaterials,
    palette_id: BonePaletteId,
    bind_transforms: Vec<Mat4>,
    inv_bind_transforms: Vec<Mat4>,
    live_local_transforms: Vec<Mat4>,
) -> AnimalRig {
    let mut coat = SkinnedMeshBuilder::new();
    let mut dark = SkinnedMeshBuilder::new();
    let mut feet = SkinnedMeshBuilder::new();

    let muzzle_tip = add_quadruped_spine(&mut coat, plan);
    add_quadruped_ears_mane_tail(&mut coat, &mut dark, plan, muzzle_tip);
    let meta = add_quadruped_legs(&mut coat, &mut dark, &mut feet, plan);

    let (coat_m, coat_s) = coat.finish();
    let (dark_m, dark_s) = dark.finish();
    let (foot_m, foot_s) = feet.finish();

    let coat_mesh = scene.add_skinned_mesh(coat_m, coat_s);
    let dark_mesh = scene.add_skinned_mesh(dark_m, dark_s);
    let foot_mesh = scene.add_skinned_mesh(foot_m, foot_s);

    let mut nodes = Vec::with_capacity(3);
    nodes.push(scene.add_skinned_node(coat_mesh, Mat4::IDENTITY, mats.coat, palette_id));
    if !scene.meshes[dark_mesh.0 as usize].indices.is_empty() {
        nodes.push(scene.add_skinned_node(dark_mesh, Mat4::IDENTITY, mats.dark, palette_id));
    }
    nodes.push(scene.add_skinned_node(foot_mesh, Mat4::IDENTITY, mats.foot, palette_id));

    AnimalRig {
        leg_count: plan.leg_count(),
        upper_leg_len: plan.upper_leg_m,
        lower_leg_len: plan.lower_leg_m,
        palette_id,
        bind_transforms,
        inv_bind_transforms,
        live_local_transforms,
        nodes,
        foot_mesh,
        foot_sole_bind_points: meta.foot_sole_bind_points,
        foot_bone_indices: meta.foot_bone_indices,
        leg_upper_bones: meta.leg_upper_bones,
        leg_lower_bones: meta.leg_lower_bones,
    }
}
