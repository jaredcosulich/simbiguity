//! ArchiSimple root-tip elongation, tropism steering, lateral branching, and
//! pipe-model radius accumulation.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

use super::retention::feddes_alpha;
use super::soil::SoilGrid;
use crate::phyllotaxis::golden_angle_rad;
use crate::pipe_model::compute_tree_radii;
use crate::root_traits::RootTraits;
use crate::types::BranchSegment;

/// Upper safety cap on root segments per [`crate::RootSystem`] so long simulations
/// remain bounded in memory and frame time.
pub const MAX_ROOT_SEGMENTS: usize = 2_400;

/// Active or senesced root-tip agent inside a [`crate::RootSystem`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RootTip {
    pub parent_segment: Option<usize>,
    pub position: Vec3,
    pub direction: Vec3,
    pub order: u32,
    pub age_days: f64,
    pub total_axis_length: f64,
    pub distance_since_branch: f64,
    pub branch_azimuth: f64,
    pub branch_side: f64,
    pub alive: bool,
}

/// Computes the steered growth direction for a single tip from gravitropism,
/// hydrotropism along `grad`, and deterministic tortuosity.
pub(crate) fn steer_tip_direction(
    tip: &RootTip,
    traits: &RootTraits,
    grad: Vec3,
    ds: f64,
    planar_2d: bool,
    rng: &mut Rng,
) -> Vec3 {
    let down = Vec3::new(0.0, -1.0, 0.0);
    let grad_mag = grad.length();
    let grav_weight = if tip.order == 0 {
        traits.gravitropism
    } else {
        traits.gravitropism * (0.36 / f64::from(tip.order))
    };

    // Cap hydrotropic steering magnitude so sharp watering edges curve smoothly.
    let hydro_vec = if grad_mag > 1.0e-12 {
        let capped = (grad_mag * 8.0).min(1.6);
        grad * (traits.hydrotropism * capped / grad_mag)
    } else {
        Vec3::ZERO
    };

    // Primary taproot grows cleanly straight down in uniform soil; laterals
    // explore with mild deterministic tortuosity.
    let noise_vec = if tip.order == 0 && grad_mag <= 1.0e-12 {
        Vec3::ZERO
    } else {
        let nx = (rng.next_f64() - 0.5) * 0.24;
        let ny = (rng.next_f64() - 0.5) * 0.16;
        let nz = if planar_2d {
            0.0
        } else {
            (rng.next_f64() - 0.5) * 0.24
        };
        Vec3::new(nx, ny, nz)
    };

    let steer = down * grav_weight + hydro_vec + noise_vec;
    let mut dir = (tip.direction + steer * (ds * 5.0))
        .normalize()
        .unwrap_or(tip.direction);
    if planar_2d {
        dir.z = 0.0;
        dir = dir.normalize().unwrap_or(down);
    }
    dir
}

/// Keeps a candidate root step strictly underground (`y <= collar_y`) and gently
/// deflects tips away from the walls and bottom of the soil volume.
pub(crate) fn deflect_from_soil_bounds(
    pos: Vec3,
    mut dir: Vec3,
    ds: f64,
    collar_y: f64,
    branch_side: f64,
    soil: &SoilGrid,
) -> Vec3 {
    let down = Vec3::new(0.0, -1.0, 0.0);
    let (_, _, nz) = soil.dimensions();
    let planar_2d = nz == 1;
    let margin = 0.02 * soil.cell_size();
    let soil_min = soil.origin();
    let soil_max = soil.bounds_max();

    if (pos + dir * ds).y > collar_y {
        dir.y = dir.y.min(-0.08);
        if planar_2d {
            dir.z = 0.0;
        }
        dir = dir.normalize().unwrap_or(down);
    }
    if (pos + dir * ds).y < soil_min.y + margin {
        dir.y = dir.y.max(0.0);
        if dir.x.abs() < 0.05 && dir.z.abs() < 0.05 {
            dir.x = branch_side * 0.5;
        }
        dir = dir.normalize().unwrap_or(Vec3::new(branch_side, 0.0, 0.0));
    }
    let end_x = (pos + dir * ds).x;
    if (end_x < soil_min.x + margin && dir.x < 0.0) || (end_x > soil_max.x - margin && dir.x > 0.0)
    {
        dir.x = -dir.x * 0.5;
        dir = dir.normalize().unwrap_or(down);
    }
    if !planar_2d {
        let end_z = (pos + dir * ds).z;
        if (end_z < soil_min.z + margin && dir.z < 0.0)
            || (end_z > soil_max.z - margin && dir.z > 0.0)
        {
            dir.z = -dir.z * 0.5;
            dir = dir.normalize().unwrap_or(down);
        }
    }
    dir
}

/// Computes the initial emergence direction for a new lateral root tip.
pub(crate) fn lateral_direction(
    parent_dir: Vec3,
    branch_angle_rad: f64,
    azimuth: f64,
    side: f64,
    planar_2d: bool,
    grad: Vec3,
) -> Vec3 {
    let (sa, ca) = float::sin_cos(branch_angle_rad);
    if planar_2d {
        let perp = Vec3::new(-parent_dir.y, parent_dir.x, 0.0)
            .normalize()
            .unwrap_or(Vec3::X);
        let chosen_side = if grad.x.abs() > 0.08 && side * grad.x < 0.0 {
            side * 0.75
        } else {
            side
        };
        let mut dir = (parent_dir * ca + perp * (sa * chosen_side))
            .normalize()
            .unwrap_or(Vec3::new(side * 0.7, -0.7, 0.0));
        if dir.y > -0.1 {
            dir.y = -0.15;
            dir = dir.normalize().unwrap_or(Vec3::new(side * 0.8, -0.6, 0.0));
        }
        return dir;
    }

    let ref_axis = if parent_dir.x.abs() < 0.85 {
        Vec3::X
    } else {
        Vec3::Z
    };
    let u = parent_dir.cross(ref_axis).normalize().unwrap_or(Vec3::X);
    let v = parent_dir.cross(u).normalize().unwrap_or(Vec3::Z);
    let (s_az, c_az) = float::sin_cos(azimuth);
    let radial = u * c_az + v * s_az;
    let mut dir = (parent_dir * ca + radial * sa)
        .normalize()
        .unwrap_or(Vec3::new(0.0, -1.0, 0.0));
    if dir.y > -0.1 {
        dir.y = -0.15;
        dir = dir.normalize().unwrap_or(Vec3::new(0.0, -1.0, 0.0));
    }
    dir
}

/// Advances all active root tips by one sub-step `h` (days), appending new
/// segments and spawning lateral root tips behind mature apices.
#[allow(clippy::too_many_arguments)]
pub(crate) fn advance_tips_substep(
    tips: &mut Vec<RootTip>,
    segments: &mut Vec<BranchSegment>,
    traits: &RootTraits,
    collar_y: f64,
    age_days: f64,
    h: f64,
    soil: &SoilGrid,
    rng: &mut Rng,
) {
    let planar_2d = soil.dimensions().2 == 1;
    let mut spawned = Vec::new();
    let mut seg_budget_left = MAX_ROOT_SEGMENTS.saturating_sub(segments.len());

    for tip in tips.iter_mut() {
        if !tip.alive {
            continue;
        }
        let max_life = traits.order_lifespan_days[(tip.order as usize).min(3)];
        if tip.age_days >= max_life {
            tip.alive = false;
            continue;
        }
        if seg_budget_left == 0 {
            break;
        }

        let psi = soil.water_potential_at(tip.position);
        let alpha = feddes_alpha(
            psi,
            traits.stress_onset_potential_mpa,
            traits.wilting_potential_mpa,
        );
        tip.age_days += h;
        if alpha <= 0.0 {
            continue;
        }

        let order_scale = if tip.order == 0 {
            1.0
        } else {
            float::powf(traits.lateral_elongation_ratio, f64::from(tip.order))
        };
        let ds = traits.taproot_elongation_m_per_day * order_scale * alpha * h;
        if ds <= 1.0e-12 {
            continue;
        }

        let mut grad = soil.moisture_gradient_at(tip.position);
        if planar_2d {
            grad.z = 0.0;
        }
        let steered = steer_tip_direction(tip, traits, grad, ds, planar_2d, rng);
        let new_dir =
            deflect_from_soil_bounds(tip.position, steered, ds, collar_y, tip.branch_side, soil);

        let start = tip.position;
        let end = start + new_dir * ds;
        let base_r = traits.taproot_radius_m
            * float::powf(traits.lateral_radius_ratio, f64::from(tip.order));
        let seg_id = segments.len();
        segments.push(BranchSegment {
            id: seg_id,
            parent: tip.parent_segment,
            start,
            end,
            radius: base_r,
            radius_start: base_r,
            order: tip.order,
            age_grown: float::round(age_days) as u32,
            exposure: alpha,
        });
        seg_budget_left = seg_budget_left.saturating_sub(1);

        tip.parent_segment = Some(seg_id);
        tip.position = end;
        tip.direction = new_dir;
        tip.total_axis_length += ds;
        tip.distance_since_branch += ds;

        maybe_spawn_lateral(
            tip,
            traits,
            planar_2d,
            grad,
            segments.len(),
            &mut spawned,
            rng,
        );
    }
    tips.extend(spawned);
}

fn maybe_spawn_lateral(
    tip: &mut RootTip,
    traits: &RootTraits,
    planar_2d: bool,
    grad: Vec3,
    existing_segments: usize,
    spawned: &mut Vec<RootTip>,
    rng: &mut Rng,
) {
    let spacing = traits.branching_spacing_m * (1.0 + 0.35 * f64::from(tip.order));
    if tip.order < traits.max_order
        && tip.total_axis_length >= traits.apical_zone_m + spacing
        && tip.distance_since_branch >= spacing
        && existing_segments + spawned.len() < MAX_ROOT_SEGMENTS
    {
        tip.distance_since_branch -= spacing;
        let lat_dir = lateral_direction(
            tip.direction,
            traits.branch_angle_rad,
            tip.branch_azimuth,
            tip.branch_side,
            planar_2d,
            grad,
        );
        tip.branch_azimuth += golden_angle_rad();
        tip.branch_side = -tip.branch_side;
        let child_az = rng.next_f64() * core::f64::consts::TAU;
        spawned.push(RootTip {
            parent_segment: tip.parent_segment,
            position: tip.position,
            direction: lat_dir,
            order: tip.order + 1,
            age_days: 0.0,
            total_axis_length: 0.0,
            distance_since_branch: 0.0,
            branch_azimuth: child_az,
            branch_side: tip.branch_side,
            alive: true,
        });
    }
}

/// Applies Leonardo pipe-model tapering across the root topology.
pub(crate) fn apply_pipe_radii(
    segments: &mut [BranchSegment],
    traits: &RootTraits,
    pipe_exponent: f64,
) {
    if segments.is_empty() {
        return;
    }
    let parents: Vec<Option<usize>> = segments.iter().map(|s| s.parent).collect();
    let fine_tip_r = traits.taproot_radius_m
        * float::powf(
            traits.lateral_radius_ratio,
            f64::from(traits.max_order.min(2)),
        );
    let pipe_r = compute_tree_radii(&parents, pipe_exponent, fine_tip_r);
    for (i, seg) in segments.iter_mut().enumerate() {
        let order_min_r = traits.taproot_radius_m
            * float::powf(traits.lateral_radius_ratio, f64::from(seg.order));
        seg.radius = pipe_r[i].max(order_min_r);
    }
    for i in 0..segments.len() {
        let r_start = match segments[i].parent {
            Some(p) if segments[p].order == segments[i].order => segments[p].radius,
            _ => segments[i].radius,
        };
        segments[i].radius_start = r_start;
    }
}
