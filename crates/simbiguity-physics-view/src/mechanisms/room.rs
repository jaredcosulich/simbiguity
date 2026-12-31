//! Building the Mechanisms room: its bodies and joints ([`build_world`]),
//! its still scenery ([`build_scene`]) and, every frame, the moving parts
//! placed where the physics has put them ([`Mechanisms::place_dynamic`]).

use simbiguity_geometry::Aabb;
use simbiguity_math::float::acos;
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::joints::{Joint, JointLimit};
use simbiguity_physics::rigid::RigidBody;
use simbiguity_physics::{BodyId, Pulley, Rope, World};
use simbiguity_props::RoomPreset;
use simbiguity_render::{LightSource, Look, Material, Mesh, MeshId, Scene};

use crate::room_kit::{place_room_preset, resolve_kit_material};

use super::{
    closer_damping, Mechanisms, ATWOOD_HEAVY, ATWOOD_HEAVY_MASS, ATWOOD_LIGHT, ATWOOD_LIGHT_MASS,
    ATWOOD_TRAVEL, CLOSER_STIFFNESS, DOOR, DOOR_HALF, DOOR_HINGE, DOOR_MASS, DOOR_OPEN_MAX_DEG,
    DRAWER, DRAWER_AT, DRAWER_DAMPING, DRAWER_HALF, DRAWER_TRAVEL, LAMP, LAMP_ANCHOR, LAMP_CORD,
    LAMP_RADIUS, LEVER, LEVER_HALF, LEVER_PIVOT, LEVER_SPEED, LEVER_THROW_DEG, LEVER_TORQUE, SASH,
    SASH_MASS, SASH_TRAVEL, SASH_WEIGHT_L, SASH_WEIGHT_MASS, SASH_WEIGHT_R, TACKLE_CRATE,
    TACKLE_CRATE_MASS, TACKLE_HAUL, TACKLE_HAUL_MASS,
};

/// The two shapes everything in the room is drawn from.
pub(super) struct Meshes {
    pub(super) cuboid: MeshId,
    pub(super) ball: MeshId,
}

/// The room's physics, at rest: the four bodies (door, drawer, lever,
/// lamp, numbered [`DOOR`] … [`LAMP`]) and a joint for each, numbered the
/// same. Returns the world and the door's normal stops (what unlocking
/// restores).
pub(super) fn build_world() -> Result<(World, JointLimit), PhysicsError> {
    let mut world = World::new();
    world.rigid.sleep = true;

    // Door, hinged at its left edge.
    let door = RigidBody::new_box(
        DOOR_MASS,
        DOOR_HALF,
        DOOR_HINGE + Vec3::new(DOOR_HALF.x, 0.0, 0.0),
    )?;
    world.bodies.push(door);
    // Drawer.
    world
        .bodies
        .push(RigidBody::new_box(5.0, DRAWER_HALF, DRAWER_AT)?);
    // Lever, built upright (angle zero), then turned to its left stop.
    world.bodies.push(RigidBody::new_box(
        1.5,
        LEVER_HALF,
        LEVER_PIVOT + Vec3::new(0.0, LEVER_HALF.y, 0.0),
    )?);
    // Lamp: the shade, hanging below its anchor.
    world.bodies.push(RigidBody::new_sphere(
        1.2,
        LAMP_RADIUS,
        LAMP_ANCHOR - Vec3::new(0.0, LAMP_CORD, 0.0),
    )?);

    let door_limit = JointLimit {
        lower: 0.0,
        upper: DOOR_OPEN_MAX_DEG.to_radians(),
    };
    let hinge = Joint::hinge(&world.bodies, None, BodyId(DOOR), DOOR_HINGE, Vec3::Y)?
        .with_limit(door_limit.lower, door_limit.upper)?
        .with_spring(CLOSER_STIFFNESS, closer_damping(), 0.0)?;
    world.add_joint(hinge)?;
    let front = DRAWER_AT + Vec3::new(0.0, 0.0, DRAWER_HALF.z);
    let slider = Joint::slider(&world.bodies, None, BodyId(DRAWER), front, Vec3::Z)?
        .with_limit(0.0, DRAWER_TRAVEL)?
        .with_spring(0.0, DRAWER_DAMPING, 0.0)?;
    world.add_joint(slider)?;
    let throw = LEVER_THROW_DEG.to_radians();
    let lever = Joint::hinge(&world.bodies, None, BodyId(LEVER), LEVER_PIVOT, Vec3::Z)?
        .with_limit(-throw, throw)?
        .with_motor(LEVER_SPEED, LEVER_TORQUE)?;
    world.add_joint(lever)?;
    let lamp = Joint::ball(&world.bodies, None, BodyId(LAMP), LAMP_ANCHOR)?;
    world.add_joint(lamp)?;
    // Turn the lever onto its left stop (the joint measures from
    // upright, so it now reads +40°) and set its motor holding it there.
    let q = Quat::from_axis_angle(Vec3::Z, throw);
    let lever_body = &mut world.bodies[LEVER];
    lever_body.orientation = q;
    lever_body.position = LEVER_PIVOT + q.rotate(Vec3::new(0.0, LEVER_HALF.y, 0.0));
    add_rope_mechanisms(&mut world)?;
    Ok((world, door_limit))
}

fn add_rope_mechanisms(world: &mut World) -> Result<(), PhysicsError> {
    let mut add_slider = |mass, half, at, low, high, damp| -> Result<BodyId, PhysicsError> {
        let idx = world.add_body(RigidBody::new_box(mass, half, at)?);
        let j = Joint::slider(&world.bodies, None, idx, at, Vec3::Y)?
            .with_limit(low, high)?
            .with_spring(0.0, damp, 0.0)?;
        world.add_joint(j)?;
        Ok(idx)
    };
    add_slider(
        ATWOOD_HEAVY_MASS,
        Vec3::new(0.06, 0.08, 0.06),
        Vec3::new(-1.22, 1.85, -1.9),
        -ATWOOD_TRAVEL,
        0.0,
        0.0,
    )?;
    add_slider(
        ATWOOD_LIGHT_MASS,
        Vec3::new(0.05, 0.06, 0.05),
        Vec3::new(-0.98, 1.30, -1.9),
        0.0,
        ATWOOD_TRAVEL,
        0.0,
    )?;
    add_slider(
        SASH_MASS,
        Vec3::new(0.32, 0.24, 0.025),
        Vec3::new(0.15, 1.25, -2.35),
        0.0,
        SASH_TRAVEL,
        12.0,
    )?;
    add_slider(
        SASH_WEIGHT_MASS,
        Vec3::new(0.035, 0.11, 0.035),
        Vec3::new(-0.26, 1.65, -2.35),
        -0.45,
        0.10,
        0.0,
    )?;
    add_slider(
        SASH_WEIGHT_MASS,
        Vec3::new(0.035, 0.11, 0.035),
        Vec3::new(0.56, 1.65, -2.35),
        -0.45,
        0.10,
        0.0,
    )?;
    add_slider(
        TACKLE_CRATE_MASS,
        Vec3::new(0.20, 0.18, 0.20),
        Vec3::new(1.65, 0.55, -1.55),
        -0.15,
        0.45,
        8.0,
    )?;
    add_slider(
        TACKLE_HAUL_MASS,
        Vec3::new(0.06, 0.10, 0.06),
        Vec3::new(2.05, 1.55, -1.55),
        -1.10,
        0.30,
        0.0,
    )?;

    let atwood = Rope::between(
        &world.bodies,
        BodyId(ATWOOD_HEAVY),
        Vec3::new(-1.22, 1.93, -1.9),
        BodyId(ATWOOD_LIGHT),
        Vec3::new(-0.98, 1.36, -1.9),
    )?
    .with_pulleys([
        Pulley::fixed(Vec3::new(-1.22, 2.35, -1.9))?,
        Pulley::fixed(Vec3::new(-0.98, 2.35, -1.9))?,
    ])?;
    world.add_rope(atwood)?;

    for (weight, sx, wx) in [(SASH_WEIGHT_L, -0.17, -0.26), (SASH_WEIGHT_R, 0.47, 0.56)] {
        let cord = Rope::between(
            &world.bodies,
            BodyId(SASH),
            Vec3::new(sx, 1.49, -2.35),
            BodyId(weight),
            Vec3::new(wx, 1.76, -2.35),
        )?
        .with_pulleys([
            Pulley::fixed(Vec3::new(sx, 2.15, -2.35))?,
            Pulley::fixed(Vec3::new(wx, 2.15, -2.35))?,
        ])?
        .with_breaking_tension(300.0)?;
        world.add_rope(cord)?;
    }

    let p0 = Pulley::on_body(
        &world.bodies,
        BodyId(TACKLE_CRATE),
        Vec3::new(1.59, 0.78, -1.55),
    )?;
    let p1 = Pulley::fixed(Vec3::new(1.63, 2.20, -1.55))?;
    let p2 = Pulley::on_body(
        &world.bodies,
        BodyId(TACKLE_CRATE),
        Vec3::new(1.67, 0.78, -1.55),
    )?;
    let p3 = Pulley::fixed(Vec3::new(1.71, 2.20, -1.55))?;
    let p4 = Pulley::fixed(Vec3::new(2.05, 2.20, -1.55))?;
    let tackle = Rope::new(
        &world.bodies,
        None,
        Vec3::new(1.59, 2.20, -1.55),
        Some(BodyId(TACKLE_HAUL)),
        Vec3::new(2.05, 1.65, -1.55),
    )?
    .with_pulleys([p0, p1, p2, p3, p4])?;
    world.add_rope(tackle)?;
    Ok(())
}

/// The still scene: the room's scenery, sunlight through a window and
/// some ambient light. Returns it with its meshes and the number of
/// still nodes (the moving parts are added after them each frame).
pub(super) fn build_scene() -> (Scene, Meshes, usize) {
    let mut scene = Scene::new();
    let meshes = Meshes {
        cuboid: scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0))),
        ball: scene.add_mesh(Mesh::sphere(1.0, 16, 24)),
    };
    build_room(&mut scene, &meshes);
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(0.3, 1.0, 0.8).normalize().unwrap_or(Vec3::Y),
        lux: 240.0,
        color: [0.9, 0.95, 1.0],
    });
    scene.ambient_lux = 85.0;
    scene.ev100 = 7.5;
    scene.clear = [0.04, 0.045, 0.05, 1.0];
    Look::realistic().apply_to_scene(&mut scene);
    let statics = scene.nodes.len();
    (scene, meshes, statics)
}

impl Mechanisms {
    /// Replaces the moving nodes (door, drawer, lever, lamp) and the
    /// lamp's light with where they are now.
    pub(super) fn place_dynamic(&mut self) {
        self.scene.nodes.truncate(self.statics);
        self.scene
            .lights
            .retain(|l| !matches!(l, LightSource::Point { .. }));
        let b = &self.world.bodies;
        let pose = |i: usize| Mat4::translation(b[i].position) * Mat4::rotation(b[i].orientation);
        let size = |h: Vec3| Mat4::scale(h * 2.0);
        let cube = self.meshes.cuboid;
        let locked = self.world.joints[DOOR].is_locked();

        use simbiguity_render::{catalog_material, Finish};
        // Door, with a brass handle (red when locked).
        let oak = catalog_material("oak", Finish::Raw, 0.0, 1).with_roughness(0.7);
        self.scene.add_node(cube, pose(DOOR) * size(DOOR_HALF), oak);
        let handle = if locked {
            catalog_material("lacquer", Finish::Raw, 0.0, 2)
                .with_tint([0.9, 0.16, 0.10])
                .with_roughness(0.35)
                .with_metallic(0.6)
        } else {
            catalog_material("brass", Finish::Polished, 0.0, 3).with_roughness(0.25)
        };
        for side in [1.0, -1.0] {
            let local = Vec3::new(0.32, 0.0, side * (DOOR_HALF.z + 0.03));
            self.scene.add_node(
                cube,
                pose(DOOR) * Mat4::translation(local) * Mat4::scale(Vec3::new(0.14, 0.03, 0.04)),
                handle,
            );
        }

        // Drawer box and its knob.
        let pine = catalog_material("pine", Finish::Raw, 0.0, 4).with_roughness(0.6);
        self.scene
            .add_node(cube, pose(DRAWER) * size(DRAWER_HALF), pine);
        self.scene.add_node(
            self.meshes.ball,
            pose(DRAWER)
                * Mat4::translation(Vec3::new(0.0, 0.0, DRAWER_HALF.z + 0.02))
                * Mat4::scale(Vec3::new(0.03, 0.03, 0.03)),
            catalog_material("brass", Finish::Polished, 0.0, 5).with_roughness(0.25),
        );

        // Lever and its knob.
        let steel = catalog_material("steel", Finish::Raw, 0.0, 6).with_roughness(0.35);
        self.scene
            .add_node(cube, pose(LEVER) * size(LEVER_HALF), steel);
        self.scene.add_node(
            self.meshes.ball,
            pose(LEVER)
                * Mat4::translation(Vec3::new(0.0, LEVER_HALF.y, 0.0))
                * Mat4::scale(Vec3::new(0.06, 0.06, 0.06)),
            catalog_material("lacquer", Finish::Raw, 0.0, 7)
                .with_tint([0.85, 0.11, 0.08])
                .with_roughness(0.4),
        );

        // Lamp: cord (along the body's own up axis) and a glowing shade.
        self.scene.add_node(
            cube,
            pose(LAMP)
                * Mat4::translation(Vec3::new(0.0, LAMP_CORD / 2.0, 0.0))
                * Mat4::scale(Vec3::new(0.012, LAMP_CORD, 0.012)),
            catalog_material("rubber", Finish::Raw, 0.0, 8).with_roughness(0.6),
        );
        self.scene.add_node(
            self.meshes.ball,
            pose(LAMP) * Mat4::scale(Vec3::new(LAMP_RADIUS, LAMP_RADIUS, LAMP_RADIUS)),
            Material::emissive([0.95, 0.8, 0.55], 0.5, 0.6),
        );
        self.scene.lights.push(LightSource::Point {
            position: b[LAMP].position - Vec3::new(0.0, LAMP_RADIUS + 0.02, 0.0),
            lumens: 1400.0,
            range: f64::INFINITY,
            color: [1.0, 0.82, 0.58],
        });
        self.place_ropes_and_weights();
    }

    fn place_ropes_and_weights(&mut self) {
        use simbiguity_render::{catalog_material, Finish};
        let cube = self.meshes.cuboid;
        let ball = self.meshes.ball;
        let b = &self.world.bodies;
        let brass = catalog_material("brass", Finish::Polished, 0.0, 14).with_roughness(0.25);
        let iron = catalog_material("cast-iron", Finish::Raw, 0.0, 15).with_roughness(0.5);
        let oak = catalog_material("oak", Finish::Raw, 0.0, 16).with_roughness(0.65);
        let cord_mat = catalog_material("linen", Finish::Raw, 0.0, 17).with_roughness(0.8);

        for (i, mat) in [
            (ATWOOD_HEAVY, brass),
            (ATWOOD_LIGHT, brass),
            (SASH, oak),
            (SASH_WEIGHT_L, iron),
            (SASH_WEIGHT_R, iron),
            (TACKLE_CRATE, oak),
            (TACKLE_HAUL, iron),
        ] {
            let t = Mat4::translation(b[i].position)
                * Mat4::rotation(b[i].orientation)
                * Mat4::scale(b[i].shape.half_extents() * 2.0);
            self.scene.add_node(cube, t, mat);
        }

        for rope in &self.world.ropes {
            for p in &rope.pulleys {
                let at = p.world_anchor(b);
                self.scene.add_node(
                    ball,
                    Mat4::translation(at) * Mat4::scale(Vec3::new(0.035, 0.035, 0.02)),
                    brass,
                );
            }
            if rope.is_parted() {
                continue;
            }
            let pts = rope.points(b);
            for w in pts.windows(2) {
                let diff = w[1] - w[0];
                let len = diff.length();
                if len <= 1e-6 {
                    continue;
                }
                let dir = diff * (1.0 / len);
                let dot = Vec3::Y.dot(dir).clamp(-1.0, 1.0);
                let q = if (dot - 1.0).abs() < 1e-6 {
                    Quat::IDENTITY
                } else if (dot + 1.0).abs() < 1e-6 {
                    Quat::from_axis_angle(Vec3::X, core::f64::consts::PI)
                } else if let Some(ax) = Vec3::Y.cross(dir).normalize() {
                    Quat::from_axis_angle(ax, acos(dot))
                } else {
                    Quat::IDENTITY
                };
                let t = Mat4::translation((w[0] + w[1]) * 0.5)
                    * Mat4::rotation(q)
                    * Mat4::scale(Vec3::new(0.012, len, 0.012));
                self.scene.add_node(cube, t, cord_mat);
            }
        }
    }
}

/// The still room: furnished workshop from `simbiguity-props` plus the
/// doorway partition, cabinet, lever post, ceiling rose, Atwood bracket,
/// sash window casing and block-and-tackle gantry.
fn build_room(scene: &mut Scene, meshes: &Meshes) {
    let preset = RoomPreset::workshop(202).with_keep_out(Aabb {
        min: Vec3::new(-2.75, 0.02, -2.50),
        max: Vec3::new(2.85, 2.85, 1.05),
    });
    let mut cache = place_room_preset(scene, &preset);

    let cube = meshes.cuboid;
    use simbiguity_render::{catalog_material, Finish};
    let plaster = resolve_kit_material(
        &mut cache,
        scene,
        "lime-plaster",
        Finish::Raw,
        [0.50, 0.49, 0.46],
        9,
        0.0,
        false,
    );
    let trim = catalog_material("porcelain", Finish::Raw, 0.0, 11)
        .with_roughness(0.6)
        .with_subsurface([0.0; 3], 0.0);
    let walnut = resolve_kit_material(
        &mut cache,
        scene,
        "walnut",
        Finish::Varnished,
        [1.0, 1.0, 1.0],
        12,
        0.0,
        false,
    );
    let steel = catalog_material("cast-iron", Finish::Raw, 0.0, 13).with_roughness(0.45);
    let (left, right) = (DOOR_HINGE.x - 0.02, DOOR_HINGE.x + 2.0 * DOOR_HALF.x + 0.02);
    let c = DRAWER_AT;
    let (hx, hz) = (0.3, 0.27);
    for (centre, half, mat) in [
        (
            Vec3::new((left - 4.1) / 2.0, 1.5, -0.1),
            Vec3::new((left + 4.1) / 2.0, 1.5, 0.07),
            plaster,
        ),
        (
            Vec3::new(right + 0.1, 1.5, -0.1),
            Vec3::new(0.1, 1.5, 0.07),
            plaster,
        ),
        (
            Vec3::new((left + right) / 2.0, 2.53, -0.1),
            Vec3::new((right - left) / 2.0, 0.47, 0.07),
            plaster,
        ),
        (
            Vec3::new(left - 0.03, 1.03, 0.0),
            Vec3::new(0.03, 1.03, 0.09),
            trim,
        ),
        (
            Vec3::new(right + 0.03, 1.03, 0.0),
            Vec3::new(0.03, 1.03, 0.09),
            trim,
        ),
        (
            Vec3::new((left + right) / 2.0, 2.09, 0.0),
            Vec3::new((right - left) / 2.0 + 0.06, 0.03, 0.09),
            trim,
        ),
        (Vec3::new(c.x, 0.37, c.z), Vec3::new(hx, 0.37, hz), walnut),
        (Vec3::new(c.x, 0.735, c.z), Vec3::new(hx, 0.015, hz), walnut),
        (
            Vec3::new(c.x - hx + 0.02, 0.62, c.z),
            Vec3::new(0.02, 0.1, hz),
            walnut,
        ),
        (
            Vec3::new(c.x + hx - 0.02, 0.62, c.z),
            Vec3::new(0.02, 0.1, hz),
            walnut,
        ),
        (
            Vec3::new(c.x, 0.62, c.z - hz + 0.01),
            Vec3::new(hx, 0.1, 0.01),
            walnut,
        ),
        (
            Vec3::new(LEVER_PIVOT.x, LEVER_PIVOT.y / 2.0, -0.05),
            Vec3::new(0.04, LEVER_PIVOT.y / 2.0, 0.04),
            steel,
        ),
        (
            LEVER_PIVOT - Vec3::new(0.0, 0.0, 0.05),
            Vec3::new(0.12, 0.08, 0.02),
            steel,
        ),
        (
            LAMP_ANCHOR + Vec3::new(0.0, 0.02, 0.0),
            Vec3::new(0.08, 0.02, 0.08),
            trim,
        ),
        (
            Vec3::new(-1.10, 2.40, -1.90),
            Vec3::new(0.22, 0.03, 0.08),
            steel,
        ),
        (
            Vec3::new(0.15, 0.98, -2.35),
            Vec3::new(0.48, 0.03, 0.06),
            trim,
        ),
        (
            Vec3::new(0.15, 2.22, -2.35),
            Vec3::new(0.48, 0.03, 0.06),
            trim,
        ),
        (
            Vec3::new(1.82, 2.26, -1.55),
            Vec3::new(0.32, 0.04, 0.08),
            walnut,
        ),
    ] {
        scene.add_node(
            cube,
            Mat4::translation(centre) * Mat4::scale(half * 2.0),
            mat,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_physics::joints::JointKind;

    /// The room has a joint for each mechanism and four ropes over pulleys.
    #[test]
    fn the_world_has_a_joint_for_each_mechanism() {
        let (w, _) = build_world().unwrap();
        assert_eq!(w.bodies.len(), 11);
        assert_eq!(w.ropes.len(), 4);
        let kinds: alloc::vec::Vec<_> = w.joints[..4].iter().map(|j| j.kind).collect();
        assert_eq!(
            kinds,
            [
                JointKind::Hinge,
                JointKind::Slider,
                JointKind::Hinge,
                JointKind::Ball
            ]
        );
        for (i, j) in w.joints.iter().enumerate() {
            assert_eq!(
                (j.a, j.b),
                (None, BodyId(i)),
                "joint {i} holds body {i} to the world"
            );
        }
    }

    /// The door's stops are 0° (shut) and 100° (open wide); its closer is
    /// critically damped for the door's own inertia.
    #[test]
    fn the_door_has_its_stops_and_closer() {
        let (w, limit) = build_world().unwrap();
        assert_eq!(limit.lower, 0.0);
        assert!((limit.upper.to_degrees() - 100.0).abs() < 1e-9);
        let spring = w.joints[DOOR].spring.unwrap();
        assert_eq!(spring.stiffness, CLOSER_STIFFNESS);
        assert_eq!(spring.damping, closer_damping());
    }

    /// The lever starts on its +40° stop with its knob end up and out,
    /// its pivot exactly on the pin.
    #[test]
    fn the_lever_starts_on_its_stop() {
        let (w, _) = build_world().unwrap();
        let angle = w.joints[LEVER].coordinate(&w.bodies).to_degrees();
        assert!((angle - LEVER_THROW_DEG).abs() < 1e-9, "{angle}");
        let (pa, pb) = w.joints[LEVER].anchors(&w.bodies);
        assert!((pa - pb).length() < 1e-12);
    }

    /// Placing the moving parts afresh every frame never piles up scene nodes.
    #[test]
    fn placing_the_moving_parts_does_not_pile_up() {
        let mut m = Mechanisms::new().unwrap();
        m.place_dynamic();
        let count_once = m.scene().nodes.len();
        m.place_dynamic();
        assert_eq!(m.scene().nodes.len(), count_once);
        assert!(count_once > m.statics + 9);
        let points = m
            .scene()
            .lights
            .iter()
            .filter(|l| matches!(l, LightSource::Point { .. }))
            .count();
        assert_eq!(points, 1);
    }
}
