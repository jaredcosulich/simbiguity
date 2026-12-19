//! Persistent dynamic scene nodes and heavy-moment spawning for the Smoothness
//! demo: pendulum rod, bob, and falling books are registered once in [`Scene`]
//! with per-node [`simbiguity_render::StepTransforms`], updated after each
//! fixed step, and interpolated in place by [`Scene::interpolate`] (which also
//! writes each node's previous-frame transform for `Program::Velocity`).

use alloc::vec::Vec;

use simbiguity_geometry::Transform;
use simbiguity_math::{Quat, Vec3};
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::rigid::RigidBody;
use simbiguity_physics::World;
use simbiguity_render::{LightSource, NodeId, Scene};

use super::staircase::line_pose;
use super::{Meshes, BOOKS, LAMPS};

/// Dynamic node handles owned by [`super::Smooth`] inside its [`Scene`].
pub(super) struct DynamicNodes {
    pub(super) rod: NodeId,
    pub(super) bob: NodeId,
    pub(super) books: Vec<NodeId>,
}

/// Computes the bob's TRS pose at `position`.
fn bob_pose(position: Vec3) -> Transform {
    Transform {
        position,
        rotation: Quat::IDENTITY,
        scale: Vec3::new(0.12, 0.12, 0.12),
    }
}

/// Computes a rigid-body book's TRS pose.
fn book_pose(body: &RigidBody) -> Transform {
    Transform {
        position: body.position,
        rotation: body.orientation,
        scale: body.shape.half_extents() * 2.0,
    }
}

/// Adds the persistent pendulum rod and bob nodes to `scene`, initialised at
/// rest with their starting fixed-step poses.
pub(super) fn add_pendulum_nodes(
    scene: &mut Scene,
    world: &World,
    meshes: &Meshes,
) -> DynamicNodes {
    let pivot = world.particles[0].position;
    let bob = world.particles[1].position;
    let rod_pose = line_pose(pivot, bob, 0.012);
    let bob_tf = bob_pose(bob);

    let rod = scene.add_node(
        meshes.rod,
        rod_pose.to_mat4(),
        simbiguity_render::catalog_material("cast-iron", simbiguity_render::Finish::Raw, 0.0, 2)
            .with_roughness(0.4),
    );
    scene.reset_node_pose(rod, rod_pose);

    let brass =
        simbiguity_render::catalog_material("brass", simbiguity_render::Finish::Polished, 0.0, 1)
            .with_roughness(0.25);
    let bob_id = scene.add_node(meshes.bob, bob_tf.to_mat4(), brass);
    scene.reset_node_pose(bob_id, bob_tf);

    DynamicNodes {
        rod,
        bob: bob_id,
        books: Vec::new(),
    }
}

/// Spawns the 14 falling rigid-body books and their persistent scene nodes.
fn spawn_books(
    world: &mut World,
    scene: &mut Scene,
    meshes: &Meshes,
    dynamic: &mut DynamicNodes,
) -> Result<(), PhysicsError> {
    let covers = [
        [0.55, 0.12, 0.1],
        [0.1, 0.25, 0.45],
        [0.2, 0.4, 0.2],
        [0.6, 0.5, 0.3],
    ];
    dynamic.books.reserve(BOOKS);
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
        let pose = book_pose(&b);
        let id = scene.add_node(
            meshes.cuboid,
            pose.to_mat4(),
            simbiguity_render::catalog_material(
                if i % 2 == 0 { "linen" } else { "leather" },
                simbiguity_render::Finish::Raw,
                0.0,
                i as u64 + 1,
            )
            .with_tint(covers[i % covers.len()])
            .with_roughness(0.7),
        );
        scene.reset_node_pose(id, pose);
        dynamic.books.push(id);
        world.bodies.push(b);
    }
    Ok(())
}

/// Switches on the 7 point lamps overhead for the heavy moment.
fn spawn_lamps(scene: &mut Scene) {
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
}

/// Spawns the 14 falling books (both physics bodies and persistent scene nodes)
/// and 7 lamps for [`super::Smooth::heavy_moment`].
pub(super) fn spawn_heavy_moment(
    world: &mut World,
    scene: &mut Scene,
    meshes: &Meshes,
    dynamic: &mut DynamicNodes,
) -> Result<(), PhysicsError> {
    spawn_books(world, scene, meshes, dynamic)?;
    spawn_lamps(scene);
    Ok(())
}

/// Writes the latest fixed-step poses of the pendulum rod, bob, and any
/// spawned books into their persistent [`Scene`] nodes after `world.step(dt)`.
pub(super) fn sync_step_poses(scene: &mut Scene, world: &World, dynamic: &DynamicNodes) {
    let pivot = world.particles[0].position;
    let bob = world.particles[1].position;
    scene.set_node_pose(dynamic.rod, line_pose(pivot, bob, 0.012));
    scene.set_node_pose(dynamic.bob, bob_pose(bob));
    for (&id, body) in dynamic.books.iter().zip(world.bodies.iter()) {
        scene.set_node_pose(id, book_pose(body));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::Mesh;

    fn test_setup() -> (World, Scene, Meshes) {
        let mut world = World::new();
        world
            .add_particle(1.0, Vec3::new(0.0, 2.0, 0.0), true)
            .unwrap();
        world
            .add_particle(1.0, Vec3::new(1.0, 1.0, 0.0), false)
            .unwrap();
        let mut scene = Scene::new();
        let meshes = Meshes {
            cuboid: scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0))),
            rod: scene.add_mesh(Mesh::cylinder(1.0, 1.0, 6)),
            bob: scene.add_mesh(Mesh::sphere(1.0, 4, 6)),
        };
        (world, scene, meshes)
    }

    /// `bob_pose` and `book_pose` map particle and rigid-body states to TRS
    /// transforms with matching position, orientation, and full box extents.
    #[test]
    fn bob_and_book_poses_match_body_geometry() {
        let p = Vec3::new(1.5, 2.5, -0.5);
        let bp = bob_pose(p);
        assert_eq!(bp.position, p);
        assert_eq!(bp.rotation, Quat::IDENTITY);
        assert_eq!(bp.scale, Vec3::new(0.12, 0.12, 0.12));

        let mut body =
            RigidBody::new_box(1.0, Vec3::new(0.1, 0.02, 0.08), Vec3::new(-1.0, 1.2, 0.4)).unwrap();
        body.orientation = Quat::from_axis_angle(Vec3::Z, 0.5);
        let kp = book_pose(&body);
        assert_eq!(kp.position, body.position);
        assert_eq!(kp.rotation, body.orientation);
        assert!((kp.scale - Vec3::new(0.2, 0.04, 0.16)).length() < 1e-12);
    }

    /// `add_pendulum_nodes` creates two persistent tracked nodes at rest, and
    /// `sync_step_poses` updates their current step poses after `begin_step`
    /// so `Scene::interpolate` smoothly blends between fixed steps.
    #[test]
    fn add_pendulum_nodes_and_sync_step_poses_interpolate_cleanly() {
        let (mut world, mut scene, meshes) = test_setup();
        let dyn_nodes = add_pendulum_nodes(&mut scene, &world, &meshes);
        assert_eq!(scene.nodes.len(), 2);
        assert!(scene.node(dyn_nodes.rod).step_transforms.is_some());
        assert!(scene.node(dyn_nodes.bob).step_transforms.is_some());
        assert_eq!(scene.node(dyn_nodes.bob).prev_transform, None);

        scene.begin_step();
        world.particles[1].position = Vec3::new(3.0, 1.0, 0.0);
        sync_step_poses(&mut scene, &world, &dyn_nodes);
        scene.interpolate(0.5);

        let bob_node = scene.node(dyn_nodes.bob);
        assert!((bob_node.transform.m[12] - 2.0).abs() < 1e-12);
        assert!((bob_node.prev_transform.unwrap().m[12] - 1.0).abs() < 1e-12);
    }

    /// `spawn_books`, `spawn_lamps`, and `spawn_heavy_moment` add the exact
    /// counts of tracked book nodes, physics bodies, and point lights.
    #[test]
    fn spawn_heavy_moment_adds_books_and_lamps() {
        let (mut world, mut scene, meshes) = test_setup();
        let mut dyn_nodes = add_pendulum_nodes(&mut scene, &world, &meshes);
        let base_nodes = scene.nodes.len();
        let base_lights = scene.lights.len();

        spawn_heavy_moment(&mut world, &mut scene, &meshes, &mut dyn_nodes).unwrap();
        assert_eq!(world.bodies.len(), BOOKS);
        assert_eq!(dyn_nodes.books.len(), BOOKS);
        assert_eq!(scene.nodes.len(), base_nodes + BOOKS);
        assert_eq!(scene.lights.len(), base_lights + LAMPS);
        for &id in &dyn_nodes.books {
            assert!(scene.node(id).step_transforms.is_some());
            assert_eq!(scene.node(id).prev_transform, None);
        }
    }
}
