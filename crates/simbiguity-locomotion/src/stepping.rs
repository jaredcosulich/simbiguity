//! Per-leg stance/swing foot placement and two-link sagittal IK updates.

use core::f64::consts::PI;

use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};
use simbiguity_math::{Vec2, Vec3};

use crate::allometry::{BodyPlan, LimbArrangement};
use crate::cpg::CentralPatternGenerator;
use crate::ik::solve_two_link_ik;
use crate::state::{AnimalState, FootContact, LegAngles, LegId};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LegTracker {
    pub(crate) was_in_contact: bool,
    pub(crate) planted_world: Vec3,
    pub(crate) liftoff_world: Vec3,
    pub(crate) local_hip: Vec3,
}

pub(crate) struct StepLegContext {
    pub(crate) moving: bool,
    pub(crate) froude: f64,
    pub(crate) freq_hz: f64,
    pub(crate) duty: f64,
    pub(crate) slip_compression: f64,
    pub(crate) fwd_x: f64,
    pub(crate) fwd_z: f64,
}

pub(crate) fn init_leg_pose(
    plan: &BodyPlan,
    cpg: &CentralPatternGenerator,
    com: Vec3,
) -> ([LegTracker; 4], [FootContact; 4], [LegAngles; 4]) {
    let leg_ids = LegId::for_arrangement(plan.arrangement);
    let leg_count = plan.leg_count();
    let half_torso = 0.5 * plan.torso_length_m;
    let half_w = plan.hip_half_width_m;

    let local_hips = match plan.arrangement {
        LimbArrangement::Biped => [
            Vec3::new(0.0, 0.0, -half_w),
            Vec3::new(0.0, 0.0, half_w),
            Vec3::ZERO,
            Vec3::ZERO,
        ],
        LimbArrangement::Quadruped => [
            Vec3::new(half_torso, 0.0, -half_w),
            Vec3::new(half_torso, 0.0, half_w),
            Vec3::new(-half_torso, 0.0, -half_w),
            Vec3::new(-half_torso, 0.0, half_w),
        ],
    };

    let mut legs = [LegTracker {
        was_in_contact: true,
        planted_world: Vec3::ZERO,
        liftoff_world: Vec3::ZERO,
        local_hip: Vec3::ZERO,
    }; 4];
    let mut foot_contacts = [FootContact {
        leg: LegId::FrontLeft,
        in_contact: true,
        phase: 0.0,
        position: Vec3::ZERO,
        ground_height: 0.0,
        spring_compression: 0.0,
    }; 4];
    let mut leg_angles = [LegAngles {
        leg: LegId::FrontLeft,
        hip_rad: 0.0,
        knee_rad: 0.0,
        hip_position: Vec3::ZERO,
        knee_position: Vec3::ZERO,
        foot_position: Vec3::ZERO,
    }; 4];

    for i in 0..leg_count {
        let hip_world = com + local_hips[i];
        let foot_world = Vec3::new(hip_world.x, 0.0, hip_world.z);
        legs[i] = LegTracker {
            was_in_contact: true,
            planted_world: foot_world,
            liftoff_world: foot_world,
            local_hip: local_hips[i],
        };
        let pose = solve_two_link_ik(
            Vec2::new(hip_world.x, hip_world.y),
            Vec2::new(foot_world.x, foot_world.y),
            plan.upper_leg_m,
            plan.lower_leg_m,
            plan.knee_bend,
        );
        foot_contacts[i] = FootContact {
            leg: leg_ids[i],
            in_contact: true,
            phase: cpg.phase_cycle(i),
            position: foot_world,
            ground_height: 0.0,
            spring_compression: 0.0,
        };
        leg_angles[i] = LegAngles {
            leg: leg_ids[i],
            hip_rad: pose.angles.hip_rad,
            knee_rad: pose.angles.knee_rad,
            hip_position: hip_world,
            knee_position: Vec3::new(pose.knee.x, pose.knee.y, hip_world.z),
            foot_position: foot_world,
        };
    }

    (legs, foot_contacts, leg_angles)
}

pub(crate) fn update_legs_and_ik(
    plan: &BodyPlan,
    cpg: &CentralPatternGenerator,
    legs: &mut [LegTracker; 4],
    state: &mut AnimalState,
    ctx: &StepLegContext,
    ground_at: &mut impl FnMut(f64, f64) -> f64,
) {
    let l0 = plan.leg_length_m;
    let n = plan.leg_count();
    let right_x = -ctx.fwd_z;
    let right_z = ctx.fwd_x;
    let stride_len = if ctx.moving && ctx.freq_hz > 1e-4 {
        state.speed / ctx.freq_hz
    } else {
        0.0
    };
    let stance_span = clamp_f64(stride_len * ctx.duty, 0.0, 0.92 * l0);
    let swing_clearance = clamp_f64(
        0.11 * l0 + 0.025 * l0 * sqrt(ctx.froude),
        0.04 * l0,
        0.24 * l0,
    );
    let cos_p = cos(state.pitch_rad);
    let sin_p = sin(state.pitch_rad);

    for (i, tracker) in legs.iter_mut().enumerate().take(n) {
        let local = tracker.local_hip;
        let hip_world = Vec3::new(
            state.position.x + ctx.fwd_x * (local.x * cos_p) + right_x * local.z,
            state.position.y + local.x * sin_p,
            state.position.z + ctx.fwd_z * (local.x * cos_p) + right_z * local.z,
        );
        let phase = cpg.phase_cycle(i);
        let in_contact = !ctx.moving || phase < ctx.duty;
        let foot_world = solve_foot_target(
            tracker,
            hip_world,
            l0,
            in_contact,
            phase,
            stance_span,
            swing_clearance,
            ctx,
            ground_at,
        );
        tracker.was_in_contact = in_contact;
        let foot_ground_y = ground_at(foot_world.x, foot_world.z);

        let rel_x =
            (foot_world.x - hip_world.x) * ctx.fwd_x + (foot_world.z - hip_world.z) * ctx.fwd_z;
        let pose = solve_two_link_ik(
            Vec2::new(0.0, hip_world.y),
            Vec2::new(rel_x, foot_world.y),
            plan.upper_leg_m,
            plan.lower_leg_m,
            plan.knee_bend,
        );
        state.foot_contacts[i] = FootContact {
            leg: state.foot_contacts[i].leg,
            in_contact,
            phase,
            position: foot_world,
            ground_height: foot_ground_y,
            spring_compression: if in_contact {
                ctx.slip_compression
            } else {
                0.0
            },
        };
        state.leg_angles[i] = LegAngles {
            leg: state.leg_angles[i].leg,
            hip_rad: pose.angles.hip_rad,
            knee_rad: pose.angles.knee_rad,
            hip_position: hip_world,
            knee_position: Vec3::new(
                hip_world.x + ctx.fwd_x * pose.knee.x,
                pose.knee.y,
                hip_world.z + ctx.fwd_z * pose.knee.x,
            ),
            foot_position: Vec3::new(
                hip_world.x + ctx.fwd_x * pose.foot.x,
                pose.foot.y,
                hip_world.z + ctx.fwd_z * pose.foot.x,
            ),
        };
    }
}

#[allow(clippy::too_many_arguments)]
fn solve_foot_target(
    tracker: &mut LegTracker,
    hip_world: Vec3,
    l0: f64,
    in_contact: bool,
    phase: f64,
    stance_span: f64,
    swing_clearance: f64,
    ctx: &StepLegContext,
    ground_at: &mut impl FnMut(f64, f64) -> f64,
) -> Vec3 {
    if !ctx.moving {
        let p = Vec3::new(
            hip_world.x,
            ground_at(hip_world.x, hip_world.z),
            hip_world.z,
        );
        tracker.planted_world = p;
        tracker.liftoff_world = p;
        return p;
    }
    let lead = 0.5 * stance_span;
    if in_contact {
        if !tracker.was_in_contact {
            let tx = hip_world.x + ctx.fwd_x * lead;
            let tz = hip_world.z + ctx.fwd_z * lead;
            tracker.planted_world = Vec3::new(tx, ground_at(tx, tz), tz);
        } else {
            let dx = tracker.planted_world.x - hip_world.x;
            let dz = tracker.planted_world.z - hip_world.z;
            let horiz = sqrt(dx * dx + dz * dz);
            let max_horiz = 0.72 * l0;
            if horiz > max_horiz {
                let s = max_horiz / horiz;
                let nx = hip_world.x + dx * s;
                let nz = hip_world.z + dz * s;
                tracker.planted_world = Vec3::new(nx, ground_at(nx, nz), nz);
            }
        }
        return tracker.planted_world;
    }
    if tracker.was_in_contact {
        tracker.liftoff_world = tracker.planted_world;
    }
    let u = clamp_f64((phase - ctx.duty) / (1.0 - ctx.duty).max(1e-4), 0.0, 1.0);
    let su = u * u * (3.0 - 2.0 * u);
    let target_x = hip_world.x + ctx.fwd_x * lead;
    let target_z = hip_world.z + ctx.fwd_z * lead;
    let target_gy = ground_at(target_x, target_z);
    let fx = tracker.liftoff_world.x + (target_x - tracker.liftoff_world.x) * su;
    let fz = tracker.liftoff_world.z + (target_z - tracker.liftoff_world.z) * su;
    let gy_here = ground_at(fx, fz);
    let linear_y = tracker.liftoff_world.y + (target_gy - tracker.liftoff_world.y) * su;
    let base_y = if gy_here > linear_y {
        gy_here
    } else {
        linear_y
    };
    Vec3::new(fx, base_y + swing_clearance * sin(PI * u), fz)
}
