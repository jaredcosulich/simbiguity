//! The browser bridge for cloth and rope: build one of the ready-made
//! scenes ([`simbiguity_physics::cloth_scenes::ClothScene`]) as a session,
//! and set the breeze blowing on it.
//!
//! Like every bridge export these are plain Rust functions, so the tests
//! below call them natively exactly as the JS demo does over WASM.

use crate::session::{insert_or_fail, map_error, with_session, with_session_ref, Session};
use crate::status::OK;
use simbiguity_physics::PhysicsError;
use simbiguity_physics_view::PhysicsView;

fn create_cloth_scene(kind: u32) -> Result<Session, PhysicsError> {
    use simbiguity_physics::cloth_scenes::ClothScene;
    let scene = ClothScene::from_index(kind).ok_or(PhysicsError::InvalidParameter)?;
    let world = scene.build()?;
    let (target, distance) = scene.framing();
    let mut view = PhysicsView::new();
    view.camera.target = target;
    view.camera.distance = distance;
    view.camera.yaw = 0.6;
    view.camera.pitch = 0.25;
    let mut session = Session::from_world_with_view(world, view);
    if matches!(scene, ClothScene::HangingChain) {
        session.init_chain_tracker();
    }
    Ok(session)
}

/// A cloth or rope scene: `0` curtain, `1` rope, `2` tablecloth, `3`
/// flag, `4` hanging chain ([`simbiguity_physics::cloth_scenes::ClothScene`]).
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_cloth_scene(kind: u32) -> u32 {
    insert_or_fail(create_cloth_scene(kind))
}

/// Hanging-chain swing-period readout in seconds: `0` returns the live
/// period computed from the last two zero crossings of the free end
/// (`NaN` before two crossings have occurred), and `1` returns Bernoulli's
/// hanging-chain period `4π √(L/g) / j₀,₁`. Returns `NaN` for invalid
/// handles, non-chain scenes, or unknown indices.
#[no_mangle]
pub extern "C" fn physics_hanging_chain_readout(h: u32, index: u32) -> f64 {
    with_session_ref(h, f64::NAN, |s| {
        s.chain_tracker.as_ref().map_or(f64::NAN, |t| match index {
            0 => t.live_period(),
            1 => t.bernoulli_period(),
            _ => f64::NAN,
        })
    })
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

    /// Each of the five scene numbers gives a live session handle (handles
    /// start at 1), and a number with no scene gives 0, the bridge's "no
    /// session" answer, with the error recorded for JS to read.
    #[test]
    fn new_cloth_scene_gives_a_handle_for_each_scene_and_zero_otherwise() {
        for kind in 0..5 {
            let h = physics_new_cloth_scene(kind);
            assert!(h > 0, "scene {kind}");
            physics_free(h);
        }
        assert_eq!(physics_new_cloth_scene(5), 0);
    }

    /// `physics_hanging_chain_readout` exposes Bernoulli's 1.668368 s period
    /// immediately on scene 4, measures the live swing period after two zero
    /// crossings, and returns `NaN` for non-chain scenes, out-of-range
    /// indices, and invalid or freed handles.
    #[test]
    fn hanging_chain_readout_reports_bernoulli_live_period_and_nan_guards() {
        let curtain = physics_new_cloth_scene(0);
        assert!(physics_hanging_chain_readout(curtain, 0).is_nan());
        assert!(physics_hanging_chain_readout(curtain, 1).is_nan());
        physics_free(curtain);

        let h = physics_new_cloth_scene(4);
        assert!(h > 0);
        assert!(physics_hanging_chain_readout(h, 0).is_nan());
        let bernoulli = physics_hanging_chain_readout(h, 1);
        assert!(
            (bernoulli - 1.668_368).abs() < 1e-5,
            "bernoulli={bernoulli}"
        );
        assert!(physics_hanging_chain_readout(h, 2).is_nan());
        assert!(physics_hanging_chain_readout(0, 1).is_nan());

        for _ in 0..120 {
            assert_eq!(physics_advance(h, 1.0 / 60.0), OK);
        }
        let live = physics_hanging_chain_readout(h, 0);
        assert!(live.is_finite(), "expected finite live period after 2 s");
        assert!(
            (live - bernoulli).abs() / bernoulli < 0.005,
            "live={live} vs bernoulli={bernoulli}"
        );
        assert_eq!(physics_free(h), OK);
        assert!(physics_hanging_chain_readout(h, 1).is_nan());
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
