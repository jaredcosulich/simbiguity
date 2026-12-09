//! Building the Mechanisms room: its bodies and joints ([`build_world`]),
//! its still scenery ([`build_scene`]) and, every frame, the moving parts
//! placed where the physics has put them ([`Mechanisms::place_dynamic`]).

use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::joints::{Joint, JointLimit};
use simbiguity_physics::rigid::RigidBody;
use simbiguity_physics::World;
use simbiguity_render::{LightSource, Look, Material, Mesh, MeshId, Scene};

use super::{
    closer_damping, Mechanisms, CLOSER_STIFFNESS, DOOR, DOOR_HALF, DOOR_HINGE, DOOR_MASS,
    DOOR_OPEN_MAX_DEG, DRAWER, DRAWER_AT, DRAWER_DAMPING, DRAWER_HALF, DRAWER_TRAVEL, LAMP,
    LAMP_ANCHOR, LAMP_CORD, LAMP_RADIUS, LEVER, LEVER_HALF, LEVER_PIVOT, LEVER_SPEED,
    LEVER_THROW_DEG, LEVER_TORQUE,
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
    let hinge = Joint::hinge(&world.bodies, None, DOOR, DOOR_HINGE, Vec3::Y)?
        .with_limit(door_limit.lower, door_limit.upper)?
        .with_spring(CLOSER_STIFFNESS, closer_damping(), 0.0)?;
    world.add_joint(hinge)?;
    let front = DRAWER_AT + Vec3::new(0.0, 0.0, DRAWER_HALF.z);
    let slider = Joint::slider(&world.bodies, None, DRAWER, front, Vec3::Z)?
        .with_limit(0.0, DRAWER_TRAVEL)?
        .with_spring(0.0, DRAWER_DAMPING, 0.0)?;
    world.add_joint(slider)?;
    let throw = LEVER_THROW_DEG.to_radians();
    let lever = Joint::hinge(&world.bodies, None, LEVER, LEVER_PIVOT, Vec3::Z)?
        .with_limit(-throw, throw)?
        .with_motor(LEVER_SPEED, LEVER_TORQUE)?;
    world.add_joint(lever)?;
    let lamp = Joint::ball(&world.bodies, None, LAMP, LAMP_ANCHOR)?;
    world.add_joint(lamp)?;
    // Turn the lever onto its left stop (the joint measures from
    // upright, so it now reads +40°) and set its motor holding it there.
    let q = Quat::from_axis_angle(Vec3::Z, throw);
    let lever_body = &mut world.bodies[LEVER];
    lever_body.orientation = q;
    lever_body.position = LEVER_PIVOT + q.rotate(Vec3::new(0.0, LEVER_HALF.y, 0.0));
    Ok((world, door_limit))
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
        lux: 260.0,
        color: [0.9, 0.95, 1.0],
    });
    scene.ambient_lux = 120.0;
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
            range: 7.0,
            color: [1.0, 0.82, 0.58],
        });
    }
}

/// The still room: floor, back wall, the wall with the doorway, the
/// cabinet the drawer runs in, the lever's base plate and the ceiling
/// rose the lamp hangs from.
fn build_room(scene: &mut Scene, meshes: &Meshes) {
    let cube = meshes.cuboid;
    let block = |scene: &mut Scene, centre: Vec3, half: Vec3, mat: Material| {
        scene.add_node(
            cube,
            Mat4::translation(centre) * Mat4::scale(half * 2.0),
            mat,
        );
    };
    use simbiguity_render::{catalog_material, Finish};
    let plaster = catalog_material("lime-plaster", Finish::Raw, 0.0, 9).with_roughness(0.9);
    let floor = catalog_material("oak", Finish::Raw, 0.0, 10).with_roughness(0.65);
    let trim = catalog_material("porcelain", Finish::Raw, 0.0, 11).with_roughness(0.6);
    let walnut = catalog_material("walnut", Finish::Raw, 0.0, 12).with_roughness(0.6);

    block(
        scene,
        Vec3::new(0.0, -0.05, -0.5),
        Vec3::new(4.0, 0.05, 2.0),
        floor,
    );
    block(
        scene,
        Vec3::new(0.0, 1.5, -2.5),
        Vec3::new(4.0, 1.5, 0.05),
        plaster,
    );
    // The wall the door sits in: either side of the doorway and a lintel.
    let (left, right) = (DOOR_HINGE.x - 0.02, DOOR_HINGE.x + 2.0 * DOOR_HALF.x + 0.02);
    block(
        scene,
        Vec3::new((left - 3.6) / 2.0, 1.5, -0.1),
        Vec3::new((left + 3.6) / 2.0, 1.5, 0.07),
        plaster,
    );
    block(
        scene,
        Vec3::new(right + 0.1, 1.5, -0.1),
        Vec3::new(0.1, 1.5, 0.07),
        plaster,
    );
    block(
        scene,
        Vec3::new((left + right) / 2.0, 2.53, -0.1),
        Vec3::new((right - left) / 2.0, 0.47, 0.07),
        plaster,
    );
    // Door frame trim.
    block(
        scene,
        Vec3::new(left - 0.03, 1.03, 0.0),
        Vec3::new(0.03, 1.03, 0.09),
        trim,
    );
    block(
        scene,
        Vec3::new(right + 0.03, 1.03, 0.0),
        Vec3::new(0.03, 1.03, 0.09),
        trim,
    );
    block(
        scene,
        Vec3::new((left + right) / 2.0, 2.09, 0.0),
        Vec3::new((right - left) / 2.0 + 0.06, 0.03, 0.09),
        trim,
    );

    // Cabinet: open-fronted carcass around the drawer.
    let c = DRAWER_AT;
    let (hx, hz) = (0.3, 0.27);
    block(
        scene,
        Vec3::new(c.x, 0.37, c.z),
        Vec3::new(hx, 0.37, hz),
        walnut,
    );
    block(
        scene,
        Vec3::new(c.x, 0.735, c.z),
        Vec3::new(hx, 0.015, hz),
        walnut,
    );
    block(
        scene,
        Vec3::new(c.x - hx + 0.02, 0.62, c.z),
        Vec3::new(0.02, 0.1, hz),
        walnut,
    );
    block(
        scene,
        Vec3::new(c.x + hx - 0.02, 0.62, c.z),
        Vec3::new(0.02, 0.1, hz),
        walnut,
    );
    block(
        scene,
        Vec3::new(c.x, 0.62, c.z - hz + 0.01),
        Vec3::new(hx, 0.1, 0.01),
        walnut,
    );

    // Lever's base plate on a post.
    let steel = catalog_material("cast-iron", Finish::Raw, 0.0, 13).with_roughness(0.45);
    block(
        scene,
        Vec3::new(LEVER_PIVOT.x, LEVER_PIVOT.y / 2.0, -0.05),
        Vec3::new(0.04, LEVER_PIVOT.y / 2.0, 0.04),
        steel,
    );
    block(
        scene,
        LEVER_PIVOT - Vec3::new(0.0, 0.0, 0.05),
        Vec3::new(0.12, 0.08, 0.02),
        steel,
    );

    // Ceiling rose.
    block(
        scene,
        LAMP_ANCHOR + Vec3::new(0.0, 0.02, 0.0),
        Vec3::new(0.08, 0.02, 0.08),
        trim,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_physics::joints::JointKind;

    /// The room has one body and one joint per mechanism, in the same
    /// order, each the right kind: the door and lever on hinges, the
    /// drawer on a slider, the lamp on a ball joint.
    #[test]
    fn the_world_has_a_joint_for_each_mechanism() {
        let (w, _) = build_world().unwrap();
        assert_eq!(w.bodies.len(), 4);
        let kinds: alloc::vec::Vec<_> = w.joints.iter().map(|j| j.kind).collect();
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
                (None, i),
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

    /// Each frame the moving parts are drawn afresh after the still
    /// scenery: door + two handles, drawer + knob, lever + knob, cord +
    /// shade = 9 nodes, and exactly one lamp light, however many frames
    /// are placed.
    #[test]
    fn placing_the_moving_parts_does_not_pile_up() {
        let mut m = Mechanisms::new().unwrap();
        let statics = m.statics;
        m.place_dynamic();
        m.place_dynamic();
        assert_eq!(m.scene().nodes.len(), statics + 9);
        let points = m
            .scene()
            .lights
            .iter()
            .filter(|l| matches!(l, LightSource::Point { .. }))
            .count();
        assert_eq!(points, 1);
    }
}
