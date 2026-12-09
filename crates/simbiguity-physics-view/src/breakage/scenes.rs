//! Scene builders, scenery geometry and PBR material palette for the
//! Brittle Fracture ("Things that break") demo.

use simbiguity_math::{Mat4, Vec3};
use simbiguity_physics::constraints::Ground;
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::fracture::Breakable;
use simbiguity_physics::rigid::{RigidBody, Shape};
use simbiguity_physics::World;
use simbiguity_render::{Material, MeshId, OrbitCamera, Scene};

use super::{BreakagePreset, FloorKind};

/// Number of deterministic 60 Hz steps to fast-forward each showcase preset
/// to its signature moment.
pub(crate) fn showcase_steps(preset: BreakagePreset) -> usize {
    match preset {
        BreakagePreset::GlassOnStone => 48,
        BreakagePreset::GlassOnCarpet => 58,
        BreakagePreset::PorcelainHeights => 52,
        BreakagePreset::WindowPane => 9,
        BreakagePreset::DropBench => 46,
    }
}

/// Builds the physics world and default orbit camera for `preset`.
pub(crate) fn build_world(
    preset: BreakagePreset,
    floor: FloorKind,
    drop_height: f64,
    seed: u64,
) -> Result<(World, OrbitCamera), PhysicsError> {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: floor.restitution(),
        friction: 0.65,
    });
    world.ground_material = Some(floor.material_id());

    match preset {
        BreakagePreset::GlassOnStone | BreakagePreset::GlassOnCarpet => {
            // Table top as a kinematic oak slab at y = 0.72..0.76, x = -0.80..-0.10.
            let mut table = RigidBody::new_kinematic(
                Shape::Box {
                    half_extents: Vec3::new(0.35, 0.02, 0.30),
                },
                Vec3::new(-0.45, 0.74, 0.0),
            )?;
            table.material = Some("oak");
            table.friction = 0.45;
            table.restitution = 0.2;
            world.bodies.push(table);

            // Wine glass vessel tipped off the edge of the table (h = 0.75 m).
            let mut glass = RigidBody::new_box(
                0.16,
                Vec3::new(0.045, 0.075, 0.045),
                Vec3::new(-0.08, 0.84, 0.0),
            )?
            .breakable(
                Breakable::new(seed)
                    .with_contact_radius(0.032)
                    .with_max_fragments(16),
            );
            glass.material = Some("glass");
            glass.restitution = 0.25;
            glass.friction = 0.6;
            glass.linear_velocity = Vec3::new(0.55, 0.0, 0.0);
            glass.angular_velocity = Vec3::new(0.0, 0.0, -3.2);
            world.bodies.push(glass);

            let cam = OrbitCamera {
                target: Vec3::new(0.05, 0.34, 0.0),
                distance: 1.85,
                yaw: 0.42,
                pitch: 0.32,
                fov_y: 0.68,
                ..OrbitCamera::default()
            };
            Ok((world, cam))
        }
        BreakagePreset::PorcelainHeights => {
            // Three identical glazed porcelain cups dropped from low, medium, high.
            let drops = [
                (-0.42, 0.14, seed),
                (0.0, 0.65, seed.wrapping_add(1)),
                (0.42, 1.90, seed.wrapping_add(2)),
            ];
            for (x, h, s) in drops {
                let half = Vec3::new(0.048, 0.052, 0.048);
                let mut cup = RigidBody::new_box(0.25, half, Vec3::new(x, h + half.y, 0.0))?
                    .breakable(
                        Breakable::new(s)
                            .with_contact_radius(0.042)
                            .with_max_fragments(18),
                    );
                cup.material = Some("porcelain");
                cup.restitution = 0.2;
                cup.friction = 0.5;
                world.bodies.push(cup);
            }

            let cam = OrbitCamera {
                target: Vec3::new(0.0, 0.25, 0.0),
                distance: 1.85,
                yaw: 0.25,
                pitch: 0.34,
                fov_y: 0.68,
                ..OrbitCamera::default()
            };
            Ok((world, cam))
        }
        BreakagePreset::WindowPane => {
            // Wooden window sill holding the pane upright at y = 0.42 m.
            let mut sill = RigidBody::new_kinematic(
                Shape::Box {
                    half_extents: Vec3::new(0.06, 0.025, 0.34),
                },
                Vec3::new(0.0, 0.395, 0.0),
            )?;
            sill.material = Some("oak");
            sill.friction = 0.5;
            world.bodies.push(sill);

            // Vertical thin glass window pane resting on the sill.
            let mut pane = RigidBody::new_box(
                0.42,
                Vec3::new(0.009, 0.24, 0.24),
                Vec3::new(0.0, 0.66, 0.0),
            )?
            .breakable(
                Breakable::new(seed)
                    .with_contact_radius(0.025)
                    .with_max_fragments(20),
            );
            pane.material = Some("glass");
            pane.restitution = 0.1;
            pane.friction = 0.6;
            world.bodies.push(pane);

            // Heavy steel ball launched straight through the pane's centre.
            let mut ball = RigidBody::new_sphere(0.85, 0.055, Vec3::new(-0.55, 0.68, 0.0))?;
            ball.material = Some("steel");
            ball.restitution = 0.12;
            ball.ccd = true;
            ball.linear_velocity = Vec3::new(7.2, 0.35, 0.0);
            world.bodies.push(ball);

            let cam = OrbitCamera {
                target: Vec3::new(0.14, 0.60, 0.0),
                distance: 1.95,
                yaw: 0.42,
                pitch: 0.18,
                fov_y: 0.68,
                ..OrbitCamera::default()
            };
            Ok((world, cam))
        }
        BreakagePreset::DropBench => {
            let h = drop_height;

            // Left: glass tumbler.
            let g_half = Vec3::new(0.044, 0.068, 0.044);
            let mut glass = RigidBody::new_box(0.16, g_half, Vec3::new(-0.36, h + g_half.y, 0.0))?
                .breakable(
                    Breakable::new(seed)
                        .with_contact_radius(0.032)
                        .with_max_fragments(16),
                );
            glass.material = Some("glass");
            glass.restitution = 0.25;
            glass.friction = 0.6;
            world.bodies.push(glass);

            // Centre: glazed porcelain cup.
            let p_half = Vec3::new(0.048, 0.052, 0.048);
            let mut porcelain =
                RigidBody::new_box(0.25, p_half, Vec3::new(0.0, h + p_half.y, 0.0))?.breakable(
                    Breakable::new(seed.wrapping_add(1))
                        .with_contact_radius(0.042)
                        .with_max_fragments(16),
                );
            porcelain.material = Some("porcelain");
            porcelain.restitution = 0.22;
            porcelain.friction = 0.5;
            world.bodies.push(porcelain);

            // Right: ductile brass cup (never shatters!).
            let b_half = Vec3::new(0.046, 0.055, 0.046);
            let mut brass = RigidBody::new_box(0.45, b_half, Vec3::new(0.36, h + b_half.y, 0.0))?
                .breakable(
                    Breakable::new(seed.wrapping_add(2))
                        .with_contact_radius(0.035)
                        .with_max_fragments(16),
                );
            brass.material = Some("brass");
            brass.restitution = 0.42;
            brass.friction = 0.45;
            world.bodies.push(brass);

            let cam = OrbitCamera {
                target: Vec3::new(0.0, (h * 0.35).clamp(0.22, 0.70), 0.0),
                distance: (1.55 + h * 0.55).clamp(1.65, 2.85),
                yaw: 0.28,
                pitch: 0.30,
                fov_y: 0.68,
                ..OrbitCamera::default()
            };
            Ok((world, cam))
        }
    }
}

/// Appends static decorative scenery (table legs, window frame, height posts)
/// for `preset` to `scene`.
pub(crate) fn add_preset_scenery(
    scene: &mut Scene,
    cuboid_mesh: MeshId,
    preset: BreakagePreset,
    drop_height: f64,
) {
    let oak_mat =
        simbiguity_render::catalog_material("oak", simbiguity_render::Finish::Raw, 0.0, 1)
            .with_roughness(0.58);
    match preset {
        BreakagePreset::GlassOnStone | BreakagePreset::GlassOnCarpet => {
            // Four oak table legs under the kinematic tabletop at x=-0.45, y=0..0.72.
            for &(lx, lz) in &[(-0.76, -0.25), (-0.14, -0.25), (-0.76, 0.25), (-0.14, 0.25)] {
                scene.add_node(
                    cuboid_mesh,
                    Mat4::translation(Vec3::new(lx, 0.36, lz))
                        * Mat4::scale(Vec3::new(0.045, 0.72, 0.045)),
                    oak_mat,
                );
            }
        }
        BreakagePreset::WindowPane => {
            // Left/right/top oak window frame surround around the pane.
            for &z in &[-0.275, 0.275] {
                scene.add_node(
                    cuboid_mesh,
                    Mat4::translation(Vec3::new(0.0, 0.48, z))
                        * Mat4::scale(Vec3::new(0.07, 0.96, 0.05)),
                    oak_mat,
                );
            }
            scene.add_node(
                cuboid_mesh,
                Mat4::translation(Vec3::new(0.0, 0.94, 0.0))
                    * Mat4::scale(Vec3::new(0.07, 0.05, 0.60)),
                oak_mat,
            );
        }
        BreakagePreset::PorcelainHeights => {
            // Visual height gauge posts behind each drop column.
            let post_mat = simbiguity_render::catalog_material(
                "slate",
                simbiguity_render::Finish::Raw,
                0.0,
                2,
            )
            .with_roughness(0.6);
            for &(x, h) in &[(-0.42, 0.14), (0.0, 0.65), (0.42, 1.90)] {
                scene.add_node(
                    cuboid_mesh,
                    Mat4::translation(Vec3::new(x, h * 0.5, -0.22))
                        * Mat4::scale(Vec3::new(0.02, h.max(0.04), 0.02)),
                    post_mat,
                );
            }
        }
        BreakagePreset::DropBench => {
            // Height marker rod behind the three drop columns.
            let post_mat = simbiguity_render::catalog_material(
                "slate",
                simbiguity_render::Finish::Raw,
                0.0,
                3,
            )
            .with_roughness(0.6);
            let h = drop_height;
            scene.add_node(
                cuboid_mesh,
                Mat4::translation(Vec3::new(-0.62, h * 0.5, -0.18))
                    * Mat4::scale(Vec3::new(0.018, h, 0.018)),
                post_mat,
            );
            scene.add_node(
                cuboid_mesh,
                Mat4::translation(Vec3::new(0.0, h, -0.18))
                    * Mat4::scale(Vec3::new(1.26, 0.014, 0.014)),
                post_mat,
            );
        }
    }
}

/// PBR render look for a body's catalog material id.
pub(crate) fn body_render_material(id: Option<&str>) -> Material {
    use simbiguity_render::{catalog_material, Finish};
    match id {
        Some("glass") => catalog_material("glass", Finish::Raw, 0.0, 0)
            .with_transmission(0.0)
            .with_tint([0.70, 0.92, 0.96])
            .with_roughness(0.08),
        Some("porcelain") => {
            catalog_material("porcelain", Finish::Raw, 0.0, 0).with_roughness(0.14)
        }
        Some("brass") => catalog_material("brass", Finish::Polished, 0.0, 0).with_roughness(0.22),
        Some("steel") => catalog_material("steel", Finish::Raw, 0.0, 0).with_roughness(0.28),
        Some("oak") => catalog_material("oak", Finish::Raw, 0.0, 0).with_roughness(0.56),
        Some(other) => catalog_material(other, Finish::Raw, 0.0, 0),
        None => catalog_material("concrete", Finish::Raw, 0.0, 0).with_roughness(0.50),
    }
}
