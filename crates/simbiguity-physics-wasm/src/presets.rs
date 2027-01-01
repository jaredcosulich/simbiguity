//! Built-in physics demo constructors (`physics_new_*`) and driven-oscillator
//! parameter setters for `simbiguity-physics-wasm`.

use simbiguity_math::float::{cos, sin};
use simbiguity_math::vec::Vec3;
use simbiguity_physics::{constraints::Ground, error::PhysicsError, ParticleId, World};
use simbiguity_physics_view::PhysicsView;
use simbiguity_render::Material;

use crate::session::{insert, insert_or_fail, with_session, Session};
use crate::status::OK;

fn framed_view(target_y: f64, pitch: f64, distance: f64) -> PhysicsView {
    let mut view = PhysicsView::new();
    view.camera.target = Vec3::new(0.0, target_y, 0.0);
    view.camera.yaw = 0.0;
    view.camera.pitch = pitch;
    view.camera.distance = distance;
    view
}

fn create_pendulum() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    let pivot = world.add_particle(1.0, Vec3::new(0.0, 5.0, 0.0), true)?;
    let bob = world.add_particle(1.0, Vec3::new(4.0, 5.0, 0.0), false)?;
    world.add_rod(pivot, bob, 4.0)?;
    // Frame the full 4 m swing arc (x in [-4, 4], y in [1, 5]) in the view.
    Ok(Session::from_world_with_view(
        world,
        framed_view(3.0, 0.12, 11.5),
    ))
}

/// Demo: a simple pendulum, a 1 kg bob on a 4 m rod hung from a pinned pivot,
/// released from horizontal. Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_pendulum() -> u32 {
    insert_or_fail(create_pendulum())
}

/// Sets a pendulum session's initial release angle in degrees from straight
/// down (e.g. `5` for a small swing, `90` for horizontal) and zeros its bob
/// velocity. Returns [`crate::status::OK`], or `-2` for a non-finite angle.
#[no_mangle]
pub extern "C" fn physics_set_pendulum_angle(h: u32, angle_deg: f64) -> i32 {
    if !angle_deg.is_finite() {
        return crate::status::fail(-2, "pendulum angle must be finite".into());
    }
    with_session(h, |s| {
        if let (Some(rod), Some(pivot)) = (s.world.rods.first(), s.world.particles.first()) {
            let pivot_pos = pivot.position;
            let len = rod.length;
            let bob_idx = rod.p2;
            if let Some(bob) = s.world.particle_mut(bob_idx) {
                let rad = angle_deg.to_radians();
                bob.position = Vec3::new(
                    pivot_pos.x + len * sin(rad),
                    pivot_pos.y - len * cos(rad),
                    pivot_pos.z,
                );
                bob.velocity = Vec3::ZERO;
            }
            s.refresh_buffers();
        }
        OK
    })
}

/// Sets the incoming ball's initial x-velocity (m/s) in a Newton's cradle
/// session so high speeds can demonstrate discrete-step tunnelling. Returns
/// [`crate::status::OK`], or `-2` for a non-finite or non-positive speed.
#[no_mangle]
pub extern "C" fn physics_set_cradle_speed(h: u32, speed: f64) -> i32 {
    if !speed.is_finite() || speed <= 0.0 {
        return crate::status::fail(-2, "cradle speed must be finite and positive".into());
    }
    with_session(h, |s| {
        if let Some(striker) = s.world.particles.first_mut() {
            striker.velocity.x = speed;
            s.refresh_buffers();
        }
        OK
    })
}

fn create_spring_mass() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    let anchor = world.add_particle(1.0, Vec3::new(0.0, 5.0, 0.0), true)?;
    let mass = world.add_particle(1.0, Vec3::new(0.0, 2.0, 0.0), false)?;
    world.add_spring(anchor, mass, 2.0, 10.0, 0.5)?;
    Ok(Session::from_world_with_view(
        world,
        framed_view(3.0, 0.15, 8.0),
    ))
}

/// Demo: a 1 kg mass hanging from a pinned anchor on a spring (rest length
/// 2 m, k = 10 N/m, damping 0.5 N·s/m), released 3 m below it so it bobs.
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_spring_mass() -> u32 {
    insert_or_fail(create_spring_mass())
}

fn create_projectile() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.25,
        friction: 0.0,
    });
    let p = world.add_particle(1.0, Vec3::new(0.0, 0.05, 0.0), false)?;
    world.particles[p.index()].velocity = Vec3::new(10.0, 10.0, 0.0);
    Ok(Session::from_world(world))
}

/// Demo: a 1 kg projectile launched at (10, 10) m/s, 45°, over a ground
/// with restitution 0.25 and no friction, tracing a parabola.
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_projectile() -> u32 {
    insert_or_fail(create_projectile())
}

fn create_chain() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    let mut prev = world.add_particle(1.0, Vec3::new(0.0, 5.0, 0.0), true)?;
    for i in 1..5 {
        let cur = world.add_particle(1.0, Vec3::new(i as f64, 5.0, 0.0), false)?;
        world.add_rod(prev, cur, 1.0)?;
        prev = cur;
    }
    Ok(Session::from_world_with_view(
        world,
        framed_view(3.0, 0.15, 11.5),
    ))
}

/// Demo: a hanging chain of four 1 kg links joined by 1 m rods to a pinned
/// end, released from horizontal. Returns a handle, or `0` with the error
/// recorded.
#[no_mangle]
pub extern "C" fn physics_new_chain() -> u32 {
    insert_or_fail(create_chain())
}

/// Demo: Newton's cradle without strings, five 1 kg, 0.1 m perfectly bouncy
/// balls in zero gravity; the first is sent in at 1 m/s and momentum passes
/// down the line. Returns a handle.
#[no_mangle]
pub extern "C" fn physics_new_cradle() -> u32 {
    let mut world = World::new();
    world.gravity.acceleration = Vec3::ZERO;
    for i in 0..5 {
        let _ = world.add_ball(1.0, Vec3::new(i as f64 * 0.2, 0.0, 0.0), 0.1, 1.0);
    }
    world.particles[0].position.x -= 1.0;
    world.particles[0].velocity.x = 1.0;
    insert(Session::from_world(world))
}

/// Demo: `count` balls dropped into a walled pit
/// ([`World::setup_deterministic_ball_pit`]), a stress test for collision
/// detection. Returns a handle.
#[no_mangle]
pub extern "C" fn physics_new_ball_pit(count: u32) -> u32 {
    let mut world = World::new();
    world.setup_deterministic_ball_pit(count);
    insert(Session::from_world(world))
}

fn create_orbit() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.setup_orbit()?;
    Ok(Session::from_world(world))
}

/// Demo: a planet in a circular orbit around a fixed sun
/// ([`World::setup_orbit`]). Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_orbit() -> u32 {
    insert_or_fail(create_orbit())
}

fn create_binary() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.setup_binary()?;
    Ok(Session::from_world(world))
}

/// Demo: two equal stars orbiting each other ([`World::setup_binary`]).
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_binary() -> u32 {
    insert_or_fail(create_binary())
}

fn create_figure_eight() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.setup_figure_eight()?;
    Ok(Session::from_world(world))
}

/// Demo: the figure-eight three-body orbit
/// ([`World::setup_figure_eight`]). Returns a handle, or `0` with the error
/// recorded.
#[no_mangle]
pub extern "C" fn physics_new_figure_eight() -> u32 {
    insert_or_fail(create_figure_eight())
}

pub(crate) fn create_double_pendulum(offset: f64) -> Result<Session, PhysicsError> {
    let mut world = World::new();
    // Release both rods 45° above horizontal (135° from straight down) so the
    // pair carries enough energy for a 1e-9 rad nudge to diverge past 0.1 rad
    // well within 30 s at 240 Hz while still agreeing to < 1e-6 rad at 1 s.
    let release = core::f64::consts::FRAC_PI_4;
    let pivot = Vec3::new(0.0, 5.0, 0.0);
    let mid = Vec3::new(2.0 * cos(release), 5.0 + 2.0 * sin(release), 0.0);
    let tip_a = Vec3::new(mid.x + 2.0 * cos(release), mid.y + 2.0 * sin(release), 0.0);
    // Pendulum A: pivot (0), middle bob (1), lower bob (2).
    let a0 = world.add_particle(1.0, pivot, true)?;
    let a1 = world.add_particle(1.0, mid, false)?;
    let a2 = world.add_particle(1.0, tip_a, false)?;
    world.add_rod(a0, a1, 2.0)?;
    world.add_rod(a1, a2, 2.0)?;

    // Twin B: pivot (3), middle bob (4), lower bob (5), with its lower rod
    // rotated by `offset` radians about its middle bob so the nudge is
    // perpendicular to the rod rather than absorbed by the length constraint.
    let tip_b = Vec3::new(
        mid.x + 2.0 * cos(release + offset),
        mid.y + 2.0 * sin(release + offset),
        0.0,
    );
    let b0 = world.add_particle(1.0, pivot, true)?;
    let b1 = world.add_particle(1.0, mid, false)?;
    let b2 = world.add_particle(1.0, tip_b, false)?;
    world.add_rod(b0, b1, 2.0)?;
    world.add_rod(b1, b2, 2.0)?;

    // Aim at the pivot from far enough back that the tip's whole 4 m reach
    // stays in the picture, however wildly the pendulum swings.
    let mut view = PhysicsView::new();
    view.camera.target = Vec3::new(0.0, 5.0, 0.0);
    view.camera.distance = 14.0;
    let twin_bob = Material::debug_pbr([0.38, 0.80, 1.0], 0.30, 0.05).with_alpha(0.48);
    let twin_rod = Material::debug_pbr([0.45, 0.84, 1.0], 0.35, 0.05).with_alpha(0.42);
    view.set_particle_material(3, twin_rod);
    view.set_particle_material(4, twin_bob);
    view.set_particle_material(5, twin_bob);
    view.set_rod_material(2, twin_rod);
    view.set_rod_material(3, twin_rod);
    Ok(Session::from_world_with_view(world, view))
}

/// Demo: two double pendulums sharing a pivot, each with two 1 kg bobs on 2 m
/// rods released 45° above horizontal, with the twin's lower rod rotated by
/// `offset` radians about its middle bob. Tiny angular offsets grow into
/// completely different swings: chaos. Returns a handle, or `0`.
#[no_mangle]
pub extern "C" fn physics_new_double_pendulum(offset: f64) -> u32 {
    insert_or_fail(create_double_pendulum(offset))
}

fn create_sliding_block() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.0,
        friction: 0.4177,
    });
    world.add_particle(1.0, Vec3::new(0.0, 0.5, 0.0), false)?;
    world.particles[0].velocity = Vec3::new(10.0, 0.0, 0.0);
    Ok(Session::from_world(world))
}

/// Demo: a 1 kg block sliding at 10 m/s on ground with friction
/// coefficient 0.4177, so it stops after about 12.2 m (v² / 2μg).
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_sliding_block() -> u32 {
    insert_or_fail(create_sliding_block())
}

fn create_cloth(n: u32) -> Result<Session, PhysicsError> {
    let mut world = World::new();
    let spacing = 1.0;
    for z in 0..n {
        for x in 0..n {
            let pinned = (z == 0 && x == 0) || (z == 0 && x == n - 1);
            world.add_particle(
                1.0,
                Vec3::new(x as f64 * spacing, 5.0, z as f64 * spacing),
                pinned,
            )?;
        }
    }
    for z in 0..n {
        for x in 0..n {
            let i = (z * n + x) as usize;
            if x < n - 1 {
                world.add_spring(ParticleId(i), ParticleId(i + 1), spacing, 100.0, 1.0)?;
            }
            if z < n - 1 {
                world.add_spring(
                    ParticleId(i),
                    ParticleId(i + n as usize),
                    spacing,
                    100.0,
                    1.0,
                )?;
            }
        }
    }
    let mut s = Session::from_world(world);
    s.view.cloth_grid = Some(n);
    s.view.update(&s.world);
    Ok(s)
}

/// Demo: mass-spring cloth, an `n` × `n` grid of 1 kg particles 1 m apart
/// joined by springs (k = 100 N/m), hung from its two back corners.
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_cloth(n: u32) -> u32 {
    insert_or_fail(create_cloth(n))
}

fn create_driven_oscillator(
    m: f64,
    k: f64,
    c: f64,
    f0: f64,
    omega: f64,
) -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.gravity.acceleration = Vec3::ZERO;
    let anchor = world.add_particle(1.0, Vec3::new(0.0, 5.0, 0.0), true)?;
    let p = world.add_particle(m, Vec3::new(0.1, 5.0, 0.0), false)?;

    world.add_spring(anchor, p, 0.0, k, 0.0)?;
    world.add_drag(p, c)?;
    world.add_drive(
        p,
        simbiguity_physics::forces::Drive {
            axis: Vec3::new(1.0, 0.0, 0.0),
            amplitude: f0,
            omega,
            phase: 0.0,
            kind: simbiguity_physics::forces::DriveKind::Sine,
        },
    )?;

    // Frame the horizontal oscillator centered on the anchor at y = 5.
    Ok(Session::from_world_with_view(
        world,
        framed_view(5.0, 0.18, 3.2),
    ))
}

/// Demo: a driven, damped harmonic oscillator in zero gravity. A mass `m`
/// (kg) on a spring `k` (N/m) with drag `c` (kg/s), shaken by F₀·sin(ω·t)
/// with `f0` in newtons and `omega` in rad/s. Driving near √(k/m) shows
/// resonance. Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_driven_oscillator(
    m: f64,
    k: f64,
    c: f64,
    f0: f64,
    omega: f64,
) -> u32 {
    insert_or_fail(create_driven_oscillator(m, k, c, f0, omega))
}

/// Changes the driving angular frequency ω (rad/s) of the session's first
/// drive, for sweeping through resonance.
#[no_mangle]
pub extern "C" fn physics_set_driven_oscillator_omega(h: u32, omega: f64) -> i32 {
    with_session(h, |s| {
        if let Some((_, drive)) = s.world.drives.first_mut() {
            drive.omega = omega;
        }
        OK
    })
}

/// Changes the drag coefficient `c` (kg/s) of the session's first drag; more
/// damping makes the resonance peak lower and wider.
#[no_mangle]
pub extern "C" fn physics_set_driven_oscillator_c(h: u32, c: f64) -> i32 {
    with_session(h, |s| {
        if let Some((_, drag)) = s.world.drags.first_mut() {
            *drag = c;
        }
        OK
    })
}

fn create_tennis_racket() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.setup_tennis_racket()?;
    let mut view = framed_view(5.0, 0.2, 11.0);
    view.axis_gizmo = true;
    let mut s = Session::from_world_with_view(world, view);
    s.init_flip_tracker();
    Ok(s)
}

/// Demo: the tennis-racket flip ([`World::setup_tennis_racket`]).
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_tennis_racket() -> u32 {
    insert_or_fail(create_tennis_racket())
}

fn create_rolling_ramp() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.setup_rolling_ramp()?;
    Ok(Session::from_world_with_view(
        world,
        framed_view(1.5, 0.25, 11.0),
    ))
}

/// Demo: a sphere landing and rolling on the ground
/// ([`World::setup_rolling_ramp`]). Returns a handle, or `0` with the error
/// recorded.
#[no_mangle]
pub extern "C" fn physics_new_rolling_ramp() -> u32 {
    insert_or_fail(create_rolling_ramp())
}

fn create_box_drop() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.setup_box_drop()?;
    Ok(Session::from_world_with_view(
        world,
        framed_view(2.5, 0.25, 11.0),
    ))
}

/// Demo: a tilted box dropped onto the ground ([`World::setup_box_drop`]).
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_box_drop() -> u32 {
    insert_or_fail(create_box_drop())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies elevated physics presets frame their cameras on the scene rather than the origin.
    #[test]
    fn preset_cameras_frame_elevated_scenes() {
        let osc = create_driven_oscillator(1.0, 100.0, 0.2, 1.0, 10.0).unwrap();
        assert_eq!(osc.view.camera.target, Vec3::new(0.0, 5.0, 0.0));
        assert!((osc.view.camera.distance - 3.2).abs() < 1e-9);

        let pend = create_pendulum().unwrap();
        assert_eq!(pend.view.camera.target, Vec3::new(0.0, 3.0, 0.0));
        assert!((pend.view.camera.distance - 11.5).abs() < 1e-9);

        let spring = create_spring_mass().unwrap();
        assert_eq!(spring.view.camera.target, Vec3::new(0.0, 3.0, 0.0));
        assert!((spring.view.camera.distance - 8.0).abs() < 1e-9);

        let chain = create_chain().unwrap();
        assert_eq!(chain.view.camera.target, Vec3::new(0.0, 3.0, 0.0));
        assert!((chain.view.camera.distance - 11.5).abs() < 1e-9);
    }

    /// Verifies rigid-body presets frame their scenes and enable the local-axis
    /// gizmo on the spinning tennis-racket demo while keeping it off on ground
    /// drop demos.
    #[test]
    fn rigid_body_presets_frame_cameras_and_configure_axis_gizmo() {
        let racket = create_tennis_racket().unwrap();
        assert_eq!(racket.world.bodies.len(), 1);
        assert!(racket.view.axis_gizmo);
        assert_eq!(racket.view.camera.target, Vec3::new(0.0, 5.0, 0.0));
        assert!((racket.view.camera.distance - 11.0).abs() < 1e-9);

        let ramp = create_rolling_ramp().unwrap();
        assert_eq!(ramp.world.bodies.len(), 1);
        assert!(!ramp.view.axis_gizmo);
        assert_eq!(ramp.view.camera.target, Vec3::new(0.0, 1.5, 0.0));
        assert!((ramp.view.camera.distance - 11.0).abs() < 1e-9);

        let drop = create_box_drop().unwrap();
        assert_eq!(drop.world.bodies.len(), 1);
        assert!(!drop.view.axis_gizmo);
        assert_eq!(drop.view.camera.target, Vec3::new(0.0, 2.5, 0.0));
        assert!((drop.view.camera.distance - 11.0).abs() < 1e-9);
    }
}
