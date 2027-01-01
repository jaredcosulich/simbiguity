#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![deny(missing_docs)]
//! # simbiguity-physics-wasm
//!
//! The browser bridge for the physics engine: plain `extern "C"` functions
//! over shared memory, with no `wasm-bindgen`. JavaScript creates a demo
//! session (`physics_new_*`), gets back a numeric handle, steps it with
//! [`physics_advance`], reads results through pointers into WASM memory, and
//! frees it with [`physics_free`].
//!
//! Calls that can fail return an `i32` status: [`status::OK`] or a negative
//! error code, with a readable message from
//! [`status::physics_last_error_ptr`]. Constructors return handle `0` on
//! failure.
extern crate alloc;
use simbiguity_math::vec::Vec3;
use simbiguity_physics::{Integrator, ParticleId, PhysicsInput};
use simbiguity_render::encode_frame;
pub mod assets;
pub mod breakage;
pub mod cloth;
mod determinism;
pub use assets::{
    physics_mesh_count, physics_mesh_indices_len, physics_mesh_indices_ptr,
    physics_mesh_surface_len, physics_mesh_surface_ptr, physics_mesh_vertices_len,
    physics_mesh_vertices_ptr, physics_texture_count, physics_texture_height,
    physics_texture_pixels_len, physics_texture_pixels_ptr, physics_texture_srgb,
    physics_texture_width,
};
pub use determinism::{physics_det_probe, physics_det_replay, physics_fingerprint};
pub mod granular;
pub mod hands;
pub mod mechanisms;
pub mod presets;
pub use presets::{
    physics_new_ball_pit, physics_new_binary, physics_new_box_drop, physics_new_chain,
    physics_new_cloth, physics_new_cradle, physics_new_double_pendulum,
    physics_new_driven_oscillator, physics_new_figure_eight, physics_new_orbit,
    physics_new_pendulum, physics_new_projectile, physics_new_rolling_ramp,
    physics_new_sliding_block, physics_new_spring_mass, physics_new_tennis_racket,
    physics_set_cradle_speed, physics_set_driven_oscillator_c, physics_set_driven_oscillator_omega,
    physics_set_pendulum_angle,
};
mod session;
pub use session::{physics_tennis_racket_readout, Session};
pub mod smooth;
pub mod softbody;
/// Status codes and the last-error message shared by every export.
pub mod status;
mod trackers;
use session::{map_error, remove, with_session};
use status::{fail, OK};

/// Chooses the integrator: `0` velocity Verlet, `1` symplectic Euler, `2`
/// explicit Euler. Returns [`status::OK`], or `-2` for an unknown kind.
#[no_mangle]
pub extern "C" fn physics_set_integrator(h: u32, kind: u32) -> i32 {
    with_session(h, |s| {
        s.world.integrator = match kind {
            0 => Integrator::VelocityVerlet,
            1 => Integrator::SymplecticEuler,
            2 => Integrator::ExplicitEuler,
            _ => return fail(-2, "invalid integrator".into()),
        };
        OK
    })
}

/// Pushes particle `index` with force (`fx`, `fy`, `fz`) newtons during the
/// next step. The push is queued as an input so replays stay deterministic.
#[no_mangle]
pub extern "C" fn physics_push(h: u32, index: u32, fx: f64, fy: f64, fz: f64) -> i32 {
    with_session(h, |s| {
        s.world.apply(PhysicsInput::Push {
            index: ParticleId(index as usize),
            force: Vec3::new(fx, fy, fz),
        });
        OK
    })
}

/// Steps the world forward by `dt` seconds, then refreshes the energy
/// results and particle positions. Returns [`status::OK`] or an error code
/// (for example for a non-positive `dt`).
#[no_mangle]
pub extern "C" fn physics_advance(h: u32, dt: f64) -> i32 {
    with_session(h, |s| {
        #[cfg(not(target_arch = "wasm32"))]
        let start = std::time::Instant::now();

        if let Err(e) = s.world.step(dt) {
            return map_error(e);
        }
        s.time += dt;
        s.update_flip_tracker();
        s.update_chain_tracker();
        s.refresh_buffers();

        #[cfg(not(target_arch = "wasm32"))]
        {
            s.step_time_ms = start.elapsed().as_secs_f64() * 1000.0;
        }

        OK
    })
}

/// Rebuilds the scene and encodes one frame's draw commands for a
/// `width` × `height` pixel canvas. Returns the number of `u32` command
/// words (read them via [`physics_commands_ptr`]).
#[no_mangle]
pub extern "C" fn physics_encode(h: u32, width: u32, height: u32) -> i32 {
    with_session(h, |s| {
        s.view.update(&s.world);
        s.commands.clear();
        encode_frame(
            &s.view.scene,
            &s.view.camera,
            width,
            height,
            &mut s.frame_buf,
            &mut s.commands,
        );
        s.commands.words().len() as i32
    })
}

/// Address of the draw-command buffer from the last [`physics_encode`], for
/// the JavaScript WebGL executor to replay. Null for a bad handle.
#[no_mangle]
pub extern "C" fn physics_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_session(h, |s| {
        ptr = s.commands.words().as_ptr();
        OK
    });
    ptr
}

/// Points the orbit camera: `yaw_deg` around and `pitch_deg` up/down (in
/// degrees), from `distance` metres away. Out-of-range values are clamped.
#[no_mangle]
pub extern "C" fn physics_set_camera(h: u32, yaw_deg: f64, pitch_deg: f64, distance: f64) -> i32 {
    with_session(h, |s| {
        let c = &mut s.view.camera;
        c.yaw = yaw_deg.to_radians();
        c.pitch = pitch_deg.to_radians();
        c.distance = distance;
        c.clamp();
        OK
    })
}

/// Address of four `f64` energies in joules: kinetic, gravitational
/// potential, spring potential, total. Updated by [`physics_advance`].
/// Null for a bad handle.
#[no_mangle]
pub extern "C" fn physics_results_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with_session(h, |s| {
        ptr = s.results.as_ptr();
        OK
    });
    ptr
}

/// Destroys a session and frees its memory; the handle becomes invalid and
/// may be reused. Returns [`status::OK`] or [`status::ERR_HANDLE`].
#[no_mangle]
pub extern "C" fn physics_free(h: u32) -> i32 {
    remove(h)
}

/// Simulated time elapsed in the session, in seconds (0 for a bad handle).
#[no_mangle]
pub extern "C" fn physics_time(h: u32) -> f64 {
    let mut t = 0.0;
    with_session(h, |s| {
        t = s.world.time();
        OK
    });
    t
}

/// Wall-clock milliseconds the last [`physics_advance`] took. Only measured
/// natively; in the browser it stays 0 (JavaScript times steps itself).
#[no_mangle]
pub extern "C" fn physics_step_time_ms(h: u32) -> f64 {
    let mut t = 0.0;
    with_session(h, |s| {
        t = s.step_time_ms;
        OK
    });
    t
}

/// Number of particles in the world (0 for a bad handle).
#[no_mangle]
pub extern "C" fn physics_particle_count(h: u32) -> i32 {
    let mut count = 0;
    with_session(h, |s| {
        count = s.world.particles.len() as i32;
        OK
    });
    count
}

/// Address of the particle positions as `x, y, z` `f64` triples in metres,
/// [`physics_particle_count`] of them, refreshed by [`physics_advance`].
#[no_mangle]
pub extern "C" fn physics_positions_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with_session(h, |s| {
        ptr = s.positions_buf.as_ptr();
        OK
    });
    ptr
}

/// Number of `f64` values in the impact buffer from the last
/// [`physics_advance`] (5 per impact: impulse N·s, closing speed m/s, x, y,
/// kind `0` = ball–ball or `1` = ball–floor). Zero for a bad handle.
#[no_mangle]
pub extern "C" fn physics_impacts_len(h: u32) -> i32 {
    let mut len = 0;
    with_session(h, |s| {
        len = s.impacts_buf.len() as i32;
        OK
    });
    len
}

/// Address of the impact buffer from the last [`physics_advance`], containing
/// [`physics_impacts_len`] `f64` values (5 per impact). Null for a bad handle.
#[no_mangle]
pub extern "C" fn physics_impacts_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with_session(h, |s| {
        ptr = s.impacts_buf.as_ptr();
        OK
    });
    ptr
}

/// Size of the total linear momentum |Σ m·v| of the unpinned particles, in
/// kg·m/s. With no outside forces it should stay constant.
#[no_mangle]
pub extern "C" fn physics_momentum(h: u32) -> f64 {
    let mut p = 0.0;
    with_session(h, |s| {
        let mut px = 0.0;
        let mut py = 0.0;
        let mut pz = 0.0;
        for part in &s.world.particles {
            if !part.pinned {
                px += part.mass * part.velocity.x;
                py += part.mass * part.velocity.y;
                pz += part.mass * part.velocity.z;
            }
        }
        p = (px * px + py * py + pz * pz).sqrt();
        OK
    });
    p
}

/// Accepted for API compatibility but currently does nothing; always
/// returns [`status::OK`]. Slow motion is done by passing a smaller `dt` to
/// [`physics_advance`].
#[no_mangle]
pub extern "C" fn physics_set_time_scale(_h: u32, _scale: f64) -> i32 {
    OK
}

/// Sets the bounciness `r` (0 = dead stop, 1 = perfect bounce) of the
/// ground and every particle.
#[no_mangle]
pub extern "C" fn physics_set_restitution(h: u32, r: f64) -> i32 {
    with_session(h, |s| {
        if let Some(ref mut g) = s.world.ground {
            g.restitution = r;
        }
        for p in &mut s.world.particles {
            p.restitution = r;
        }
        OK
    })
}

/// Sets the ground's friction coefficient `f` (unitless), if there is a
/// ground.
#[no_mangle]
pub extern "C" fn physics_set_friction(h: u32, f: f64) -> i32 {
    with_session(h, |s| {
        if let Some(ref mut g) = s.world.ground {
            g.friction = f;
        }
        OK
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::ERR_HANDLE;

    /// The browser bridge works end to end without a browser: create a
    /// pendulum (two particles, at rest, so time 0 and momentum 0), read its
    /// position buffer, advance one 16 ms frame and see time move forward,
    /// then free it. Bridge functions are plain Rust, so they test natively.
    #[test]
    fn test_bridge_exports() {
        let h = physics_new_pendulum();
        assert!(physics_time(h) == 0.0);
        assert!(physics_particle_count(h) == 2);
        assert!(physics_momentum(h) == 0.0);
        let ptr = physics_positions_ptr(h);
        assert!(!ptr.is_null());
        physics_advance(h, 0.016);
        assert!(physics_time(h) > 0.0);
        assert!(physics_step_time_ms(h) >= 0.0);
        physics_free(h);
    }

    /// The pendulum demo can run for 10 seconds of frames (600 steps at
    /// 60 fps) and every step reports success. A panic in WASM kills the
    /// whole page, so the demo must never hit one in normal use.
    #[test]
    fn pendulum_preset_steps_without_panicking() {
        let h = physics_new_pendulum();
        assert_ne!(h, 0);
        for _ in 0..600 {
            assert!(physics_advance(h, 1.0 / 60.0) >= 0);
        }
        physics_free(h);
    }

    /// The bridge survives careless callers. 10,000 seeded-random calls
    /// (advance, free, push, draw, read results) are made on fresh, freed
    /// and invalid (0) handles in any order, and none may panic: bad
    /// handles must return an error code, because JavaScript can pass
    /// anything across the boundary.
    #[test]
    fn bridge_stress_test() {
        struct Lcg(u32);
        impl Lcg {
            fn next(&mut self) -> u32 {
                self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
                self.0
            }
            fn chance(&mut self, p: f64) -> bool {
                (self.next() as f64 / u32::MAX as f64) < p
            }
        }
        let mut rng = Lcg(0x1337);
        for _ in 0..10000 {
            let op = rng.next() % 6;
            let h = if rng.chance(0.8) {
                physics_new_pendulum()
            } else {
                0
            };
            match op {
                0 => {
                    physics_advance(h, 0.016);
                }
                1 => {
                    physics_free(h);
                }
                2 => {
                    physics_push(h, 0, 1.0, 0.0, 0.0);
                }
                3 => {
                    physics_encode(h, 800, 600);
                }
                4 => {
                    physics_results_ptr(h);
                }
                5 => {
                    physics_mesh_count(h);
                }
                _ => unreachable!(),
            }
        }
    }

    /// A circular orbit closes on itself. The planet starts at (1, 0) around
    /// a sun with G M = 1, so its circular speed is v = sqrt(G M / r) = 1 and
    /// its period is T = 2 pi r / v = 2 pi. After 2 pi seconds of 1 ms steps
    /// it must be back at (1, 0) to within 0.001.
    #[test]
    fn orbit_returns_to_start() {
        let h = physics_new_orbit();
        assert_ne!(h, 0);
        let dt = 1e-3;
        let steps = (core::f64::consts::TAU / dt) as usize;
        for _ in 0..steps {
            physics_advance(h, dt);
        }
        with_session(h, |s| {
            let pos = s.world.particles[0].position;
            assert!((pos.x - 1.0).abs() < 1e-3);
            assert!((pos.y - 0.0).abs() < 1e-3);
            OK
        });
        physics_free(h);
    }

    /// Two equal stars circle their shared centre. Each 1 kg star is 1 m
    /// from the centre, 2 m apart, so gravity gives 1 / 2^2 = 0.25 N, which
    /// must equal m v^2 / r: v = 0.5 m/s and T = 2 pi * 1 / 0.5 = 4 pi s.
    /// After one period the first star is back at (1, 0).
    #[test]
    fn binary_returns_to_start() {
        let h = physics_new_binary();
        assert_ne!(h, 0);
        let dt = 1e-3;
        // Separation = 2, G=1, mass=1. Orbit velocity is 0.5. Period = 2*pi*r / v = 2*pi*1 / 0.5 = 4*pi.
        let steps = (4.0 * core::f64::consts::PI / dt) as usize;
        for _ in 0..steps {
            physics_advance(h, dt);
        }
        with_session(h, |s| {
            let pos = s.world.particles[0].position;
            assert!((pos.x - 1.0).abs() < 1e-2);
            assert!((pos.y - 0.0).abs() < 1e-2);
            OK
        });
        physics_free(h);
    }

    /// The figure-eight three-body orbit (found by Chenciner and Montgomery
    /// in 2000): three equal masses chase each other along one figure-eight
    /// path. Its known period is about 6.3259, so after that long the first
    /// body must be back near its published start (0.97000436, -0.24308753).
    /// Three-body motion is chaotic, so this checks the integrator closely.
    #[test]
    fn figure_eight_returns_to_start() {
        let h = physics_new_figure_eight();
        assert_ne!(h, 0);
        let dt = 1e-3;
        let t = 6.32591; // from plan
        let steps = (t / dt) as usize;
        for _ in 0..steps {
            physics_advance(h, dt);
        }
        with_session(h, |s| {
            let pos = s.world.particles[0].position;
            assert!((pos.x - 0.97000436).abs() < 1e-2);
            assert!((pos.y - -0.24308753).abs() < 1e-2);
            OK
        });
        physics_free(h);
    }

    /// Why the engine uses Verlet: run the same orbit for 1,000 steps of
    /// 10 ms with explicit Euler and with Verlet. Euler steadily adds energy,
    /// so its planet spirals outward; Verlet keeps the total energy nearly
    /// constant. The Verlet run's energy drift must be smaller.
    #[test]
    fn orbit_preset_energy_drift_euler_vs_verlet() {
        let euler = physics_new_orbit();
        physics_set_integrator(euler, 2); // 2 = explicit euler

        let verlet = physics_new_orbit();
        physics_set_integrator(verlet, 0); // 0 = verlet (default)

        let dt = 0.01;
        let steps = 1000;

        let mut euler_drift = 0.0;
        let mut verlet_drift = 0.0;

        let mut e0_euler = 0.0;
        with_session(euler, |s| {
            e0_euler = s.world.compute_energy().total();
            OK
        });
        for _ in 0..steps {
            physics_advance(euler, dt);
        }
        with_session(euler, |s| {
            let e1 = s.world.compute_energy().total();
            euler_drift = (e1 - e0_euler).abs();
            OK
        });

        let mut e0_verlet = 0.0;
        with_session(verlet, |s| {
            e0_verlet = s.world.compute_energy().total();
            OK
        });
        for _ in 0..steps {
            physics_advance(verlet, dt);
        }
        with_session(verlet, |s| {
            let e1 = s.world.compute_energy().total();
            verlet_drift = (e1 - e0_verlet).abs();
            OK
        });

        physics_free(euler);
        physics_free(verlet);

        assert!(
            verlet_drift < euler_drift,
            "Verlet drift {} should be less than Euler drift {}",
            verlet_drift,
            euler_drift
        );
    }

    /// Exercises the mesh-surface and procedural-texture bridge exports on a
    /// valid encoded session, out-of-bounds indices, and an invalid handle.
    #[test]
    fn mesh_surface_and_texture_exports_cover_valid_and_invalid_queries() {
        let h = physics_new_pendulum();
        assert_ne!(h, 0);
        assert!(physics_encode(h, 320, 200) > 0);

        let mc = physics_mesh_count(h);
        assert!(mc > 0);
        assert!(!physics_mesh_surface_ptr(h, 0).is_null());
        assert!(physics_mesh_surface_len(h, 0) >= 0);
        assert!(physics_mesh_surface_ptr(h, mc as u32 + 5).is_null());
        assert_eq!(physics_mesh_surface_len(h, mc as u32 + 5), 0);

        let tc = physics_texture_count(h);
        assert!(tc > 0);
        for i in 0..(tc as u32) {
            let w = physics_texture_width(h, i);
            let ht = physics_texture_height(h, i);
            let srgb = physics_texture_srgb(h, i);
            let ptr = physics_texture_pixels_ptr(h, i);
            let len = physics_texture_pixels_len(h, i);
            assert!(w > 0 && ht > 0);
            assert!(srgb == 0 || srgb == 1);
            assert!(!ptr.is_null());
            assert_eq!(len, w * ht * 4);
        }

        let oob = tc as u32 + 5;
        assert_eq!(physics_texture_width(h, oob), -1);
        assert_eq!(physics_texture_height(h, oob), -1);
        assert_eq!(physics_texture_srgb(h, oob), -1);
        assert!(physics_texture_pixels_ptr(h, oob).is_null());
        assert_eq!(physics_texture_pixels_len(h, oob), -1);

        assert!(physics_mesh_surface_ptr(0, 0).is_null());
        assert_eq!(physics_mesh_surface_len(0, 0), 0);
        assert_eq!(physics_texture_count(0), ERR_HANDLE);
        assert_eq!(physics_texture_width(0, 0), ERR_HANDLE);
        assert_eq!(physics_texture_height(0, 0), ERR_HANDLE);
        assert_eq!(physics_texture_srgb(0, 0), ERR_HANDLE);
        assert!(physics_texture_pixels_ptr(0, 0).is_null());
        assert_eq!(physics_texture_pixels_len(0, 0), ERR_HANDLE);

        assert_eq!(physics_free(h), OK);
    }
}

#[cfg(test)]
mod tests_physics_wasm_extra {
    use super::*;
    use crate::presets::create_double_pendulum;
    /// Creating a pendulum returns a usable handle. Handles start at 1,
    /// because 0 is reserved to mean "failed", so JavaScript can check for
    /// an error with a simple `if (h === 0)`.
    #[test]
    fn test_phys_wasm_basic() {
        assert!(physics_new_pendulum() > 0);
    }

    /// The double pendulum hangs from a pivot at y = 5 on two 2 m rods, so
    /// its tip can reach anywhere within 4 m of the pivot. The opening camera
    /// must keep that whole circle inside the 640 × 400 canvas: otherwise the
    /// pendulum leaves the picture every time it swings up, and what a
    /// learner (or a screenshot) sees depends on the moment they look.
    #[test]
    fn double_pendulum_camera_frames_the_whole_reach() {
        let s = create_double_pendulum(0.0).expect("double pendulum builds");
        let (w, h) = (640.0, 400.0);
        let pivot = Vec3::new(0.0, 5.0, 0.0);
        for step in 0..72 {
            let a = f64::from(step) * core::f64::consts::TAU / 72.0;
            let p = pivot + Vec3::new(4.0 * a.cos(), 4.0 * a.sin(), 0.0);
            let (x, y) = s
                .view
                .camera
                .project(p, w, h)
                .expect("reach point is in front of the camera");
            assert!(
                (0.0..=w).contains(&x) && (0.0..=h).contains(&y),
                "point at angle {a:.2} projects to ({x:.0}, {y:.0}), outside the canvas"
            );
        }
    }

    /// The chaos preset needs two pendulums for the page to compare: six
    /// particles (two pivots and four bobs), four rods, a perpendicular
    /// angular nudge on twin B's lower rod, and translucent twin materials.
    #[test]
    fn double_pendulum_preset_holds_two_pendulums() {
        let offset = 1e-9;
        let s = create_double_pendulum(offset).expect("double pendulum builds");
        assert_eq!(
            s.world.integrator,
            simbiguity_physics::Integrator::VelocityVerlet
        );
        assert_eq!(s.world.particles.len(), 6);
        assert_eq!(s.world.rods.len(), 4);

        let mid = s.world.particles[4].position;
        let tip_a = s.world.particles[2].position - mid;
        let tip_b = s.world.particles[5].position - mid;
        let angle_a = tip_a.y.atan2(tip_a.x);
        let angle_b = tip_b.y.atan2(tip_b.x);
        assert!(
            ((angle_b - angle_a) - offset).abs() < 1e-13,
            "expected lower rod angle nudge {offset}, got {}",
            angle_b - angle_a
        );
        assert!((tip_b.length() - 2.0).abs() < 1e-12);

        // Twin B (particles 3..6, rods 2..4) uses translucent materials.
        assert!(s.view.particle_materials[4].is_some_and(|m| m.alpha < 1.0));
        assert!(s.view.particle_materials[5].is_some_and(|m| m.alpha < 1.0));
        assert!(s.view.rod_materials[2].is_some_and(|m| m.alpha < 1.0));
        assert!(s.view.rod_materials[3].is_some_and(|m| m.alpha < 1.0));
    }
}

#[cfg(test)]
mod tests_driven_oscillator {
    use super::*;
    use crate::status::ERR_HANDLE;

    /// Verifies physics_new_driven_oscillator returns correct amplitude for a driven oscillator
    #[test]
    fn test_physics_new_driven_oscillator() {
        let h = physics_new_driven_oscillator(1.0, 100.0, 0.2, 1.0, 10.0);
        assert_ne!(h, 0);

        let dt = 1e-4;
        let discard_steps = (300.0 / dt) as usize;
        for _ in 0..discard_steps {
            physics_advance(h, dt);
        }

        let period = 2.0 * core::f64::consts::PI / 10.0;
        let measure_steps = (10.0 * period / dt) as usize;

        let mut max_x = f64::NEG_INFINITY;
        let mut min_x = f64::INFINITY;

        for _ in 0..measure_steps {
            physics_advance(h, dt);
            with_session(h, |s| {
                let x = s.world.particles[1].position.x - 1.0;
                if x > max_x {
                    max_x = x;
                }
                if x < min_x {
                    min_x = x;
                }
                OK
            });
        }

        let amp = (max_x - min_x) / 2.0;
        let expected = 0.5000;
        let err = (amp - expected).abs() / expected;
        assert!(
            err <= 0.01,
            "Expected {}, got {} (err {})",
            expected,
            amp,
            err
        );

        physics_free(h);
    }

    /// Tests all phys wasm bridges
    #[test]
    fn test_phys_bridges() {
        let fns = [
            physics_new_pendulum,
            physics_new_spring_mass,
            physics_new_projectile,
            physics_new_chain,
            physics_new_cradle,
            physics_new_orbit,
            physics_new_binary,
            physics_new_figure_eight,
            physics_new_sliding_block,
        ];
        for f in fns {
            let h = f();
            assert_ne!(h, 0);
            assert_eq!(physics_advance(h, 0.016), OK);
            assert!(physics_encode(h, 800, 600) > 0);
            assert!(physics_particle_count(h) > 0);
            assert!(!physics_positions_ptr(h).is_null());
            assert!(physics_momentum(h).is_finite());
            assert!(physics_time(h) > 0.0);
            assert!(physics_step_time_ms(h) >= 0.0);
            assert_eq!(physics_set_restitution(h, 0.5), OK);
            assert_eq!(physics_set_friction(h, 0.5), OK);
            assert_eq!(physics_set_integrator(h, 1), OK);
            assert_eq!(physics_set_camera(h, 0.0, 0.0, 10.0), OK);

            let mc = physics_mesh_count(h);
            assert!(mc > 0);
            assert!(!physics_mesh_vertices_ptr(h, 0).is_null());
            assert!(physics_mesh_vertices_len(h, 0) > 0);
            assert!(!physics_mesh_indices_ptr(h, 0).is_null());
            assert!(physics_mesh_indices_len(h, 0) > 0);
            assert_eq!(physics_free(h), OK);
        }

        let h = physics_new_ball_pit(5);
        assert_ne!(h, 0);
        assert_eq!(physics_free(h), OK);

        let h = physics_new_double_pendulum(0.1);
        assert_ne!(h, 0);
        assert_eq!(physics_free(h), OK);

        let h = physics_new_cloth(2);
        assert_ne!(h, 0);
        assert_eq!(physics_free(h), OK);

        let h = physics_new_driven_oscillator(1.0, 1.0, 0.1, 1.0, 1.0);
        assert_ne!(h, 0);
        assert_eq!(physics_set_driven_oscillator_omega(h, 2.0), OK);
        assert_eq!(physics_set_driven_oscillator_c(h, 0.2), OK);
        assert_eq!(physics_free(h), OK);
    }

    /// Exercises the `physics_new_tennis_racket` bridge end to end: verifies
    /// the local-axis gizmo is enabled, stepping flips the body-frame spin
    /// axis past 150° (Dzhanibekov intermediate-axis instability) while
    /// conserving world angular momentum, and `physics_encode` emits a valid
    /// frame including the body and its 3 gizmo rods.
    #[test]
    fn tennis_racket_bridge_flips_conserves_angular_momentum_and_enables_gizmo() {
        let h = physics_new_tennis_racket();
        assert_ne!(h, 0);

        let mut initial_l = Vec3::ZERO;
        let mut gizmo_on = false;
        with_session(h, |s| {
            gizmo_on = s.view.axis_gizmo;
            assert_eq!(s.world.bodies.len(), 1);
            let b = &s.world.bodies[0];
            initial_l = b.apply_inertia_world(b.angular_velocity);
            OK
        });
        assert!(gizmo_on, "tennis_racket preset must enable axis_gizmo");
        assert!(initial_l.length() > 1.0);

        let mut flipped = false;
        let mut final_l = initial_l;
        for _ in 0..2500 {
            assert_eq!(physics_advance(h, 0.002), OK);
            with_session(h, |s| {
                let b = &s.world.bodies[0];
                let w_body = b.orientation.conjugate().rotate(b.angular_velocity);
                if w_body.x < -0.866 * w_body.length() {
                    flipped = true;
                }
                final_l = b.apply_inertia_world(b.angular_velocity);
                OK
            });
            if flipped {
                break;
            }
        }
        assert!(
            flipped,
            "tennis_racket bridge preset never flipped past 150° in body frame"
        );
        let rel_l_err = (final_l - initial_l).length() / initial_l.length();
        assert!(
            rel_l_err < 1e-2,
            "world angular momentum drifted by {:.4} relative",
            rel_l_err
        );

        assert!(physics_encode(h, 640, 400) > 2);
        assert!(!physics_commands_ptr(h).is_null());
        with_session(h, |s| {
            // 1 box body + 3 axis gizmo rods (no ground in zero gravity).
            assert_eq!(s.view.scene.nodes.len(), 4);
            OK
        });
        assert_eq!(physics_free(h), OK);
    }

    /// Exercises the `physics_new_rolling_ramp` bridge end to end: the sphere
    /// drops onto the ground, friction spins it into rolling motion along +X
    /// without sinking through the floor, and `physics_encode` emits a valid
    /// frame.
    #[test]
    fn rolling_ramp_bridge_lands_rolls_and_encodes() {
        let h = physics_new_rolling_ramp();
        assert_ne!(h, 0);

        let mut start_x = 0.0;
        let mut start_y = 0.0;
        with_session(h, |s| {
            assert_eq!(s.world.bodies.len(), 1);
            start_x = s.world.bodies[0].position.x;
            start_y = s.world.bodies[0].position.y;
            OK
        });

        for _ in 0..300 {
            assert_eq!(physics_advance(h, 1.0 / 120.0), OK);
        }

        with_session(h, |s| {
            let b = &s.world.bodies[0];
            assert!(
                b.position.x > start_x + 1.0,
                "sphere should travel along +X"
            );
            assert!(b.position.y < start_y, "sphere should drop toward ground");
            assert!(
                b.position.y >= 0.45,
                "sphere (r=0.5) sank into ground: y={}",
                b.position.y
            );
            assert!(
                b.angular_velocity.z < -0.5,
                "ground friction should spin sphere forward: wz={}",
                b.angular_velocity.z
            );
            OK
        });

        assert!(physics_encode(h, 640, 400) > 2);
        assert!(!physics_commands_ptr(h).is_null());
        assert_eq!(physics_free(h), OK);
    }

    /// Exercises the `physics_new_box_drop` bridge end to end: the tilted cube
    /// falls from 5 m onto the ground, gains angular velocity on corner impact,
    /// stays above the ground plane, and encodes a valid frame.
    #[test]
    fn box_drop_bridge_tumbles_gains_spin_and_settles_on_ground() {
        let h = physics_new_box_drop();
        assert_ne!(h, 0);

        let mut max_spin = 0.0_f64;
        for _ in 0..600 {
            assert_eq!(physics_advance(h, 1.0 / 120.0), OK);
            with_session(h, |s| {
                let w = s.world.bodies[0].angular_velocity.length();
                if w > max_spin {
                    max_spin = w;
                }
                OK
            });
        }

        assert!(
            max_spin > 0.5,
            "tilted box should gain spin on corner impact; max |ω| = {max_spin}"
        );
        with_session(h, |s| {
            let b = &s.world.bodies[0];
            assert!(b.position.y.is_finite());
            assert!(
                b.position.y >= 0.45 && b.position.y <= 1.5,
                "box should settle near ground (y≈0.5), got y={}",
                b.position.y
            );
            OK
        });

        assert!(physics_encode(h, 640, 400) > 2);
        assert!(!physics_commands_ptr(h).is_null());
        assert_eq!(physics_free(h), OK);
    }

    /// Rejects invalid handles.
    #[test]
    fn bad_handles_are_rejected() {
        assert_eq!(physics_free(0), ERR_HANDLE);
        assert_eq!(physics_free(9999), ERR_HANDLE);
        assert_eq!(physics_advance(9999, 0.016), ERR_HANDLE);
        assert_eq!(physics_encode(9999, 800, 600), ERR_HANDLE);
        assert_eq!(physics_push(9999, 0, 1.0, 1.0, 1.0), ERR_HANDLE);
        assert_eq!(physics_set_camera(9999, 0.0, 0.0, 10.0), ERR_HANDLE);

        let h = physics_new_pendulum();
        // invalid push index (ignored by apply_external_pushes)
        assert_eq!(physics_push(h, 9999, 1.0, 0.0, 0.0), 0);
        physics_free(h);
    }

    /// Verifies `physics_impacts_len` and `physics_impacts_ptr` expose packed
    /// 5-float impact records `[impulse, speed, x, y, kind]` after a collision
    /// step and safely return 0 / null for an invalid handle.
    #[test]
    fn physics_impacts_exports_expose_step_impacts_and_reject_bad_handle() {
        assert_eq!(physics_impacts_len(0), 0);
        assert!(physics_impacts_ptr(0).is_null());

        let h = physics_new_cradle();
        assert_ne!(h, 0);
        let mut saw_impact = false;
        for _ in 0..120 {
            assert_eq!(physics_advance(h, 1.0 / 60.0), OK);
            let len = physics_impacts_len(h);
            assert_eq!(len % 5, 0);
            if len > 0 {
                let ptr = physics_impacts_ptr(h);
                assert!(!ptr.is_null());
                // SAFETY: `len` floats live in the session's `impacts_buf`.
                let slice = unsafe { core::slice::from_raw_parts(ptr, len as usize) };
                assert!(slice[0] > 0.0, "impulse should be positive");
                assert!(slice[1] > 0.0, "speed should be positive");
                assert_eq!(slice[4], 0.0, "cradle impact kind should be BallBall (0)");
                saw_impact = true;
                break;
            }
        }
        assert!(
            saw_impact,
            "expected at least one impact during cradle pass"
        );
        assert_eq!(physics_free(h), OK);
    }
}
