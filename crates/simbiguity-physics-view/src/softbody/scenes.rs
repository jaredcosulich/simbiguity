//! Scene builders and rigid-body surface materials for the Soft Bodies demo.

use alloc::vec::Vec;

use simbiguity_geometry::TetMesh;
use simbiguity_math::{Quat, Vec3};
use simbiguity_physics::constraints::Ground;
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::rigid::{RigidBody, Shape};
use simbiguity_physics::{HandSettings, SoftBody, SoftBodyMaterial, World};
use simbiguity_render::{Material, OrbitCamera};

use super::SoftBodyPreset;

/// Returns the PBR material for rigid body `body_index` in `preset`.
pub(crate) fn rigid_material_for(preset: SoftBodyPreset, body_index: usize) -> Material {
    use simbiguity_render::{catalog_material, Finish};
    match preset {
        SoftBodyPreset::CushionDented | SoftBodyPreset::CushionRecover => {
            if body_index == 0 {
                // Wooden table top.
                catalog_material("oak", Finish::Raw, 0.0, 1).with_roughness(0.62)
            } else {
                // Hand-held smooth sphere presser.
                catalog_material("skin", Finish::Raw, 0.0, 2).with_roughness(0.45)
            }
        }
        SoftBodyPreset::WireBent => {
            if body_index == 0 {
                // Cast-iron clamp vice.
                catalog_material("cast-iron", Finish::Raw, 0.0, 3).with_roughness(0.55)
            } else {
                // Brass bending lever bar.
                catalog_material("brass", Finish::Polished, 0.0, 4).with_roughness(0.28)
            }
        }
        SoftBodyPreset::Shelf => {
            if body_index == 0 {
                // Oak shelf.
                catalog_material("oak", Finish::Raw, 0.0, 5).with_roughness(0.60)
            } else {
                // Rigid wooden crate beside the soft block.
                catalog_material("pine", Finish::Raw, 0.0, 6).with_roughness(0.55)
            }
        }
        _ => catalog_material("concrete", Finish::Raw, 0.0, 7).with_roughness(0.6),
    }
}

/// Scene 1: Rubber ball bouncing onto a hard floor, visibly squashing on impact.
pub(crate) fn build_ball_scene(
) -> Result<(World, Vec<Material>, OrbitCamera, f64, f64), PhysicsError> {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.2,
        friction: 0.8,
    });

    let radius = 0.18;
    // Spherified cube (subdivisions = 3 -> 1,080 tets, 432 smooth seam-free boundary triangles).
    let tet_mesh = TetMesh::sphere(radius, 3).map_err(|_| PhysicsError::InvalidMesh)?;

    // Soft elastomer rubber (ν = 0.49 preserves volume while squashing dramatically).
    let mat = SoftBodyMaterial::new(1100.0, 140_000.0, 0.49, 0.04, None)?;
    let mut ball = SoftBody::new(tet_mesh, mat)?;
    ball.translate(Vec3::new(0.0, 0.72, 0.0));
    ball.substeps = 8;
    ball.iterations = 1;
    ball.damping = 0.25;
    ball.thickness = 0.002;
    world.add_soft_body(ball);

    let cam = OrbitCamera {
        target: Vec3::new(0.0, 0.32, 0.0),
        yaw: 0.42,
        pitch: 0.24,
        distance: 1.55,
        ..OrbitCamera::default()
    };
    let ball_mat =
        simbiguity_render::catalog_material("lacquer", simbiguity_render::Finish::Raw, 0.0, 8)
            .with_tint([0.95, 0.18, 0.15])
            .with_roughness(0.42);
    Ok((world, alloc::vec![ball_mat], cam, radius * 2.0, 0.0))
}

/// Scene 2: Soft foam cushion pressed by a hand-held rigid presser (hands engine).
pub(crate) fn build_cushion_scene(
) -> Result<(World, Vec<Material>, OrbitCamera, f64, f64), PhysicsError> {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.1,
        friction: 0.6,
    });

    // Rigid table at y = 0.72.
    let table_top = 0.72;
    world.bodies.push(RigidBody::new_kinematic(
        Shape::Box {
            half_extents: Vec3::new(0.55, 0.025, 0.42),
        },
        Vec3::new(0.0, table_top - 0.025, 0.0),
    )?);

    // Hand-held presser sphere (body index 1).
    let presser_r = 0.072;
    let presser_start = Vec3::new(0.0, table_top + 0.18 + presser_r + 0.02, 0.0);
    let mut presser = RigidBody::new_sphere(0.8, presser_r, presser_start)?;
    presser.friction = 0.4;
    let presser_id = world.add_body(presser);

    // Attach a real hand from the hands engine to drive the presser.
    let settings = HandSettings {
        reach: 10.0,
        precision_reach: 10.0,
        ..HandSettings::TWO_HANDS
    };
    let hand_id = world.add_hand(settings, presser_start)?;
    world.grab(hand_id, presser_id, presser_start)?;

    // Soft upholstery foam cushion sitting on the table.
    let half = Vec3::new(0.24, 0.09, 0.20);
    let tet_mesh = TetMesh::box_grid(half, 6, 3, 5).map_err(|_| PhysicsError::InvalidMesh)?;
    let mat = SoftBodyMaterial::new(140.0, 22_000.0, 0.36, 0.15, None)?;
    let mut cushion = SoftBody::new(tet_mesh, mat)?;
    cushion.translate(Vec3::new(0.0, table_top + half.y + 0.002, 0.0));
    cushion.substeps = 10;
    cushion.iterations = 2;
    cushion.damping = 4.5;
    cushion.thickness = 0.003;
    // Pin bottom corners lightly so the cushion stays centred on the table.
    for i in 0..cushion.rest_positions.len() {
        let p = cushion.rest_positions[i];
        if p.y <= table_top + 0.008 && p.x.abs() > 0.20 && p.z.abs() > 0.16 {
            cushion.pin(i)?;
        }
    }
    let baseline_top = table_top + 2.0 * half.y;
    world.add_soft_body(cushion);

    let cam = OrbitCamera {
        target: Vec3::new(0.0, table_top + 0.12, 0.0),
        yaw: 0.55,
        pitch: 0.44,
        distance: 1.15,
        ..OrbitCamera::default()
    };
    let cushion_mat =
        simbiguity_render::catalog_material("cotton", simbiguity_render::Finish::Raw, 0.0, 9)
            .with_tint([0.25, 0.55, 0.85])
            .with_roughness(0.85);
    Ok((world, alloc::vec![cushion_mat], cam, baseline_top, 0.0))
}

/// Scene 3: Copper wire (plastic yield) beside a spring-steel rod (elastic).
pub(crate) fn build_wire_scene(
) -> Result<(World, Vec<Material>, OrbitCamera, f64, f64), PhysicsError> {
    let mut world = World::new();
    world.gravity.acceleration = Vec3::ZERO;

    let rod_y = 0.54;
    let rod_len = 0.34;
    let rod_r = 0.012;

    // Clamp vice holding both rods flush at x = 0 (body index 0).
    world.bodies.push(RigidBody::new_kinematic(
        Shape::Box {
            half_extents: Vec3::new(0.04, 0.075, 0.16),
        },
        Vec3::new(-0.042, rod_y, 0.0),
    )?);

    // Smooth kinematic brass roller (capsule oriented along Z, r = 0.035) over both rods at x = 0.27.
    let mut roller = RigidBody::new_kinematic(
        Shape::Capsule {
            half_height: 0.14,
            r: 0.035,
        },
        Vec3::new(0.27, rod_y + rod_r + 0.043, 0.0),
    )?;
    roller.orientation = Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2);
    roller.friction = 0.02;
    world.bodies.push(roller);

    // Copper wire (front, z = +0.075): exact catalog copper yield strain ε_y = 70 MPa / 117 GPa.
    let copper_ratio = 70.0e6 / 117.0e9;
    let e_sim = 6.0e6;
    let mut copper_mat =
        SoftBodyMaterial::new(8933.0, e_sim, 0.34, 0.02, Some(e_sim * copper_ratio))?;
    copper_mat.max_plastic_strain = 0.15;
    let mut copper = SoftBody::new(
        TetMesh::rod(rod_len, rod_r, 10).map_err(|_| PhysicsError::InvalidMesh)?,
        copper_mat,
    )?;
    copper.translate(Vec3::new(0.0, rod_y, 0.075));
    copper.substeps = 12;
    copper.iterations = 1;
    copper.damping = 5.0;
    copper.thickness = 0.002;
    for i in 0..copper.rest_positions.len() {
        if copper.rest_positions[i].x <= 0.015 {
            copper.pin(i)?;
        }
    }
    world.add_soft_body(copper);

    // Spring-steel rod (back, z = -0.075): yield strength far above the bend strain,
    // so it stays elastic and springs straight back when the lever lifts.
    let steel_mat =
        SoftBodyMaterial::new(7854.0, e_sim * 1.71, 0.30, 0.005, Some(e_sim * 1.71 * 0.25))?;
    let mut steel = SoftBody::new(
        TetMesh::rod(rod_len, rod_r, 10).map_err(|_| PhysicsError::InvalidMesh)?,
        steel_mat,
    )?;
    steel.translate(Vec3::new(0.0, rod_y, -0.075));
    steel.substeps = 12;
    steel.iterations = 1;
    steel.damping = 5.0;
    steel.thickness = 0.002;
    for i in 0..steel.rest_positions.len() {
        if steel.rest_positions[i].x <= 0.015 {
            steel.pin(i)?;
        }
    }
    world.add_soft_body(steel);

    let cam = OrbitCamera {
        target: Vec3::new(0.15, rod_y - 0.03, 0.0),
        yaw: 0.36,
        pitch: 0.30,
        distance: 0.85,
        ..OrbitCamera::default()
    };
    let copper_look =
        simbiguity_render::catalog_material("copper", simbiguity_render::Finish::Polished, 0.0, 10)
            .with_roughness(0.28);
    let steel_look =
        simbiguity_render::catalog_material("steel", simbiguity_render::Finish::Polished, 0.0, 11)
            .with_roughness(0.32);
    Ok((
        world,
        alloc::vec![copper_look, steel_look],
        cam,
        rod_y,
        rod_y,
    ))
}

/// Scene 4: Soft rubber block resting on a rigid wooden shelf next to a rigid box.
pub(crate) fn build_shelf_scene(
) -> Result<(World, Vec<Material>, OrbitCamera, f64, f64), PhysicsError> {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.1,
        friction: 0.6,
    });

    let shelf_top = 0.52;
    // Rigid shelf (body index 0).
    world.bodies.push(RigidBody::new_kinematic(
        Shape::Box {
            half_extents: Vec3::new(0.45, 0.02, 0.22),
        },
        Vec3::new(0.0, shelf_top - 0.02, 0.0),
    )?);

    // Rigid box on the right side of the shelf (body index 1).
    let half = Vec3::new(0.10, 0.10, 0.10);
    let mut rigid_box =
        RigidBody::new_box(1.1, half, Vec3::new(0.18, shelf_top + half.y + 0.001, 0.0))?;
    rigid_box.friction = 0.6;
    world.bodies.push(rigid_box);

    // Soft rubber block on the left side of the shelf.
    let tet_mesh = TetMesh::box_grid(half, 3, 3, 3).map_err(|_| PhysicsError::InvalidMesh)?;
    let mat = SoftBodyMaterial::new(1100.0, 14_000.0, 0.48, 0.12, None)?;
    let mut block = SoftBody::new(tet_mesh, mat)?;
    block.translate(Vec3::new(-0.18, shelf_top + half.y + 0.04, 0.0));
    block.substeps = 12;
    block.iterations = 2;
    block.damping = 3.0;
    block.thickness = 0.002;
    world.add_soft_body(block);

    let cam = OrbitCamera {
        target: Vec3::new(0.0, shelf_top + 0.10, 0.0),
        yaw: 0.32,
        pitch: 0.30,
        distance: 1.15,
        ..OrbitCamera::default()
    };
    let soft_mat =
        simbiguity_render::catalog_material("lacquer", simbiguity_render::Finish::Raw, 0.0, 12)
            .with_tint([0.92, 0.28, 0.32])
            .with_roughness(0.55);
    Ok((world, alloc::vec![soft_mat], cam, half.y * 2.0, 0.0))
}
