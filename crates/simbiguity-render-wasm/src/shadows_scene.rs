//! The shadows demo's three rooms, built in metres, lumens and lux:
//!
//! - **bulb**: a chair under a hanging bulb. A bigger bulb casts a softer
//!   shadow; shrink it to a pinpoint and the edges sharpen.
//! - **window**: low sun through a window divided by glazing bars, laying
//!   a grid of light across the floor.
//! - **lattice**: a bare bulb inside an open lattice cube, throwing its
//!   pattern onto every wall, the floor and the ceiling at once (a point
//!   light's six-faced cube map at work).
//!
//! Each light's size is one of [`SIZES`]: a radius in metres for a bulb, an
//! angular radius in radians for the sun (the real sun is 0.27°; haze or a
//! thin cloud makes it effectively much bigger).

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::shadow::{penumbra_width, SUN_ANGULAR_RADIUS};
use simbiguity_render::{
    catalog_material, Finish, LightSource, Look, Material, Mesh, MeshId, Scene, Shadow,
};

use crate::camera_scene::{bulb_nits, SUN, TUNGSTEN};
use crate::surface_weather_scenes::{add_block as block, add_boxes};

/// Which room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    /// A chair under a hanging bulb.
    Bulb = 0,
    /// Sun through a window with glazing bars.
    Window = 1,
    /// A bulb inside a lattice cube.
    Lattice = 2,
}

impl Room {
    /// The room numbered `n` (as the bridge passes it), if there is one.
    pub fn from_index(n: u32) -> Option<Room> {
        match n {
            0 => Some(Room::Bulb),
            1 => Some(Room::Window),
            2 => Some(Room::Lattice),
            _ => None,
        }
    }
}

/// The light sizes the page offers, smallest first: bulb radii in metres,
/// and the sun's angular radius in radians (the first is the real sun).
pub const SIZES: [(f64, f64); 4] = [
    (0.005, SUN_ANGULAR_RADIUS),
    (0.02, 0.015),
    (0.05, 0.035),
    (0.12, 0.07),
];

/// Flux of the chair's bulb, lumens (a 60 W lamp).
pub const BULB_LUMENS: f64 = 800.0;
/// Where the chair's bulb hangs, metres.
pub const BULB_AT: Vec3 = Vec3::new(0.0, 1.6, 0.1);
/// Height of the chair's seat top, metres.
pub const SEAT_TOP: f64 = 0.47;
/// Illuminance of the sunbeam where it falls square on, lux.
pub const SUN_LUX: f64 = 60_000.0;
/// Direction toward the sun: low in the sky, beyond the window wall.
pub const SUN_TOWARD: Vec3 = Vec3::new(0.78, 0.58, 0.23);
/// Flux of the lattice's bulb, lumens.
pub const LATTICE_LUMENS: f64 = 1200.0;
/// The lattice's centre, where its bulb is, metres.
pub const LATTICE_AT: Vec3 = Vec3::new(0.0, 1.4, 0.0);

/// The width of the penumbra the chair seat's edge casts on the floor for
/// a bulb of radius `radius`: the seat is `BULB_AT.y − SEAT_TOP` below the
/// bulb, the floor `BULB_AT.y` below it.
pub fn seat_penumbra(radius: f64) -> f64 {
    penumbra_width(radius, BULB_AT.y, BULB_AT.y - SEAT_TOP, false)
}

/// Room `room` with its light at size index `size` (into [`SIZES`]).
pub fn shadows_scene(room: Room, size: usize) -> Scene {
    let (bulb_r, sun_r) = SIZES[size.min(SIZES.len() - 1)];
    let mut s = Scene::new();
    s.clear = [0.0, 0.0, 0.0, 1.0];
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let plaster = catalog_material("lime-plaster", Finish::Raw, 0.0, 0).with_roughness(0.9);
    let oak = catalog_material("oak", Finish::Raw, 0.0, 0).with_roughness(0.55);
    match room {
        Room::Bulb => {
            s.ev100 = 3.0;
            s.ambient_lux = 2.0;
            const BULB_WALLS: &[([f32; 3], [f32; 3], u8)] = &[
                ([0.0, -0.02, 0.0], [12.0, 0.04, 12.0], 0),
                ([0.0, 1.5, -1.6], [12.0, 3.0, 0.08], 1),
                ([-2.4, 1.5, 2.4], [0.08, 3.0, 8.0], 1),
            ];
            add_boxes(&mut s, slab, &[oak, plaster], BULB_WALLS);
            chair(&mut s, slab);
            hang_bulb(&mut s, BULB_AT, bulb_r, BULB_LUMENS);
            s.shadows.push(Shadow {
                light: 0,
                size: bulb_r,
            });
        }
        Room::Window => {
            s.ev100 = 12.0;
            s.ambient_lux = 1500.0;
            window_room(&mut s, slab, plaster, oak);
            s.lights.push(LightSource::Sun {
                direction: SUN_TOWARD.normalize().unwrap_or(Vec3::Y),
                lux: SUN_LUX,
                color: SUN,
            });
            s.shadows.push(Shadow {
                light: 0,
                size: sun_r,
            });
        }
        Room::Lattice => {
            s.ev100 = 3.5;
            s.ambient_lux = 1.0;
            const LATTICE_WALLS: &[([f32; 3], [f32; 3], u8)] = &[
                ([0.0, -0.02, 0.0], [5.0, 0.04, 5.0], 0),
                ([0.0, 3.02, 0.0], [5.0, 0.04, 5.0], 1),
                ([0.0, 1.5, -2.5], [5.0, 3.0, 0.08], 1),
                ([0.0, 1.5, 2.5], [5.0, 3.0, 0.08], 1),
                ([-2.5, 1.5, 0.0], [0.08, 3.0, 5.0], 1),
                ([2.5, 1.5, 0.0], [0.08, 3.0, 5.0], 1),
            ];
            add_boxes(&mut s, slab, &[oak, plaster], LATTICE_WALLS);
            lattice(&mut s, slab, LATTICE_AT, 0.7);
            hang_bulb(&mut s, LATTICE_AT, bulb_r.min(0.06), LATTICE_LUMENS);
            s.shadows.push(Shadow {
                light: 0,
                size: bulb_r,
            });
        }
    }
    Look::realistic().apply_to_scene(&mut s);
    s
}

/// A plain wooden chair at the origin: seat, four legs and a back.
fn chair(s: &mut Scene, slab: MeshId) {
    let wood = catalog_material("oak", Finish::Raw, 0.0, 0).with_roughness(0.5);
    const CHAIR: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.0, 0.45, 0.0], [0.46, 0.04, 0.46], 0),
        ([-0.2, 0.215, -0.2], [0.04, 0.43, 0.04], 0),
        ([0.2, 0.215, -0.2], [0.04, 0.43, 0.04], 0),
        ([-0.2, 0.215, 0.2], [0.04, 0.43, 0.04], 0),
        ([0.2, 0.215, 0.2], [0.04, 0.43, 0.04], 0),
        ([-0.2, 0.72, -0.2], [0.04, 0.5, 0.04], 0),
        ([0.2, 0.72, -0.2], [0.04, 0.5, 0.04], 0),
        ([0.0, 0.67, -0.2], [0.44, 0.05, 0.025], 0),
        ([0.0, 0.89, -0.2], [0.44, 0.05, 0.025], 0),
    ];
    add_boxes(s, slab, &[wood], CHAIR);
}

/// A glowing bulb of radius `radius` at `at` on a cord from above, and the
/// light it gives. The glass glows, so it casts no shadow of its own.
fn hang_bulb(s: &mut Scene, at: Vec3, radius: f64, lumens: f64) {
    let ball = s.add_mesh(Mesh::sphere(radius.max(0.008), 16, 24));
    let glass = Material::emissive(TUNGSTEN, 1.0, bulb_nits(lumens, radius.max(0.008)) as f32);
    s.add_node(ball, Mat4::translation(at), glass);
    s.lights.push(LightSource::Point {
        position: at,
        lumens,
        range: f64::INFINITY,
        color: TUNGSTEN,
    });
}

/// An open cube of bars, `side` metres across, centred on `at`: its twelve
/// edges plus a cross on each face.
fn lattice(s: &mut Scene, slab: MeshId, at: Vec3, side: f64) {
    let iron = catalog_material("cast-iron", Finish::Raw, 0.0, 0).with_roughness(0.6);
    let t = 0.03;
    let h = side / 2.0;
    // Bars along each axis at the cube's edges (±h) and across each face's middle (0).
    for a in 0..3 {
        for (u, v) in [
            (-h, -h),
            (-h, h),
            (h, -h),
            (h, h),
            (0.0, -h),
            (0.0, h),
            (-h, 0.0),
            (h, 0.0),
        ] {
            let (c, size) = match a {
                0 => (Vec3::new(0.0, u, v), Vec3::new(side + t, t, t)),
                1 => (Vec3::new(u, 0.0, v), Vec3::new(t, side + t, t)),
                _ => (Vec3::new(u, v, 0.0), Vec3::new(t, t, side + t)),
            };
            block(s, slab, at + c, size, iron);
        }
    }
    // The rod it hangs from.
    let top = at.y + h;
    block(
        s,
        slab,
        Vec3::new(at.x, (top + 3.0) / 2.0, at.z),
        Vec3::new(0.02, 3.0 - top, 0.02),
        iron,
    );
}

/// The window room: floor, ceiling, back and left walls, and the right
/// wall (`x = 2`) with a window divided into nine panes by glazing bars.
#[inline(never)]
pub(crate) fn window_room(s: &mut Scene, slab: MeshId, plaster: Material, oak: Material) {
    let frame = catalog_material("porcelain", Finish::Raw, 0.0, 0).with_roughness(0.5);
    let sky = Material::emissive(
        crate::camera_scene::SKY,
        1.0,
        crate::camera_scene::SKY_NITS as f32,
    );
    // 0 oak, 1 plaster, 2 frame, 3 sky
    const WIN_ROOM: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.0, -0.02, 0.0], [4.0, 0.04, 4.0], 0),
        ([0.0, 2.62, 0.0], [4.4, 0.04, 4.4], 1),
        ([0.0, 1.3, -2.0], [4.0, 2.6, 0.1], 1),
        ([-2.0, 1.3, 0.0], [0.1, 2.6, 4.0], 1),
        ([2.0, 0.4, 0.0], [0.1, 0.8, 4.4], 1),
        ([2.0, 2.32, 0.0], [0.1, 0.64, 4.4], 1),
        ([2.0, 1.4, -1.45], [0.1, 1.2, 1.5], 1),
        ([2.0, 1.4, 1.45], [0.1, 1.2, 1.5], 1),
        ([2.0, 1.4, -0.7 + 1.4 / 3.0], [0.06, 1.2, 0.05], 2),
        ([2.0, 1.2, 0.0], [0.06, 0.05, 1.4], 2),
        ([2.0, 1.4, -0.7 + 2.8 / 3.0], [0.06, 1.2, 0.05], 2),
        ([2.0, 1.6, 0.0], [0.06, 0.05, 1.4], 2),
        ([3.5, 1.4, 0.0], [0.02, 3.0, 4.0], 3),
    ];
    add_boxes(s, slab, &[oak, plaster, frame, sky], WIN_ROOM);
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::shadow_pass::casts_shadow;
    use std::vec::Vec;

    /// Similar triangles on the chair: a 5 cm bulb 1.6 m up, with the seat
    /// edge 1.13 m below it and the floor 1.6 m below it, spreads the seat's
    /// shadow edge over 0.05 × 0.47 / 1.13 ≈ 2.1 cm of floor.
    #[test]
    fn seat_penumbra_follows_similar_triangles() {
        let w = seat_penumbra(0.05);
        assert!((w - 0.05 * 0.47 / 1.13).abs() < 1e-12, "{w}");
    }

    const ROOMS: [Room; 3] = [Room::Bulb, Room::Window, Room::Lattice];

    /// Rooms are numbered 0, 1, 2 for the page; anything else is no room.
    #[test]
    fn rooms_round_trip_through_their_numbers() {
        for r in ROOMS {
            assert_eq!(Room::from_index(r as u32), Some(r));
        }
        assert_eq!(Room::from_index(3), None);
    }

    /// Every room asks its one light (light 0) for shadows, at the chosen
    /// size, and has something solid to cast them.
    #[test]
    fn every_room_has_a_shadow_casting_light_and_casters() {
        for r in ROOMS {
            let s = shadows_scene(r, 1);
            assert_eq!(s.shadows.len(), 1, "{r:?}");
            assert_eq!(s.shadows[0].light, 0);
            assert!(!s.lights.is_empty());
            assert!(s.nodes.iter().any(casts_shadow), "{r:?}");
        }
        assert_eq!(shadows_scene(Room::Bulb, 3).shadows[0].size, SIZES[3].0);
        assert_eq!(shadows_scene(Room::Window, 3).shadows[0].size, SIZES[3].1);
    }

    /// The window room is lit by the sun; the other two by a bulb whose
    /// glowing glass must not shadow its own light, so it is not a caster.
    #[test]
    fn bulbs_do_not_shadow_themselves() {
        assert!(matches!(
            shadows_scene(Room::Window, 0).lights[0],
            LightSource::Sun { .. }
        ));
        for r in [Room::Bulb, Room::Lattice] {
            let s = shadows_scene(r, 2);
            assert!(matches!(s.lights[0], LightSource::Point { .. }));
            let glass: Vec<_> = s
                .nodes
                .iter()
                .filter(|n| n.material.emissive > 0.0)
                .collect();
            assert!(!glass.is_empty());
            assert!(glass.iter().all(|n| !casts_shadow(n)));
        }
    }

    /// Each size step is bigger than the last, for the bulb and the sun,
    /// so the dial always goes from sharp to soft.
    #[test]
    fn size_steps_grow() {
        assert!(SIZES.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1));
    }
}
