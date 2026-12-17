//! Dynamic scene nodes and heavy-moment spawning for the Smoothness demo:
//! per-frame pendulum & falling-book placement with exact `prev_transform`
//! attachments so `Program::Velocity` emits accurate per-pixel motion vectors.

use alloc::vec::Vec;

use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::rigid::RigidBody;
use simbiguity_physics::World;
use simbiguity_render::{LightSource, Scene};

use super::staircase::line;
use super::{mix, Meshes, BOOKS, LAMPS};

/// Spawns the 14 falling books and 7 lamps for [`super::Smooth::heavy_moment`].
pub(super) fn spawn_heavy_moment(world: &mut World, scene: &mut Scene) -> Result<(), PhysicsError> {
    for i in 0..BOOKS {
        let x = -2.2 + 0.16 * i as f64;
        let mut b = RigidBody::new_box(
            0.6,
            Vec3::new(0.11, 0.015 + 0.004 * (i % 3) as f64, 0.075),
            Vec3::new(x, 1.7 + 0.05 * (i % 4) as f64, 1.5),
        )?;
        b.orientation = Quat::from_axis_angle(
            Vec3::new(0.3, 0.2, 1.0).normalize().unwrap_or(Vec3::Z),
            0.2 * i as f64,
        );
        b.restitution = 0.2;
        b.friction = 0.6;
        world.bodies.push(b);
    }
    let palette = [[1.0, 0.8, 0.58], [1.0, 0.7, 0.45], [0.95, 0.85, 0.7]];
    for i in 0..LAMPS {
        let t = i as f64 / (LAMPS - 1) as f64;
        scene.lights.push(LightSource::Point {
            position: Vec3::new(-2.0 + 4.6 * t, 2.2 + 0.4 * t, -0.6 + 1.8 * (i % 2) as f64),
            lumens: 900.0,
            range: 6.0,
            color: palette[i % palette.len()],
        });
    }
    Ok(())
}

/// Replaces the moving nodes (rod, bob, books) in `scene` with their interpolated
/// transforms at `alpha`, attaching each node's previous-frame transform from
/// `prev_transforms` so `Program::Velocity` emits exact per-pixel motion vectors.
#[allow(clippy::too_many_arguments)]
pub(super) fn place_dynamic_nodes(
    scene: &mut Scene,
    world: &World,
    meshes: &Meshes,
    statics: usize,
    bob: Vec3,
    alpha: f64,
    previous_bodies: &[(Vec3, Quat)],
    prev_transforms: &mut Vec<Mat4>,
) {
    scene.nodes.truncate(statics);
    let pivot = world.particles[0].position;
    let brass =
        simbiguity_render::catalog_material("brass", simbiguity_render::Finish::Polished, 0.0, 1)
            .with_roughness(0.25);
    let rod = line(pivot, bob, 0.012);
    let bob_xform = Mat4::translation(bob) * Mat4::scale(Vec3::new(0.12, 0.12, 0.12));
    let mut next_transforms = Vec::with_capacity(2 + world.bodies.len());

    let rod_id = scene.add_node(
        meshes.rod,
        rod,
        simbiguity_render::catalog_material("cast-iron", simbiguity_render::Finish::Raw, 0.0, 2)
            .with_roughness(0.4),
    );
    scene.nodes[rod_id.0].prev_transform = Some(prev_transforms.first().copied().unwrap_or(rod));
    next_transforms.push(rod);

    let bob_id = scene.add_node(meshes.bob, bob_xform, brass);
    scene.nodes[bob_id.0].prev_transform =
        Some(prev_transforms.get(1).copied().unwrap_or(bob_xform));
    next_transforms.push(bob_xform);

    let covers = [
        [0.55, 0.12, 0.1],
        [0.1, 0.25, 0.45],
        [0.2, 0.4, 0.2],
        [0.6, 0.5, 0.3],
    ];
    let same = previous_bodies.len() == world.bodies.len();
    for (i, b) in world.bodies.iter().enumerate() {
        let (pos, rot) = match (same, previous_bodies.get(i)) {
            (true, Some(&(p, q))) => (mix(p, b.position, alpha), q.slerp(b.orientation, alpha)),
            _ => (b.position, b.orientation),
        };
        let size = b.shape.half_extents() * 2.0;
        let xform = Mat4::translation(pos) * Mat4::rotation(rot) * Mat4::scale(size);
        let id = scene.add_node(
            meshes.cuboid,
            xform,
            simbiguity_render::catalog_material(
                if i % 2 == 0 { "linen" } else { "leather" },
                simbiguity_render::Finish::Raw,
                0.0,
                i as u64 + 1,
            )
            .with_tint(covers[i % covers.len()])
            .with_roughness(0.7),
        );
        scene.nodes[id.0].prev_transform =
            Some(prev_transforms.get(2 + i).copied().unwrap_or(xform));
        next_transforms.push(xform);
    }
    *prev_transforms = next_transforms;
}
