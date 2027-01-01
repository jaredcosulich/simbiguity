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

use std::cell::RefCell;

use simbiguity_math::Vec3;
use simbiguity_render::media::DensityVolume;
use simbiguity_render::{Material, Medium, MeshId, Motes, Probes, Scene};

use crate::camera_scene::{bulb_nits, SUN, TUNGSTEN};
use crate::shadows_scene::{window_room, SUN_TOWARD};
use crate::surface_weather_scenes::{
    add_at, add_block as block, add_boxes, add_point_light, add_shadow, add_sphere, add_spot_light,
    add_sun_light, add_unit_cube, cat_raw, cat_raw_tinted,
};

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

thread_local! {
    static PARKED_PROBES: RefCell<[Option<Probes>; 3]> =
        const { RefCell::new([None, None, None]) };
}

/// Takes previously parked irradiance probes for `room`, or bakes them once
/// from `scene`. Each room's static geometry and lights are identical with
/// air on or off, so moving probes across `AirView` drop/rebuild avoids both
/// repeated CPU ray tracing and `Probes::clone` WASM codegen.
pub(crate) fn take_or_bake_room_probes(room: AirRoom, scene: &Scene) -> Option<Probes> {
    PARKED_PROBES
        .with(|c| c.borrow_mut()[room as usize].take())
        .or_else(|| Probes::auto_for(scene))
}

/// Parks `probes` for `room` so the next `AirView::new` for the same room
/// (e.g. toggling air or switching back) reuses them without re-baking.
pub(crate) fn park_room_probes(room: AirRoom, probes: Option<Probes>) {
    if let Some(p) = probes {
        PARKED_PROBES.with(|c| c.borrow_mut()[room as usize] = Some(p));
    }
}

/// Room `room`, with its medium (and the dust motes, in the sunbeam room)
/// when `air` is true, or perfectly clear air when it is false.
pub fn air_scene(room: AirRoom, air: bool) -> Scene {
    let mut s = crate::surface_weather_scenes::scene_black();
    let slab = add_unit_cube(&mut s);
    let plaster = cat_raw("lime-plaster", 0.9);
    let oak = cat_raw("oak", 0.55);
    match room {
        AirRoom::Sunbeam => {
            s.ev100 = 11.5;
            s.ambient_lux = 900.0;
            window_room(&mut s, slab, plaster, oak);
            add_sun_light(&mut s, SUN_TOWARD, SUN_LUX, SUN);
            add_shadow(&mut s, 0, simbiguity_render::shadow::SUN_ANGULAR_RADIUS);
            if air {
                let speck = add_sphere(&mut s, 1.0, 4, 6);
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
    s.probes = take_or_bake_room_probes(room, &s);
    crate::surface_weather_scenes::apply_look(&mut s, 0.0);
    s
}

/// A 5 × 5 m study: floor, ceiling, four walls, a desk with a lamp leaning
/// over it, a chair and a bookcase. The lamp is the only light.
fn study(s: &mut Scene, slab: MeshId, plaster: Material, oak: Material) {
    let wood = cat_raw("walnut", 0.45);
    let leather = cat_raw_tinted("leather", 0.6, [1.15, 0.70, 0.55]);
    let brass = cat_raw("brass", 0.35);
    // 0 oak, 1 plaster, 2 wood, 3 leather, 4 brass
    const BOXES: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.0, -0.02, 0.0], [5.0, 0.04, 5.0], 0),
        ([0.0, 2.62, 0.0], [5.0, 0.04, 5.0], 1),
        ([0.0, 1.3, -2.5], [5.0, 2.6, 0.08], 1),
        ([0.0, 1.3, 2.5], [5.0, 2.6, 0.08], 1),
        ([-2.5, 1.3, 0.0], [0.08, 2.6, 5.0], 1),
        ([2.5, 1.3, 0.0], [0.08, 2.6, 5.0], 1),
        ([0.0, 0.74, -0.9], [1.4, 0.04, 0.7], 2),
        ([-0.65, 0.36, -1.2], [0.05, 0.72, 0.05], 2),
        ([0.65, 0.36, -1.2], [0.05, 0.72, 0.05], 2),
        ([-0.65, 0.36, -0.6], [0.05, 0.72, 0.05], 2),
        ([0.65, 0.36, -0.6], [0.05, 0.72, 0.05], 2),
        ([-0.35, 0.8, -1.0], [0.25, 0.08, 0.32], 3),
        ([-0.3, 0.87, -1.0], [0.22, 0.06, 0.3], 2),
        ([-2.3, 1.0, -0.6], [0.35, 2.0, 1.6], 2),
        ([0.1, 0.46, -0.05], [0.45, 0.04, 0.45], 2),
        ([0.1, 0.75, 0.18], [0.45, 0.55, 0.04], 2),
        ([-0.1, 0.22, -0.25], [0.04, 0.44, 0.04], 2),
        ([0.3, 0.22, -0.25], [0.04, 0.44, 0.04], 2),
        ([-0.1, 0.22, 0.15], [0.04, 0.44, 0.04], 2),
        ([0.3, 0.22, 0.15], [0.04, 0.44, 0.04], 2),
        ([0.45, 0.78, -1.1], [0.14, 0.03, 0.14], 4),
        ([0.45, 1.15, -1.1], [0.025, 0.75, 0.025], 4),
        ([0.3, 1.56, -0.82], [0.025, 0.025, 0.6], 4),
    ];
    add_boxes(s, slab, &[oak, plaster, wood, leather, brass], BOXES);
    let glass = Material::emissive(TUNGSTEN, 1.0, bulb_nits(LAMP_LUMENS, 0.02) as f32);
    let ball = add_sphere(s, 0.02, 10, 14);
    add_at(s, ball, LAMP_AT, glass);
    let down = Vec3::new(0.05, -1.0, -0.25).normalize().unwrap_or(Vec3::Y);
    add_spot_light(s, LAMP_AT, down, LAMP_LUMENS, 25.0, 40.0, TUNGSTEN);
    add_shadow(s, 0, 0.02);
}

/// A corridor 2 m wide and [`HALL_LENGTH`] long running away along −z,
/// with a bulb every 3.5 m and a bright window at the far end.
fn hallway(s: &mut Scene, slab: MeshId, plaster: Material, oak: Material) {
    let sky = Material::emissive(crate::camera_scene::SKY, 1.0, 150.0);
    // 0 oak, 1 plaster, 2 sky; hw=1.0, h=2.6, len=20.0, mid=-9.0
    const SHELL: &[([f32; 3], [f32; 3], u8)] = &[
        ([0.0, -0.02, -9.0], [2.0, 0.04, 20.0], 0),
        ([0.0, 2.62, -9.0], [2.0, 0.04, 20.0], 1),
        ([-1.0, 1.3, -9.0], [0.08, 2.6, 20.0], 1),
        ([1.0, 1.3, -9.0], [0.08, 2.6, 20.0], 1),
        ([0.0, 1.3, -19.0], [2.0, 2.6, 0.04], 2),
    ];
    add_boxes(s, slab, &[oak, plaster, sky], SHELL);
    let door = cat_raw("walnut", 0.5);
    let glass = Material::emissive(TUNGSTEN, 1.0, bulb_nits(600.0, 0.04) as f32);
    let ball = add_sphere(s, 0.04, 10, 14);
    for k in 0..HALL_BULBS {
        let z = -1.5 - 3.5 * f64::from(k);
        let x = if k % 2 == 0 { -0.95 } else { 0.95 };
        block(
            s,
            slab,
            Vec3::new(x, 1.0, z),
            Vec3::new(0.04, 2.0, 0.9),
            door,
        );
        let at = Vec3::new(0.0, 2.45, -1.0 - 3.5 * f64::from(k));
        add_at(s, ball, at, glass);
        add_point_light(s, at, 600.0, 9.0, TUNGSTEN);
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

    /// Parked irradiance probes match a fresh `Probes::auto_for` bake on every
    /// room and stay identical when moved across an air on/off rebuild.
    #[test]
    fn parked_room_probes_match_fresh_bake_and_air_toggle() {
        for r in ROOMS {
            let mut on = air_scene(r, true);
            let mut probe_check = on.clone();
            probe_check.probes = None;
            let fresh = Probes::auto_for(&probe_check);
            assert_eq!(on.probes, fresh, "baked probes diverged for {r:?}");
            park_room_probes(r, on.probes.take());
            let off = air_scene(r, false);
            assert_eq!(
                off.probes, fresh,
                "parked probes diverged across air toggle for {r:?}"
            );
            park_room_probes(r, None);
        }
    }
}
