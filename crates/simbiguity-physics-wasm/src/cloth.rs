//! The browser bridge for cloth and rope: build one of the ready-made
//! scenes ([`simbiguity_physics::cloth_scenes::ClothScene`]) as a session,
//! and set the breeze blowing on it.
//!
//! Like every bridge export these are plain Rust functions, so the tests
//! below call them natively exactly as the JS demo does over WASM.

use crate::status::OK;
use crate::{insert, map_error, with_session, Session};
use simbiguity_physics::PhysicsError;
use simbiguity_physics_view::PhysicsView;
use simbiguity_render::FrameBuf;
use std::vec::Vec;

fn create_cloth_scene(kind: u32) -> Result<Session, PhysicsError> {
    use simbiguity_physics::cloth_scenes::ClothScene;
    let scene = ClothScene::from_index(kind).ok_or(PhysicsError::InvalidParameter)?;
    let world = scene.build()?;
    let e = world.compute_energy();
    let (target, distance) = scene.framing();
    let mut view = PhysicsView::new();
    view.camera.target = target;
    view.camera.distance = distance;
    view.camera.yaw = 0.6;
    view.camera.pitch = 0.25;
    Ok(Session {
        world,
        view,
        commands: simbiguity_render::CommandBuffer::new(),
        frame_buf: FrameBuf::new(),
        time: 0.0,
        step_time_ms: 0.0,
        results: [
            e.kinetic,
            e.potential_gravity,
            e.potential_spring,
            e.total(),
        ],
        positions_buf: Vec::new(),
    })
}

/// A cloth or rope scene: `0` curtain, `1` rope, `2` tablecloth, `3`
/// flag ([`simbiguity_physics::cloth_scenes::ClothScene`]). Returns a
/// handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_cloth_scene(kind: u32) -> u32 {
    match create_cloth_scene(kind) {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
}

/// Sets a breeze of `speed` m/s along `+z` on every cloth in the session,
/// from the next step on. Wind is an input like a push, so a replay that
/// feeds the same breeze at the same step gets the same cloth.
#[no_mangle]
pub extern "C" fn physics_set_wind(h: u32, speed: f64) -> i32 {
    if !speed.is_finite() {
        return map_error(PhysicsError::InvalidParameter);
    }
    with_session(h, |s| {
        simbiguity_physics::cloth_scenes::set_breeze(&mut s.world, speed);
        OK
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::ERR_HANDLE;
    use crate::{physics_advance, physics_encode, physics_free, physics_mesh_count};
    use simbiguity_math::vec::Vec3;

    /// Each of the four scene numbers gives a live session handle (handles
    /// start at 1), and a number with no scene gives 0, the bridge's "no
    /// session" answer, with the error recorded for JS to read.
    #[test]
    fn new_cloth_scene_gives_a_handle_for_each_scene_and_zero_otherwise() {
        for kind in 0..4 {
            let h = physics_new_cloth_scene(kind);
            assert!(h > 0, "scene {kind}");
            physics_free(h);
        }
        assert_eq!(physics_new_cloth_scene(4), 0);
    }

    /// A curtain session steps, and encoding a frame both produces draw
    /// commands and registers the curtain's mesh, which the JS loop then
    /// uploads once and rewrites every frame.
    #[test]
    fn cloth_scene_steps_and_encodes_a_mesh() {
        let h = physics_new_cloth_scene(0);
        assert_eq!(physics_advance(h, 1.0 / 60.0), OK);
        assert!(physics_encode(h, 640, 480) > 0);
        assert!(physics_mesh_count(h) >= 1);
        physics_free(h);
    }

    /// Setting the breeze reaches the cloth on the next step as a wind of
    /// that speed along +z. A wind that is not a finite number is refused
    /// with the "invalid parameter" code, and an unknown handle with the
    /// "invalid handle" code.
    #[test]
    fn set_wind_blows_along_plus_z_and_refuses_bad_input() {
        let h = physics_new_cloth_scene(0);
        assert_eq!(physics_set_wind(h, 2.5), OK);
        assert_eq!(physics_advance(h, 1.0 / 60.0), OK);
        let mut wind = Vec3::ZERO;
        with_session(h, |s| {
            wind = s.world.cloths[0].wind;
            OK
        });
        assert_eq!(wind, Vec3::new(0.0, 0.0, 2.5));
        assert_eq!(physics_set_wind(h, f64::NAN), -2);
        physics_free(h);
        assert_eq!(physics_set_wind(h, 1.0), ERR_HANDLE);
    }
}
