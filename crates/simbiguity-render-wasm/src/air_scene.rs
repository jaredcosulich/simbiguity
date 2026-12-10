//! The "light in the air" demo's three rooms, in metres, lumens and lux,
//! each filled with a different medium ([`simbiguity_render::media`]):
//!
//! - **sunbeam**: low sun through a dusty window. The dust scatters the
//!   beam toward you, so you see the shaft itself, with motes sparkling
//!   inside it and vanishing outside.
//! - **study**: a smoky study lit by one desk lamp; the smoke shows its
//!   cone, and hangs thicker under the ceiling.
//! - **hallway**: fog down a long corridor, hiding its far end; every
//!   ceiling bulb wears a halo.
//!
//! Any room can have its air switched off, to compare the same light in
//! clear air.

use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::media::DensityVolume;
use simbiguity_render::{
    catalog_material, Finish, LightSource, Look, Material, Medium, Mesh, MeshId, Motes, Scene,
    Shadow,
};

use crate::camera_scene::{bulb_nits, SUN, TUNGSTEN};
use crate::shadows_scene::{window_room, SUN_TOWARD};

/// Which room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AirRoom {
    /// Low sun through a dusty window.
    Sunbeam = 0,
    /// A smoky study under one desk lamp.
    Study = 1,
    /// A long, foggy hallway.
    Hallway = 2,
}

impl AirRoom {
    /// The room numbered `n` (as the bridge passes it), if there is one.
    pub fn from_index(n: u32) -> Option<AirRoom> {
        match n {
            0 => Some(AirRoom::Sunbeam),
            1 => Some(AirRoom::Study),
            2 => Some(AirRoom::Hallway),
            _ => None,
        }
    }
}

/// Illuminance of the sun through the window, lux (a clear afternoon).
pub const SUN_LUX: f64 = 60_000.0;
/// The dusty room's scattering coefficient, per metre.
pub const DUST_SCATTERING: f64 = 0.12;
/// How many dust motes drift in the sunbeam room.
pub const MOTE_COUNT: usize = 1800;
/// The seed the motes are scattered from.
pub const MOTE_SEED: u64 = 0x5EED_D057;
/// The study's smoke scattering coefficient, per metre.
pub const SMOKE_SCATTERING: f64 = 0.15;
/// The desk lamp's flux, lumens.
pub const LAMP_LUMENS: f64 = 900.0;
/// Where the desk lamp's bulb is, metres.
pub const LAMP_AT: Vec3 = Vec3::new(0.15, 1.55, -0.55);
/// The hallway fog's scattering coefficient, per metre.
pub const FOG_SCATTERING: f64 = 0.1;
/// The hallway's length, metres.
pub const HALL_LENGTH: f64 = 20.0;
/// How many ceiling bulbs light the hallway, one every 3.5 m.
pub const HALL_BULBS: u32 = 6;

/// The medium each room is filled with (whether or not it is switched on).
pub fn room_medium(room: AirRoom) -> Medium {
    match room {
        AirRoom::Sunbeam => {
            let mut m = Medium::dust(DUST_SCATTERING);
            m.far = 12.0;
            m
        }
        AirRoom::Study => {
            let mut m = Medium::smoke(SMOKE_SCATTERING);
            // Warm smoke rises and pools under the ceiling.
            m.volumes.push(DensityVolume {
                min: Vec3::new(-3.0, 1.9, -3.0),
                max: Vec3::new(3.0, 2.7, 3.0),
                density: 1.5,
            });
            m.far = 12.0;
            m
        }
        AirRoom::Hallway => {
            let mut m = Medium::fog(FOG_SCATTERING);
            m.far = 30.0;
            m
        }
    }
}

fn block(s: &mut Scene, slab: MeshId, centre: Vec3, size: Vec3, m: Material) {
    s.add_node(slab, Mat4::translation(centre) * Mat4::scale(size), m);
}

/// Room `room`, with its medium (and the dust motes, in the sunbeam room)
/// when `air` is true, or perfectly clear air when it is false.
pub fn air_scene(room: AirRoom, air: bool) -> Scene {
    let mut s = Scene::new();
    s.clear = [0.0, 0.0, 0.0, 1.0];
    let slab = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    let plaster = catalog_material("lime-plaster", Finish::Raw, 0.0, 0).with_roughness(0.9);
    let oak = catalog_material("oak", Finish::Raw, 0.0, 0).with_roughness(0.55);
    match room {
        AirRoom::Sunbeam => {
            s.ev100 = 11.5;
            s.ambient_lux = 900.0;
            window_room(&mut s, slab, plaster, oak);
            s.lights.push(LightSource::Sun {
                direction: SUN_TOWARD.normalize().unwrap_or(Vec3::Y),
                lux: SUN_LUX,
                color: SUN,
            });
            s.shadows.push(Shadow {
                light: 0,
                size: simbiguity_render::shadow::SUN_ANGULAR_RADIUS,
            });
            if air {
                let speck = s.add_mesh(Mesh::sphere(1.0, 4, 6));
                s.motes = Some(Motes::new(
                    speck,
                    MOTE_COUNT,
                    Vec3::new(-1.9, 0.05, -1.9),
                    Vec3::new(1.95, 2.55, 1.9),
                    0.004,
                    MOTE_SEED,
                ));
            }
        }
        AirRoom::Study => {
            s.ev100 = 4.0;
            s.ambient_lux = 1.5;
            study(&mut s, slab, plaster, oak);
        }
        AirRoom::Hallway => {
            s.ev100 = 5.5;
            s.ambient_lux = 25.0;
            hallway(&mut s, slab, plaster, oak);
        }
    }
    if air {
        s.medium = room_medium(room);
    }
    Look::realistic().apply_to_scene(&mut s);
    s
}

/// A 5 × 5 m study: floor, ceiling, four walls, a desk with a lamp leaning
/// over it, a chair and a bookcase. The lamp is the only light.
fn study(s: &mut Scene, slab: MeshId, plaster: Material, oak: Material) {
    let (r, h) = (2.5, 2.6);
    block(
        s,
        slab,
        Vec3::new(0.0, -0.02, 0.0),
        Vec3::new(2.0 * r, 0.04, 2.0 * r),
        oak,
    );
    block(
        s,
        slab,
        Vec3::new(0.0, h + 0.02, 0.0),
        Vec3::new(2.0 * r, 0.04, 2.0 * r),
        plaster,
    );
    for (c, size) in [
        (Vec3::new(0.0, h / 2.0, -r), Vec3::new(2.0 * r, h, 0.08)),
        (Vec3::new(0.0, h / 2.0, r), Vec3::new(2.0 * r, h, 0.08)),
        (Vec3::new(-r, h / 2.0, 0.0), Vec3::new(0.08, h, 2.0 * r)),
        (Vec3::new(r, h / 2.0, 0.0), Vec3::new(0.08, h, 2.0 * r)),
    ] {
        block(s, slab, c, size, plaster);
    }
    // The desk: a top on four legs.
    let wood = catalog_material("walnut", Finish::Raw, 0.0, 0).with_roughness(0.45);
    block(
        s,
        slab,
        Vec3::new(0.0, 0.74, -0.9),
        Vec3::new(1.4, 0.04, 0.7),
        wood,
    );
    for (x, z) in [(-0.65, -1.2), (0.65, -1.2), (-0.65, -0.6), (0.65, -0.6)] {
        block(
            s,
            slab,
            Vec3::new(x, 0.36, z),
            Vec3::new(0.05, 0.72, 0.05),
            wood,
        );
    }
    // Books on the desk, and a bookcase against the left wall.
    let leather = catalog_material("leather", Finish::Raw, 0.0, 0)
        .with_tint([1.15, 0.70, 0.55])
        .with_roughness(0.6);
    block(
        s,
        slab,
        Vec3::new(-0.35, 0.8, -1.0),
        Vec3::new(0.25, 0.08, 0.32),
        leather,
    );
    block(
        s,
        slab,
        Vec3::new(-0.3, 0.87, -1.0),
        Vec3::new(0.22, 0.06, 0.3),
        wood,
    );
    block(
        s,
        slab,
        Vec3::new(-2.3, 1.0, -0.6),
        Vec3::new(0.35, 2.0, 1.6),
        wood,
    );
    // The chair, pulled out.
    block(
        s,
        slab,
        Vec3::new(0.1, 0.46, -0.05),
        Vec3::new(0.45, 0.04, 0.45),
        wood,
    );
    block(
        s,
        slab,
        Vec3::new(0.1, 0.75, 0.18),
        Vec3::new(0.45, 0.55, 0.04),
        wood,
    );
    for (x, z) in [(-0.1, -0.25), (0.3, -0.25), (-0.1, 0.15), (0.3, 0.15)] {
        block(
            s,
            slab,
            Vec3::new(x, 0.22, z),
            Vec3::new(0.04, 0.44, 0.04),
            wood,
        );
    }
    // The lamp: a stand, an arm and a brass shade around its bulb.
    let brass = catalog_material("brass", Finish::Raw, 0.0, 0).with_roughness(0.35);
    block(
        s,
        slab,
        Vec3::new(0.45, 0.78, -1.1),
        Vec3::new(0.14, 0.03, 0.14),
        brass,
    );
    block(
        s,
        slab,
        Vec3::new(0.45, 1.15, -1.1),
        Vec3::new(0.025, 0.75, 0.025),
        brass,
    );
    block(
        s,
        slab,
        Vec3::new(0.3, 1.56, -0.82),
        Vec3::new(0.025, 0.025, 0.6),
        brass,
    );
    let glass = Material::emissive(TUNGSTEN, 1.0, bulb_nits(LAMP_LUMENS, 0.02) as f32);
    let ball = s.add_mesh(Mesh::sphere(0.02, 10, 14));
    s.add_node(ball, Mat4::translation(LAMP_AT), glass);
    let down = Vec3::new(0.05, -1.0, -0.25).normalize().unwrap_or(Vec3::Y);
    s.lights.push(LightSource::Spot {
        position: LAMP_AT,
        direction: down,
        lumens: LAMP_LUMENS,
        inner: 25f64.to_radians(),
        outer: 40f64.to_radians(),
        range: f64::INFINITY,
        color: TUNGSTEN,
    });
    s.shadows.push(Shadow {
        light: 0,
        size: 0.02,
    });
}

/// A corridor 2 m wide and [`HALL_LENGTH`] long running away along −z,
/// with a bulb every 3.5 m and a bright window at the far end.
fn hallway(s: &mut Scene, slab: MeshId, plaster: Material, oak: Material) {
    let (hw, h, len) = (1.0, 2.6, HALL_LENGTH);
    let mid = -len / 2.0 + 1.0;
    block(
        s,
        slab,
        Vec3::new(0.0, -0.02, mid),
        Vec3::new(2.0 * hw, 0.04, len),
        oak,
    );
    block(
        s,
        slab,
        Vec3::new(0.0, h + 0.02, mid),
        Vec3::new(2.0 * hw, 0.04, len),
        plaster,
    );
    for x in [-hw, hw] {
        block(
            s,
            slab,
            Vec3::new(x, h / 2.0, mid),
            Vec3::new(0.08, h, len),
            plaster,
        );
    }
    // Doors down the walls, so distance has landmarks to fade.
    let door = catalog_material("walnut", Finish::Raw, 0.0, 0).with_roughness(0.5);
    for k in 0..HALL_BULBS {
        let z = -1.5 - 3.5 * f64::from(k);
        let x = if k % 2 == 0 { -hw + 0.05 } else { hw - 0.05 };
        block(
            s,
            slab,
            Vec3::new(x, 1.0, z),
            Vec3::new(0.04, 2.0, 0.9),
            door,
        );
    }
    // The far end: an overcast window, bright but not blinding, so the
    // fog can be seen to swallow it.
    let sky = Material::emissive(crate::camera_scene::SKY, 1.0, 150.0);
    block(
        s,
        slab,
        Vec3::new(0.0, 1.3, 1.0 - len),
        Vec3::new(2.0 * hw, h, 0.04),
        sky,
    );
    // Ceiling bulbs.
    let ball = s.add_mesh(Mesh::sphere(0.04, 10, 14));
    for k in 0..HALL_BULBS {
        let at = Vec3::new(0.0, h - 0.15, -1.0 - 3.5 * f64::from(k));
        let glass = Material::emissive(TUNGSTEN, 1.0, bulb_nits(600.0, 0.04) as f32);
        s.add_node(ball, Mat4::translation(at), glass);
        s.lights.push(LightSource::Point {
            position: at,
            lumens: 600.0,
            range: 9.0,
            color: TUNGSTEN,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOMS: [AirRoom; 3] = [AirRoom::Sunbeam, AirRoom::Study, AirRoom::Hallway];

    /// Rooms are numbered 0, 1, 2 for the page; anything else is no room.
    #[test]
    fn rooms_round_trip_through_their_numbers() {
        for r in ROOMS {
            assert_eq!(AirRoom::from_index(r as u32), Some(r));
        }
        assert_eq!(AirRoom::from_index(3), None);
    }

    /// Every room has air to show when it is on, and none when it is off:
    /// switching the air off must leave exactly the same room and lights
    /// in perfectly clear air, so the comparison is fair.
    #[test]
    fn air_switches_on_and_off_and_nothing_else_changes() {
        for r in ROOMS {
            let on = air_scene(r, true);
            let off = air_scene(r, false);
            assert!(on.medium.is_active(), "{r:?}");
            assert!(!off.medium.is_active(), "{r:?}");
            assert!(off.motes.is_none());
            assert_eq!(on.lights, off.lights);
            assert_eq!(on.shadows, off.shadows);
        }
        assert!(air_scene(AirRoom::Sunbeam, true).motes.is_some());
    }

    /// The hallway's fog makes the textbook example: at 0.1 per metre of
    /// scattering, the far window, 20 m away, is dimmed to well under a
    /// quarter of its brightness.
    #[test]
    fn the_hallway_fog_hides_its_far_end() {
        let m = room_medium(AirRoom::Hallway);
        let sigma_t = m.scattering + m.absorption;
        let t = simbiguity_render::media::transmittance(sigma_t, HALL_LENGTH);
        assert!(t < 0.25, "{t}");
    }
}
