//! Building the Hands room: its bodies, joints and the hand
//! ([`build_world`]), its still scenery ([`build_scene`]) and, every
//! frame, the moving things placed where the physics has put them
//! ([`Hands::place_dynamic`]).

use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_physics::constraints::Ground;
use simbiguity_physics::error::PhysicsError;
use simbiguity_physics::joints::Joint;
use simbiguity_physics::rigid::{RigidBody, Shape};
use simbiguity_physics::{HandSettings, World};
use simbiguity_render::{LightSource, Look, Material, Mesh, MeshId, Scene};

use super::{
    Hands, BOOK_AT, BOOK_HALF, BOOK_MASS, BOX_AT, BOX_FLOOR, BOX_FLOOR_HALF, BOX_WALL,
    BOX_WALL_HALF_HEIGHT, DOOR_HALF, DOOR_HANDLE, DOOR_HINGE, DOOR_MASS, DOOR_OPEN_MAX_DEG,
    DRAWER_AT, DRAWER_HALF, DRAWER_TRAVEL, KEYHOLE, KEYHOLE_BLOCK_HALF, KEYHOLE_GAP, MARBLE_RADIUS,
    PIN_AT, PIN_HALF, PIN_RADIUS, POINTER_REACH, TABLE_AT, TABLE_HALF, TABLE_TOP, WARDROBE_AT,
    WARDROBE_HALF, WARDROBE_MASS,
};

/// The shapes everything in the room is drawn from.
pub(super) struct Meshes {
    pub(super) cuboid: MeshId,
    pub(super) ball: MeshId,
}

/// The pin lies along the world's Z axis (a capsule's own axis is Y).
fn pin_turn() -> Quat {
    Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2)
}

/// The room's physics, at rest, in body order: table top, book, the box's
/// floor and four walls, marble, wardrobe, door, drawer, the keyhole's
/// two blocks and the pin. Joints: the box's four welds, then the door's
/// hinge and the drawer's slider. One hand, as strong as two
/// ([`HandSettings::TWO_HANDS`]) and reaching anywhere in view.
pub(super) fn build_world() -> Result<World, PhysicsError> {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.1,
        friction: 0.5,
    });
    let b = &mut world.bodies;
    b.push(RigidBody::new_kinematic(
        Shape::Box {
            half_extents: TABLE_HALF,
        },
        TABLE_AT,
    )?);
    b.push(RigidBody::new_box(BOOK_MASS, BOOK_HALF, BOOK_AT)?);
    b.push(RigidBody::new_box(0.3, BOX_FLOOR_HALF, BOX_AT)?);
    for (centre, half) in box_walls() {
        b.push(RigidBody::new_box(0.05, half, centre)?);
    }
    let mut marble = RigidBody::new_sphere(
        0.02,
        MARBLE_RADIUS,
        BOX_AT + Vec3::new(0.0, BOX_FLOOR_HALF.y + MARBLE_RADIUS, 0.0),
    )?;
    marble.ccd = true;
    b.push(marble);
    b.push(RigidBody::new_box(
        WARDROBE_MASS,
        WARDROBE_HALF,
        WARDROBE_AT,
    )?);
    b.push(RigidBody::new_box(
        DOOR_MASS,
        DOOR_HALF,
        DOOR_HINGE + Vec3::new(DOOR_HALF.x, 0.0, 0.0),
    )?);
    b.push(RigidBody::new_box(2.0, DRAWER_HALF, DRAWER_AT)?);
    for centre in keyhole_block_centres() {
        b.push(RigidBody::new_kinematic(
            Shape::Box {
                half_extents: KEYHOLE_BLOCK_HALF,
            },
            centre,
        )?);
    }
    let mut pin = RigidBody::new_capsule(0.03, PIN_HALF, PIN_RADIUS, PIN_AT)?;
    pin.orientation = pin_turn();
    pin.ccd = true;
    b.push(pin);

    for wall in 3..=6 {
        let weld = Joint::fixed(&world.bodies, Some(BOX_FLOOR), wall)?;
        world.add_joint(weld)?;
    }
    let hinge = Joint::hinge(&world.bodies, None, super::DOOR, DOOR_HINGE, Vec3::Y)?
        .with_limit(0.0, DOOR_OPEN_MAX_DEG.to_radians())?;
    world.add_joint(hinge)?;
    let front = DRAWER_AT + Vec3::new(0.0, 0.0, DRAWER_HALF.z);
    let slider = Joint::slider(&world.bodies, None, super::DRAWER, front, Vec3::Z)?
        .with_limit(0.0, DRAWER_TRAVEL)?
        .with_spring(0.0, 4.0, 0.0)?;
    world.add_joint(slider)?;

    let settings = HandSettings {
        reach: POINTER_REACH,
        precision_reach: POINTER_REACH,
        ..HandSettings::TWO_HANDS
    };
    world.add_hand(settings, Vec3::new(0.0, 1.2, 0.6))?;
    Ok(world)
}

/// The centres of the keyhole's two blocks: either side of the 1 cm slot,
/// each a block's half width out from the slot's edge. Physics and the
/// picture both place them here.
fn keyhole_block_centres() -> [Vec3; 2] {
    [-1.0, 1.0].map(|side| {
        let x = side * (KEYHOLE_GAP / 2.0 + KEYHOLE_BLOCK_HALF.x);
        KEYHOLE + Vec3::new(x, 0.0, 0.0)
    })
}

/// The puzzle box's four walls as (centre, half size): standing on its
/// floor, a millimetre apart at the corners so they never rub.
fn box_walls() -> [(Vec3, Vec3); 4] {
    let y = BOX_AT.y + BOX_FLOOR_HALF.y + BOX_WALL_HALF_HEIGHT + 0.0005;
    let (hx, hz) = (BOX_FLOOR_HALF.x, BOX_FLOOR_HALF.z);
    let side = Vec3::new(BOX_WALL, BOX_WALL_HALF_HEIGHT, hz - 2.0 * BOX_WALL - 0.001);
    let end = Vec3::new(hx, BOX_WALL_HALF_HEIGHT, BOX_WALL);
    [
        (Vec3::new(BOX_AT.x - hx + BOX_WALL, y, BOX_AT.z), side),
        (Vec3::new(BOX_AT.x + hx - BOX_WALL, y, BOX_AT.z), side),
        (Vec3::new(BOX_AT.x, y, BOX_AT.z - hz + BOX_WALL), end),
        (Vec3::new(BOX_AT.x, y, BOX_AT.z + hz - BOX_WALL), end),
    ]
}

/// The still scene: floor, the wall with the doorway, table legs and the
/// lights. Returns it with its meshes and the number of still nodes.
pub(super) fn build_scene() -> (Scene, Meshes, usize) {
    let mut scene = Scene::new();
    let meshes = Meshes {
        cuboid: scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0))),
        ball: scene.add_mesh(Mesh::sphere(1.0, 16, 24)),
    };
    let cube = meshes.cuboid;
    let block = |scene: &mut Scene, centre: Vec3, half: Vec3, mat: Material| {
        scene.add_node(
            cube,
            Mat4::translation(centre) * Mat4::scale(half * 2.0),
            mat,
        );
    };
    use simbiguity_render::{catalog_material, Finish};
    let floor = catalog_material("oak", Finish::Raw, 0.0, 1).with_roughness(0.65);
    let plaster = catalog_material("lime-plaster", Finish::Raw, 0.0, 2).with_roughness(0.9);
    let oak = catalog_material("oak", Finish::Raw, 0.0, 3).with_roughness(0.6);
    block(
        &mut scene,
        Vec3::new(0.0, -0.05, -0.5),
        Vec3::new(3.5, 0.05, 2.0),
        floor,
    );
    // The wall the door sits in, either side of the doorway, and a lintel.
    let wall_z = DOOR_HINGE.z - 0.1;
    let (left, right) = (DOOR_HINGE.x - 0.02, DOOR_HINGE.x + 2.0 * DOOR_HALF.x + 0.02);
    block(
        &mut scene,
        Vec3::new((left - 3.5) / 2.0, 1.5, wall_z),
        Vec3::new((left + 3.5) / 2.0, 1.5, 0.07),
        plaster,
    );
    block(
        &mut scene,
        Vec3::new((right + 3.5) / 2.0, 1.5, wall_z),
        Vec3::new((3.5 - right) / 2.0, 1.5, 0.07),
        plaster,
    );
    block(
        &mut scene,
        Vec3::new((left + right) / 2.0, 2.5, wall_z),
        Vec3::new((right - left) / 2.0, 0.5, 0.07),
        plaster,
    );
    // Table top (fixed in place) and legs.
    block(&mut scene, TABLE_AT, TABLE_HALF, oak);
    let leg_h = (TABLE_TOP - 2.0 * TABLE_HALF.y) / 2.0;
    for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        block(
            &mut scene,
            Vec3::new(
                sx * (TABLE_HALF.x - 0.05),
                leg_h,
                sz * (TABLE_HALF.z - 0.05),
            ),
            Vec3::new(0.03, leg_h, 0.03),
            oak,
        );
    }
    // The keyhole's brass blocks.
    let brass = catalog_material("brass", Finish::Polished, 0.0, 4).with_roughness(0.3);
    for centre in keyhole_block_centres() {
        block(&mut scene, centre, KEYHOLE_BLOCK_HALF, brass);
    }
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(0.4, 1.0, 0.7).normalize().unwrap_or(Vec3::Y),
        lux: 300.0,
        color: [1.0, 0.96, 0.9],
    });
    scene.ambient_lux = 130.0;
    scene.ev100 = 7.5;
    scene.clear = [0.05, 0.05, 0.06, 1.0];
    Look::realistic().apply_to_scene(&mut scene);
    let statics = scene.nodes.len();
    (scene, meshes, statics)
}

impl Hands {
    /// Replaces the moving nodes with where the bodies are now, and marks
    /// the hand: a small sphere at its target, red when straining.
    pub(super) fn place_dynamic(&mut self) {
        self.scene.nodes.truncate(self.statics);
        let b = &self.world.bodies;
        let pose = |i: usize| Mat4::translation(b[i].position) * Mat4::rotation(b[i].orientation);
        let cube = self.meshes.cuboid;
        let ball = self.meshes.ball;
        let half = |i: usize| match b[i].shape {
            Shape::Box { half_extents } => half_extents,
            _ => Vec3::ZERO,
        };
        let draw_box = |scene: &mut Scene, i: usize, mat: Material| {
            scene.add_node(cube, pose(i) * Mat4::scale(half(i) * 2.0), mat);
        };

        use simbiguity_render::{catalog_material, Finish};
        draw_box(
            &mut self.scene,
            super::BOOK,
            catalog_material("leather", Finish::Raw, 0.0, 5)
                .with_tint([1.0, 0.28, 0.25])
                .with_roughness(0.55),
        );
        let pine = catalog_material("pine", Finish::Raw, 0.0, 6).with_roughness(0.6);
        for i in BOX_FLOOR..=6 {
            draw_box(&mut self.scene, i, pine);
        }
        let r = MARBLE_RADIUS;
        self.scene.add_node(
            ball,
            pose(super::MARBLE) * Mat4::scale(Vec3::new(r, r, r)),
            catalog_material("glass", Finish::Polished, 0.0, 7)
                .with_transmission(0.0)
                .with_tint([0.16, 0.38, 0.85])
                .with_roughness(0.1),
        );
        draw_box(
            &mut self.scene,
            super::WARDROBE,
            catalog_material("walnut", Finish::Raw, 0.0, 8).with_roughness(0.6),
        );
        draw_box(
            &mut self.scene,
            super::DOOR,
            catalog_material("oak", Finish::Raw, 0.0, 9).with_roughness(0.7),
        );
        let brass = catalog_material("brass", Finish::Polished, 0.0, 10).with_roughness(0.25);
        self.scene.add_node(
            cube,
            pose(super::DOOR)
                * Mat4::translation(DOOR_HANDLE)
                * Mat4::scale(Vec3::new(0.14, 0.03, 0.04)),
            brass,
        );
        draw_box(&mut self.scene, super::DRAWER, pine);
        self.scene.add_node(
            ball,
            pose(super::DRAWER)
                * Mat4::translation(Vec3::new(0.0, 0.0, DRAWER_HALF.z + 0.02))
                * Mat4::scale(Vec3::new(0.025, 0.025, 0.025)),
            brass,
        );
        // The pin: a steel rod along the capsule's own axis.
        self.scene.add_node(
            cube,
            pose(super::PIN)
                * Mat4::scale(Vec3::new(
                    2.0 * PIN_RADIUS,
                    2.0 * (PIN_HALF + PIN_RADIUS),
                    2.0 * PIN_RADIUS,
                )),
            catalog_material("steel", Finish::Polished, 0.0, 11).with_roughness(0.3),
        );

        let hand = &self.world.hands[0];
        if hand.grip.is_some() {
            let s = 0.02;
            self.scene.add_node(
                ball,
                Mat4::translation(hand.target) * Mat4::scale(Vec3::new(s, s, s)),
                hand_marker(hand.strain),
            );
        }
    }
}

/// The glowing marker at the hand: pale gold when the grip is easy,
/// shading to red as `strain` (the fraction of the hand's strength in
/// use) reaches 1. Strain beyond 0..1 is clamped.
fn hand_marker(strain: f64) -> Material {
    let s = strain.clamp(0.0, 1.0) as f32;
    Material::emissive([0.95, 0.85 - 0.7 * s, 0.6 - 0.5 * s], 0.5, 0.4)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two keyhole blocks sit symmetrically either side of the slot,
    /// leaving exactly the 1 cm gap between their inner faces.
    #[test]
    fn keyhole_blocks_leave_the_slot_open() {
        let [left, right] = keyhole_block_centres();
        let gap = (right.x - KEYHOLE_BLOCK_HALF.x) - (left.x + KEYHOLE_BLOCK_HALF.x);
        assert!((gap - KEYHOLE_GAP).abs() < 1e-12);
        assert!(((left.x + right.x) / 2.0 - KEYHOLE.x).abs() < 1e-12);
        assert_eq!((left.y, left.z), (KEYHOLE.y, KEYHOLE.z));
    }

    /// The marker is gold at rest and fully red at the limit; strain past
    /// the limit looks the same as the limit.
    #[test]
    fn hand_marker_shades_to_red_with_strain() {
        assert_eq!(hand_marker(0.0), hand_marker(-1.0));
        assert_eq!(hand_marker(1.0), hand_marker(3.0));
        assert_ne!(hand_marker(0.0), hand_marker(1.0));
        assert_eq!(
            hand_marker(1.0),
            Material::pbr([0.95, 0.85 - 0.7, 0.6 - 0.5], 0.5, 0.0).with_emissive(0.4)
        );
    }

    /// The room is built in the documented body order (14 bodies: table,
    /// book, box floor and four walls, marble, wardrobe, door, drawer,
    /// two keyhole blocks, pin) with six joints and one hand.
    #[test]
    fn build_world_matches_the_documented_order() {
        let w = build_world().expect("room");
        assert_eq!(w.bodies.len(), 14);
        assert_eq!(w.joints.len(), 6);
        assert_eq!(w.hands.len(), 1);
        assert!(w.bodies[0].kinematic && w.bodies[11].kinematic && w.bodies[12].kinematic);
        assert_eq!(w.bodies[super::super::BOOK].mass, BOOK_MASS);
        assert_eq!(w.bodies[super::super::WARDROBE].mass, WARDROBE_MASS);
        assert_eq!(w.bodies[super::super::DOOR].mass, DOOR_MASS);
        assert_eq!(w.bodies[0].position, TABLE_AT);
    }

    /// The still scene holds the floor, three wall pieces, the table top
    /// and four legs, and the two keyhole blocks: 11 nodes, lit by the sun.
    #[test]
    fn build_scene_counts_its_still_nodes() {
        let (scene, _, statics) = build_scene();
        assert_eq!(statics, 11);
        assert_eq!(scene.nodes.len(), statics);
        assert_eq!(scene.lights.len(), 1);
    }
}
