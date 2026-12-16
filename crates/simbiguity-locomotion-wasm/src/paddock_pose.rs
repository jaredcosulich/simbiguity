//! Rigid-segment rig posing (legs on exact engine IK joints, quadruped and human
//! upper body, CPG-driven counter-phase human arm swing tracks) and chase camera focus.

use simbiguity_anim::{Ease, Track};
use simbiguity_core::Simulation;
use simbiguity_locomotion::{Animal, BodyPlan, Gait, Species};
use simbiguity_math::float::{cos, sin};
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::{NodeId, OrbitCamera, Scene};

use crate::body_meshes::{segment_transform, AnimalRig};
use crate::paddock_terrain::paddock_ground_at;

/// Builds the pair of normalized-phase (`[0, 1]`) human arm swing and elbow flex tracks.
pub(crate) fn build_arm_tracks() -> (Track<f64>, Track<f64>) {
    let arm_swing = Track::new()
        .key(0.0, 0.0, Ease::Linear)
        .key(0.25, 0.56, Ease::CubicInOut)
        .key(0.5, 0.0, Ease::CubicInOut)
        .key(0.75, -0.56, Ease::CubicInOut)
        .key(1.0, 0.0, Ease::CubicInOut);
    let elbow_flex = Track::new()
        .key(0.0, 0.55, Ease::Linear)
        .key(0.25, 1.05, Ease::CubicInOut)
        .key(0.5, 0.55, Ease::CubicInOut)
        .key(0.75, 0.35, Ease::CubicInOut)
        .key(1.0, 0.55, Ease::CubicInOut);
    (arm_swing, elbow_flex)
}

/// Computes the world-space camera focus target above the ground at `com`.
pub(crate) fn camera_focus_point(
    plan: &BodyPlan,
    com: Vec3,
    terrain_kind: u32,
    lateral_on: bool,
) -> Vec3 {
    let gy = paddock_ground_at(terrain_kind, lateral_on, com.x, com.z);
    let lift = match plan.species {
        Species::Human => 0.96,
        Species::Horse => 1.12,
        Species::Dog => 0.42,
        Species::Cat => 0.24,
    };
    Vec3::new(com.x, gy + lift, com.z)
}

/// Builds the default side 3/4 `OrbitCamera` framed for `species`.
pub(crate) fn default_camera_for(species: Species, target: Vec3) -> OrbitCamera {
    let distance = match species {
        Species::Horse => 4.8,
        Species::Human => 3.3,
        Species::Dog => 2.1,
        Species::Cat => 1.5,
    };
    OrbitCamera {
        target,
        yaw: 0.32,
        pitch: 0.16,
        distance,
        fov_y: 44f64.to_radians(),
        near: 0.08,
        far: 120.0,
        ..OrbitCamera::default()
    }
}

/// Places every leg segment node on the engine's exact hip→knee→foot joints and
/// poses the species upper body (torso, head, ears, mane, tail, or human arms).
#[allow(clippy::too_many_arguments)]
pub(crate) fn pose_animal_rig(
    scene: &mut Scene,
    rig: &AnimalRig,
    animal: &Animal,
    species: Species,
    terrain_kind: u32,
    lateral_on: bool,
    arm_swing_track: &Track<f64>,
    elbow_flex_track: &Track<f64>,
) {
    let st = <Animal as Simulation>::state(animal);
    let plan = *animal.body_plan();
    let angles = animal.leg_angles();
    let contacts = animal.foot_contacts();
    let leg_count = angles.len().min(rig.leg_count);

    // 1. Place every leg segment strictly on engine hip -> knee -> foot joints.
    let foot_yaw = Quat::from_axis_angle(Vec3::Y, -st.heading_rad);
    for (i, a) in angles.iter().enumerate().take(leg_count) {
        let ln = rig.legs[i];
        scene.nodes[ln.hip_joint.0].transform = Mat4::translation(a.hip_position);
        scene.nodes[ln.upper.0].transform = segment_transform(a.hip_position, a.knee_position);
        scene.nodes[ln.knee_joint.0].transform = Mat4::translation(a.knee_position);
        scene.nodes[ln.lower.0].transform = segment_transform(a.knee_position, a.foot_position);
        // Foot sole sits at exact local y = 0; during stance, ground the sole onto the
        // shared terrain height beneath the ankle so planted hooves/paws never float even
        // when two-link IK momentarily reach-clamps over steep bumps.
        let foot_pos = if contacts[i].in_contact {
            let gy = paddock_ground_at(
                terrain_kind,
                lateral_on,
                a.foot_position.x,
                a.foot_position.z,
            );
            Vec3::new(a.foot_position.x, gy, a.foot_position.z)
        } else {
            a.foot_position
        };
        scene.nodes[ln.foot.0].transform = Mat4::translation(foot_pos) * Mat4::rotation(foot_yaw);
    }

    // 2. Torso, neck, head, ears, mane, tail or human arms.
    let com = st.position;
    let phase0 = animal.cpg().phase_cycle(0);
    let pace_roll = if st.gait == Gait::Pace {
        0.095 * sin(core::f64::consts::TAU * phase0)
    } else {
        0.0
    };
    let body_rot = (st.orientation * Quat::from_axis_angle(Vec3::X, pace_roll)).normalize();

    if species == Species::Human {
        pose_human_upper_body(
            scene,
            rig,
            animal,
            com,
            body_rot,
            arm_swing_track,
            elbow_flex_track,
        );
    } else {
        pose_quadruped_upper_body(scene, rig, &plan, species, com, body_rot, phase0, st.time);
    }
}

fn pose_human_upper_body(
    scene: &mut Scene,
    rig: &AnimalRig,
    animal: &Animal,
    com: Vec3,
    body_rot: Quat,
    arm_swing_track: &Track<f64>,
    elbow_flex_track: &Track<f64>,
) {
    let to_world = |local: Vec3| com + body_rot.rotate(local);
    let body_mat = Mat4::translation(com) * Mat4::rotation(body_rot);
    scene.nodes[rig.torso.0].transform = body_mat;
    if let Some(pelvis) = rig.chest {
        scene.nodes[pelvis.0].transform = body_mat;
    }
    let neck_bot = to_world(Vec3::new(0.01, 0.50, 0.0));
    let neck_top = to_world(Vec3::new(0.02, 0.64, 0.0));
    scene.nodes[rig.neck.0].transform = segment_transform(neck_top, neck_bot);

    let head_pos = to_world(Vec3::new(0.025, 0.72, 0.0));
    scene.nodes[rig.head.0].transform = Mat4::translation(head_pos) * Mat4::rotation(body_rot);
    if let Some(hair) = rig.mane {
        let hair_pos = to_world(Vec3::new(-0.005, 0.755, 0.0));
        scene.nodes[hair.0].transform = Mat4::translation(hair_pos) * Mat4::rotation(body_rot);
    }

    if let Some(arms) = rig.arms {
        let cpg = animal.cpg();
        let p_left = (cpg.phase_cycle(0) + 0.5) % 1.0;
        let p_right = (cpg.phase_cycle(1) + 0.5) % 1.0;

        let mut pose_arm = |phase: f64,
                            z_side: f64,
                            sh_node: NodeId,
                            up_node: NodeId,
                            el_node: NodeId,
                            lo_node: NodeId| {
            let swing = arm_swing_track.sample(phase).unwrap_or(0.0);
            let flex = elbow_flex_track.sample(phase).unwrap_or(0.55);
            let sh_local = Vec3::new(0.01, 0.48, z_side);
            let el_local = sh_local + Vec3::new(0.30 * sin(swing), -0.30 * cos(swing), 0.0);
            let hand_local =
                el_local + Vec3::new(0.27 * sin(swing + flex), -0.27 * cos(swing + flex), 0.0);
            let sh_w = to_world(sh_local);
            let el_w = to_world(el_local);
            let hand_w = to_world(hand_local);
            scene.nodes[sh_node.0].transform = Mat4::translation(sh_w);
            scene.nodes[up_node.0].transform = segment_transform(sh_w, el_w);
            scene.nodes[el_node.0].transform = Mat4::translation(el_w);
            scene.nodes[lo_node.0].transform = segment_transform(el_w, hand_w);
        };

        pose_arm(
            p_left,
            -0.20,
            arms.left_shoulder,
            arms.left_upper,
            arms.left_elbow,
            arms.left_lower,
        );
        pose_arm(
            p_right,
            0.20,
            arms.right_shoulder,
            arms.right_upper,
            arms.right_elbow,
            arms.right_lower,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn pose_quadruped_upper_body(
    scene: &mut Scene,
    rig: &AnimalRig,
    plan: &BodyPlan,
    species: Species,
    com: Vec3,
    body_rot: Quat,
    phase0: f64,
    time: f64,
) {
    let l0 = plan.leg_length_m;
    let half_t = 0.5 * plan.torso_length_m;
    let is_horse = species == Species::Horse;
    let to_world = |local: Vec3| com + body_rot.rotate(local);

    let torso_pos = to_world(Vec3::new(0.0, 0.10 * l0, 0.0));
    scene.nodes[rig.torso.0].transform = Mat4::translation(torso_pos) * Mat4::rotation(body_rot);

    if let Some(chest) = rig.chest {
        let p = to_world(Vec3::new(half_t * 0.85, 0.08 * l0, 0.0));
        scene.nodes[chest.0].transform = Mat4::translation(p) * Mat4::rotation(body_rot);
    }
    if let Some(croup) = rig.croup {
        let p = to_world(Vec3::new(-half_t * 0.85, 0.09 * l0, 0.0));
        scene.nodes[croup.0].transform = Mat4::translation(p) * Mat4::rotation(body_rot);
    }

    let nod = 0.03 * l0 * sin(core::f64::consts::TAU * phase0);
    let neck_base = to_world(Vec3::new(half_t + 0.02 * l0, 0.16 * l0, 0.0));
    let neck_top = if is_horse {
        to_world(Vec3::new(half_t + 0.42 * l0, 0.62 * l0 + nod, 0.0))
    } else {
        to_world(Vec3::new(half_t + 0.30 * l0, 0.42 * l0 + nod * 0.6, 0.0))
    };
    scene.nodes[rig.neck.0].transform = segment_transform(neck_top, neck_base);
    scene.nodes[rig.head.0].transform = Mat4::translation(neck_top) * Mat4::rotation(body_rot);

    if let Some(muzzle) = rig.muzzle {
        let muzzle_tip = if is_horse {
            to_world(Vec3::new(half_t + 0.66 * l0, 0.44 * l0 + nod, 0.0))
        } else {
            to_world(Vec3::new(half_t + 0.56 * l0, 0.36 * l0 + nod * 0.6, 0.0))
        };
        scene.nodes[muzzle.0].transform = segment_transform(neck_top, muzzle_tip);
    }

    if let (Some(el), Some(er)) = (rig.ear_l, rig.ear_r) {
        let (hx, hy) = if is_horse {
            (half_t + 0.40 * l0, 0.67 * l0 + nod)
        } else {
            (half_t + 0.28 * l0, 0.48 * l0 + nod * 0.6)
        };
        let z_ear = if is_horse { 0.075 * l0 } else { 0.095 * l0 };
        let ear_dx = if is_horse { -0.02 * l0 } else { -0.04 * l0 };
        let ear_dy = if is_horse { 0.18 * l0 } else { 0.20 * l0 };
        let bl = to_world(Vec3::new(hx, hy, -z_ear));
        let tl = to_world(Vec3::new(hx + ear_dx, hy + ear_dy, -z_ear * 1.15));
        let br = to_world(Vec3::new(hx, hy, z_ear));
        let tr = to_world(Vec3::new(hx + ear_dx, hy + ear_dy, z_ear * 1.15));
        scene.nodes[el.0].transform = segment_transform(tl, bl);
        scene.nodes[er.0].transform = segment_transform(tr, br);
    }

    if let Some(mane) = rig.mane {
        let m_bot = to_world(Vec3::new(half_t - 0.05 * l0, 0.27 * l0, 0.0));
        let m_top = to_world(Vec3::new(half_t + 0.34 * l0, 0.68 * l0 + nod, 0.0));
        scene.nodes[mane.0].transform = segment_transform(m_top, m_bot);
    }

    if let (Some(tu), Some(tl)) = (rig.tail_upper, rig.tail_lower) {
        let sway = 0.05 * l0 * sin(time * 5.2);
        let t0 = to_world(Vec3::new(-half_t - 0.08 * l0, 0.20 * l0, 0.0));
        let (t1, t2) = if is_horse {
            (
                to_world(Vec3::new(-half_t - 0.34 * l0, -0.02 * l0, sway * 0.5)),
                to_world(Vec3::new(-half_t - 0.52 * l0, -0.40 * l0, sway)),
            )
        } else {
            (
                to_world(Vec3::new(-half_t - 0.28 * l0, 0.36 * l0, sway * 0.6)),
                to_world(Vec3::new(-half_t - 0.46 * l0, 0.54 * l0, sway * 1.2)),
            )
        };
        scene.nodes[tu.0].transform = segment_transform(t0, t1);
        scene.nodes[tl.0].transform = segment_transform(t1, t2);
    }
}
