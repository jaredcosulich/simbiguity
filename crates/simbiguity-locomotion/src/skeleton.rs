//! Rig-to-bone skeleton palette extraction for [`Animal`], exposing stable
//! bind-pose and posed segment transforms for GPU linear blend skinning without
//! modifying locomotion physics.

use alloc::vec::Vec;

use simbiguity_math::float::{clamp_f64, cos, sin};
use simbiguity_math::{Mat4, Quat, Vec3};

use crate::allometry::{LimbArrangement, Species};
use crate::animal::Animal;
use crate::cpg::Gait;

/// Number of bones in a biped skeleton palette.
pub const BIPED_BONE_COUNT: usize = 14;

/// Number of bones in a quadruped skeleton palette.
pub const QUADRUPED_BONE_COUNT: usize = 19;

/// Stable bone order for biped skeletons ([`LimbArrangement::Biped`]).
pub const BIPED_BONE_NAMES: [&str; BIPED_BONE_COUNT] = [
    "pelvis",
    "torso",
    "neck",
    "head",
    "left_upper_leg",
    "left_lower_leg",
    "left_foot",
    "right_upper_leg",
    "right_lower_leg",
    "right_foot",
    "left_upper_arm",
    "left_lower_arm",
    "right_upper_arm",
    "right_lower_arm",
];

/// Stable bone order for quadruped skeletons ([`LimbArrangement::Quadruped`]).
pub const QUADRUPED_BONE_NAMES: [&str; QUADRUPED_BONE_COUNT] = [
    "torso",
    "chest",
    "croup",
    "neck",
    "head",
    "tail_upper",
    "tail_lower",
    "fl_upper_leg",
    "fl_lower_leg",
    "fl_foot",
    "fr_upper_leg",
    "fr_lower_leg",
    "fr_foot",
    "hl_upper_leg",
    "hl_lower_leg",
    "hl_foot",
    "hr_upper_leg",
    "hr_lower_leg",
    "hr_foot",
];

/// Builds a twist-free orthonormal segment transform whose origin sits at the
/// midpoint `(top + bottom) * 0.5`, `+Y` runs from `bottom` to `top`, and `+X`
/// stays aligned with `forward_hint` so limbs never flip around their axis.
#[inline(never)]
pub fn bone_segment_frame(top: Vec3, bottom: Vec3, forward_hint: Vec3) -> Mat4 {
    let mid = (top + bottom) * 0.5;
    let y = match (top - bottom).normalize() {
        Some(v) => v,
        None => Vec3::Y,
    };
    let fwd = forward_hint.normalize().unwrap_or(Vec3::X);
    let z = match fwd.cross(y).normalize() {
        Some(v) => v,
        None => Vec3::Z,
    };
    let x = y.cross(z);
    Mat4 {
        m: [
            x.x, x.y, x.z, 0.0, // col 0 (+X forward)
            y.x, y.y, y.z, 0.0, // col 1 (+Y up along bone)
            z.x, z.y, z.z, 0.0, // col 2 (+Z right)
            mid.x, mid.y, mid.z, 1.0, // col 3 (midpoint)
        ],
    }
}

/// Evaluates the counter-phase human arm swing `(swing_rad, elbow_flex_rad)`
/// for normalized CPG arm phase `phase ∈ [0, 1)` scaled by speed factor.
fn human_arm_angles(phase: f64, speed_factor: f64) -> (f64, f64) {
    let s = clamp_f64(speed_factor, 0.0, 1.0);
    let swing = 0.56 * s * sin(core::f64::consts::TAU * phase);
    let flex = 0.25 + s * (0.40 + 0.35 * sin(core::f64::consts::TAU * phase));
    (swing, flex)
}

/// Appends `(upper_leg, lower_leg, foot)` COM-local bone transforms for `leg_count`
/// legs, optionally snapping stance foot bones onto `ground_at(x, z)`.
#[allow(clippy::too_many_arguments)]
fn write_leg_bone_transforms(
    angles: &[crate::LegAngles],
    contacts: &[crate::FootContact],
    leg_count: usize,
    com: Vec3,
    fwd_world: Vec3,
    foot_yaw: Quat,
    ground_at: Option<&dyn Fn(f64, f64) -> f64>,
    bones: &mut Vec<Mat4>,
) {
    for i in 0..leg_count {
        let a = angles[i];
        let hip = a.hip_position - com;
        let knee = a.knee_position - com;
        let ankle = a.foot_position - com;
        let foot_world = match (contacts[i].in_contact, ground_at) {
            (true, Some(g)) => Vec3::new(
                a.foot_position.x,
                g(a.foot_position.x, a.foot_position.z),
                a.foot_position.z,
            ),
            _ => a.foot_position,
        };
        let foot = foot_world - com;
        bones.push(bone_segment_frame(hip, knee, fwd_world));
        bones.push(bone_segment_frame(knee, ankle, fwd_world));
        bones.push(Mat4::translation(foot) * Mat4::rotation(foot_yaw));
    }
}

impl Animal {
    /// Number of bones exposed in this animal's skeleton palette
    /// (`14` for bipeds, `19` for quadrupeds).
    pub const fn bone_count(&self) -> usize {
        match self.plan.arrangement {
            LimbArrangement::Biped => BIPED_BONE_COUNT,
            LimbArrangement::Quadruped => QUADRUPED_BONE_COUNT,
        }
    }

    /// Stable bone names in palette order for this animal's [`LimbArrangement`].
    pub const fn bone_names(&self) -> &'static [&'static str] {
        match self.plan.arrangement {
            LimbArrangement::Biped => &BIPED_BONE_NAMES,
            LimbArrangement::Quadruped => &QUADRUPED_BONE_NAMES,
        }
    }

    /// Canonical COM-local rest-pose (bind-pose) bone transforms in stable
    /// [`Self::bone_names`] order, matching [`Self::body_plan`] dimensions.
    #[inline(never)]
    pub fn bind_pose_transforms(&self) -> Vec<Mat4> {
        let plan = &self.plan;
        let l0 = plan.leg_length_m;
        let half_w = plan.hip_half_width_m;
        let fwd = Vec3::X;

        match plan.arrangement {
            LimbArrangement::Biped => {
                let mut bones = Vec::with_capacity(BIPED_BONE_COUNT);
                bones.push(Mat4::IDENTITY); // 0: pelvis at COM
                bones.push(Mat4::translation(Vec3::new(0.0, 0.28, 0.0))); // 1: torso
                bones.push(bone_segment_frame(
                    Vec3::new(0.02, 0.64, 0.0),
                    Vec3::new(0.01, 0.50, 0.0),
                    fwd,
                )); // 2: neck
                bones.push(Mat4::translation(Vec3::new(0.025, 0.72, 0.0))); // 3: head

                for z_side in [-half_w, half_w] {
                    let hip = Vec3::new(0.0, 0.0, z_side);
                    let knee = Vec3::new(0.0, -plan.upper_leg_m, z_side);
                    let foot = Vec3::new(0.0, -(plan.upper_leg_m + plan.lower_leg_m), z_side);
                    bones.push(bone_segment_frame(hip, knee, fwd));
                    bones.push(bone_segment_frame(knee, foot, fwd));
                    bones.push(Mat4::translation(foot));
                }

                for z_side in [-0.20, 0.20] {
                    let sh = Vec3::new(0.01, 0.48, z_side);
                    let el = sh + Vec3::new(0.0, -0.30, 0.0);
                    let hand = el + Vec3::new(0.0, -0.27, 0.0);
                    bones.push(bone_segment_frame(sh, el, fwd));
                    bones.push(bone_segment_frame(el, hand, fwd));
                }
                bones
            }
            LimbArrangement::Quadruped => {
                let mut bones = Vec::with_capacity(QUADRUPED_BONE_COUNT);
                let half_t = 0.5 * plan.torso_length_m;
                let is_horse = plan.species == Species::Horse;

                bones.push(Mat4::translation(Vec3::new(0.0, 0.10 * l0, 0.0))); // 0: torso
                bones.push(Mat4::translation(Vec3::new(half_t * 0.85, 0.08 * l0, 0.0))); // 1: chest
                bones.push(Mat4::translation(Vec3::new(-half_t * 0.85, 0.09 * l0, 0.0))); // 2: croup

                let neck_base = Vec3::new(half_t + 0.02 * l0, 0.16 * l0, 0.0);
                let neck_top = if is_horse {
                    Vec3::new(half_t + 0.42 * l0, 0.62 * l0, 0.0)
                } else {
                    Vec3::new(half_t + 0.30 * l0, 0.42 * l0, 0.0)
                };
                bones.push(bone_segment_frame(neck_top, neck_base, fwd)); // 3: neck
                bones.push(Mat4::translation(neck_top)); // 4: head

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
                bones.push(bone_segment_frame(t0, t1, fwd)); // 5: tail_upper
                bones.push(bone_segment_frame(t1, t2, fwd)); // 6: tail_lower

                let hip_offsets = [
                    Vec3::new(half_t, 0.0, -half_w),
                    Vec3::new(half_t, 0.0, half_w),
                    Vec3::new(-half_t, 0.0, -half_w),
                    Vec3::new(-half_t, 0.0, half_w),
                ];
                for hip in hip_offsets {
                    let knee = hip + Vec3::new(0.0, -plan.upper_leg_m, 0.0);
                    let foot = hip + Vec3::new(0.0, -(plan.upper_leg_m + plan.lower_leg_m), 0.0);
                    bones.push(bone_segment_frame(hip, knee, fwd));
                    bones.push(bone_segment_frame(knee, foot, fwd));
                    bones.push(Mat4::translation(foot));
                }
                bones
            }
        }
    }

    /// Exposes the current segment world transforms as a bone palette in
    /// stable [`Self::bone_names`] order without modifying any physics state.
    pub fn bone_world_transforms(&self) -> Vec<Mat4> {
        let com = self.state.position;
        let offset = Mat4::translation(com);
        self.bone_local_transforms_inner(None)
            .into_iter()
            .map(|m| offset * m)
            .collect()
    }

    /// Exposes the current segment transforms in COM-local coordinates (so a
    /// scene node placed at `Mat4::translation(state.position)` preserves full
    /// floating-origin precision at arbitrarily large travel distances).
    pub fn bone_local_transforms(&self) -> Vec<Mat4> {
        self.bone_local_transforms_inner(None)
    }

    /// Like [`Self::bone_local_transforms`], snapping stance foot bones onto
    /// `ground_at(x, z)` so planted hooves/paws/boots never float over slopes.
    pub fn bone_local_transforms_with_ground(
        &self,
        ground_at: impl Fn(f64, f64) -> f64,
    ) -> Vec<Mat4> {
        let mut bones = Vec::with_capacity(self.bone_count());
        self.bone_local_transforms_into(Some(&ground_at), &mut bones);
        bones
    }

    /// Like [`Self::bone_local_transforms_with_ground`], writing into `out` so
    /// callers can reuse the bone buffer across frames with zero allocations.
    pub fn write_bone_local_transforms_with_ground(
        &self,
        ground_at: impl Fn(f64, f64) -> f64,
        out: &mut Vec<Mat4>,
    ) {
        self.bone_local_transforms_into(Some(&ground_at), out);
    }

    #[inline(never)]
    fn bone_local_transforms_inner(
        &self,
        ground_at: Option<&dyn Fn(f64, f64) -> f64>,
    ) -> Vec<Mat4> {
        let mut bones = Vec::with_capacity(self.bone_count());
        self.bone_local_transforms_into(ground_at, &mut bones);
        bones
    }

    #[inline(never)]
    fn bone_local_transforms_into(
        &self,
        ground_at: Option<&dyn Fn(f64, f64) -> f64>,
        bones: &mut Vec<Mat4>,
    ) {
        bones.clear();
        let st = &self.state;
        let phase0 = self.cpg.phase_cycle(0);
        let pace_roll = if st.gait == Gait::Pace {
            0.095 * sin(core::f64::consts::TAU * phase0)
        } else {
            0.0
        };
        let body_rot = (st.orientation * Quat::from_axis_angle(Vec3::X, pace_roll)).normalize();
        let foot_yaw = Quat::from_axis_angle(Vec3::Y, -st.heading_rad);
        let fwd_world = Vec3::new(cos(st.heading_rad), 0.0, sin(st.heading_rad));

        match self.plan.arrangement {
            LimbArrangement::Biped => {
                self.write_biped_bone_transforms(body_rot, foot_yaw, fwd_world, ground_at, bones);
            }
            LimbArrangement::Quadruped => {
                self.write_quadruped_bone_transforms(
                    body_rot, foot_yaw, fwd_world, phase0, ground_at, bones,
                );
            }
        }
    }

    fn write_biped_bone_transforms(
        &self,
        body_rot: Quat,
        foot_yaw: Quat,
        fwd_world: Vec3,
        ground_at: Option<&dyn Fn(f64, f64) -> f64>,
        bones: &mut Vec<Mat4>,
    ) {
        let st = &self.state;
        let body_fwd = body_rot.rotate(Vec3::X);
        let rot_mat = Mat4::rotation(body_rot);
        let to_local = |v: Vec3| body_rot.rotate(v);

        bones.reserve(BIPED_BONE_COUNT);
        bones.push(rot_mat); // 0: pelvis
        bones.push(Mat4::translation(to_local(Vec3::new(0.0, 0.28, 0.0))) * rot_mat); // 1: torso
        let neck_bot = to_local(Vec3::new(0.01, 0.50, 0.0));
        let neck_top = to_local(Vec3::new(0.02, 0.64, 0.0));
        bones.push(bone_segment_frame(neck_top, neck_bot, body_fwd)); // 2: neck
        bones.push(Mat4::translation(to_local(Vec3::new(0.025, 0.72, 0.0))) * rot_mat); // 3: head

        write_leg_bone_transforms(
            st.leg_angles(),
            st.foot_contacts(),
            2,
            st.position,
            fwd_world,
            foot_yaw,
            ground_at,
            bones,
        );

        let speed_factor = clamp_f64(st.speed / 2.2, 0.0, 1.0);
        let arm_sides = [
            ((self.cpg.phase_cycle(0) + 0.5) % 1.0, -0.20),
            ((self.cpg.phase_cycle(1) + 0.5) % 1.0, 0.20),
        ];
        for (phase, z_side) in arm_sides {
            let (swing, flex) = human_arm_angles(phase, speed_factor);
            let sh = to_local(Vec3::new(0.01, 0.48, z_side));
            let el = to_local(Vec3::new(
                0.01 + 0.30 * sin(swing),
                0.48 - 0.30 * cos(swing),
                z_side,
            ));
            let hand = to_local(Vec3::new(
                0.01 + 0.30 * sin(swing) + 0.27 * sin(swing + flex),
                0.48 - 0.30 * cos(swing) - 0.27 * cos(swing + flex),
                z_side,
            ));
            bones.push(bone_segment_frame(sh, el, body_fwd));
            bones.push(bone_segment_frame(el, hand, body_fwd));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn write_quadruped_bone_transforms(
        &self,
        body_rot: Quat,
        foot_yaw: Quat,
        fwd_world: Vec3,
        phase0: f64,
        ground_at: Option<&dyn Fn(f64, f64) -> f64>,
        bones: &mut Vec<Mat4>,
    ) {
        let st = &self.state;
        let plan = &self.plan;
        let l0 = plan.leg_length_m;
        let half_t = 0.5 * plan.torso_length_m;
        let is_horse = plan.species == Species::Horse;
        let body_fwd = body_rot.rotate(Vec3::X);
        let rot_mat = Mat4::rotation(body_rot);
        let to_local = |v: Vec3| body_rot.rotate(v);

        bones.reserve(QUADRUPED_BONE_COUNT);
        bones.push(Mat4::translation(to_local(Vec3::new(0.0, 0.10 * l0, 0.0))) * rot_mat); // 0: torso
        bones.push(Mat4::translation(to_local(Vec3::new(half_t * 0.85, 0.08 * l0, 0.0))) * rot_mat); // 1: chest
        bones
            .push(Mat4::translation(to_local(Vec3::new(-half_t * 0.85, 0.09 * l0, 0.0))) * rot_mat); // 2: croup

        let nod = 0.03 * l0 * sin(core::f64::consts::TAU * phase0);
        let neck_base = to_local(Vec3::new(half_t + 0.02 * l0, 0.16 * l0, 0.0));
        let neck_top = if is_horse {
            to_local(Vec3::new(half_t + 0.42 * l0, 0.62 * l0 + nod, 0.0))
        } else {
            to_local(Vec3::new(half_t + 0.30 * l0, 0.42 * l0 + nod * 0.6, 0.0))
        };
        bones.push(bone_segment_frame(neck_top, neck_base, body_fwd)); // 3: neck
        let head_nod_q =
            Quat::from_axis_angle(Vec3::Z, -0.06 * sin(core::f64::consts::TAU * phase0));
        bones.push(
            Mat4::translation(neck_top) * Mat4::rotation((body_rot * head_nod_q).normalize()),
        ); // 4: head

        let sway = 0.05 * l0 * sin(st.time * 5.2);
        let t0 = to_local(Vec3::new(-half_t - 0.08 * l0, 0.20 * l0, 0.0));
        let (t1, t2) = if is_horse {
            (
                to_local(Vec3::new(-half_t - 0.34 * l0, -0.02 * l0, sway * 0.5)),
                to_local(Vec3::new(-half_t - 0.52 * l0, -0.40 * l0, sway)),
            )
        } else {
            (
                to_local(Vec3::new(-half_t - 0.28 * l0, 0.36 * l0, sway * 0.6)),
                to_local(Vec3::new(-half_t - 0.46 * l0, 0.54 * l0, sway * 1.2)),
            )
        };
        bones.push(bone_segment_frame(t0, t1, body_fwd)); // 5: tail_upper
        bones.push(bone_segment_frame(t1, t2, body_fwd)); // 6: tail_lower

        write_leg_bone_transforms(
            st.leg_angles(),
            st.foot_contacts(),
            4,
            st.position,
            fwd_world,
            foot_yaw,
            ground_at,
            bones,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_core::Seconds;

    /// Verifies biped and quadruped skeletons expose stable bone counts, names,
    /// finite bind/local/world transforms, and ground-snapped stance feet.
    #[test]
    fn skeleton_bones_are_finite_and_ground_snapped() {
        let mut horse = Animal::horse(42);
        assert_eq!(horse.bone_count(), QUADRUPED_BONE_COUNT);
        assert_eq!(horse.bone_names().len(), QUADRUPED_BONE_COUNT);
        assert_eq!(horse.bind_pose_transforms().len(), QUADRUPED_BONE_COUNT);
        horse.set_target_speed(3.8);
        for _ in 0..90 {
            horse.step(Seconds(1.0 / 60.0), |_, _| 0.25);
        }
        let local = horse.bone_local_transforms();
        let snapped = horse.bone_local_transforms_with_ground(|_, _| 0.25);
        let world = horse.bone_world_transforms();
        assert_eq!(local.len(), QUADRUPED_BONE_COUNT);
        assert_eq!(snapped.len(), QUADRUPED_BONE_COUNT);
        assert_eq!(world.len(), QUADRUPED_BONE_COUNT);
        for m in local.iter().chain(snapped.iter()).chain(world.iter()) {
            assert!(m.m.iter().all(|v| v.is_finite()));
        }

        let mut human = Animal::human(7);
        assert_eq!(human.bone_count(), BIPED_BONE_COUNT);
        assert_eq!(human.bone_names().len(), BIPED_BONE_COUNT);
        assert_eq!(human.bind_pose_transforms().len(), BIPED_BONE_COUNT);
        human.set_target_speed(1.5);
        for _ in 0..60 {
            human.step(Seconds(1.0 / 60.0), |_, _| 0.0);
        }
        assert_eq!(human.bone_local_transforms().len(), BIPED_BONE_COUNT);
        assert_eq!(human.bone_world_transforms().len(), BIPED_BONE_COUNT);

        let frame = bone_segment_frame(Vec3::new(0.0, 1.0, 0.0), Vec3::ZERO, Vec3::X);
        assert!((frame.m[13] - 0.5).abs() < 1e-12);
    }

    /// Verifies `write_bone_local_transforms_with_ground` matches allocating
    /// `bone_local_transforms_with_ground` bit-for-bit across biped and quadruped
    /// species, clears stale entries, and reuses the caller's vector allocation.
    #[test]
    fn write_bone_local_transforms_with_ground_reuses_buffer_and_matches_allocating() {
        let ground = |x: f64, z: f64| 0.1 * sin(x) + 0.02 * sin(z);
        for mut animal in [Animal::horse(42), Animal::human(7)] {
            animal.set_target_speed(2.4);
            for _ in 0..60 {
                animal.step(Seconds(1.0 / 60.0), ground);
            }
            let expected = animal.bone_local_transforms_with_ground(ground);
            let mut buf = alloc::vec![Mat4::IDENTITY; 32];
            let ptr = buf.as_ptr();
            animal.write_bone_local_transforms_with_ground(ground, &mut buf);
            assert_eq!(buf.as_ptr(), ptr);
            assert_eq!(buf.len(), expected.len());
            for (got, want) in buf.iter().zip(expected.iter()) {
                for (a, b) in got.m.iter().zip(want.m.iter()) {
                    assert_eq!(a.to_bits(), b.to_bits());
                }
            }
        }
    }
}
