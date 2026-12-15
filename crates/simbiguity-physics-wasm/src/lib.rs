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
use simbiguity_physics::{
    constraints::Ground, error::PhysicsError, Integrator, PhysicsInput, World,
};
use simbiguity_physics_view::PhysicsView;
use simbiguity_render::{encode_frame, FrameBuf};
pub mod breakage;
pub mod cloth;
mod determinism;
pub use determinism::{physics_det_probe, physics_det_replay, physics_fingerprint};
pub mod granular;
pub mod hands;
pub mod mechanisms;
pub mod smooth;
pub mod softbody;
/// Status codes and the last-error message shared by every export.
pub mod status;
use status::{fail, ERR_HANDLE, ERR_INDEX, OK};

use std::cell::RefCell;
use std::vec::Vec;

/// One running demo: a physics world, the view that draws it, and the
/// buffers JavaScript reads (draw commands, energies, positions). JavaScript
/// refers to it by the handle the `physics_new_*` function returned.
pub struct Session {
    world: World,
    view: PhysicsView,
    commands: simbiguity_render::CommandBuffer,
    frame_buf: FrameBuf,
    time: f64,
    step_time_ms: f64,
    results: [f64; 4],
    positions_buf: Vec<f64>,
}

thread_local! {
    static SLOTS: RefCell<Vec<Option<Session>>> = const { RefCell::new(Vec::new()) };
}

fn insert(session: Session) -> u32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        for (i, slot) in slots.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(session);
                return (i as u32) + 1;
            }
        }
        slots.push(Some(session));
        slots.len() as u32
    })
}

fn with_session<F>(h: u32, f: F) -> i32
where
    F: FnOnce(&mut Session) -> i32,
{
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        let idx = (h as usize).wrapping_sub(1);
        if let Some(Some(session)) = slots.get_mut(idx) {
            f(session)
        } else {
            fail(ERR_HANDLE, "invalid handle".into())
        }
    })
}

fn map_error(e: PhysicsError) -> i32 {
    match e {
        PhysicsError::IndexOutOfBounds => fail(ERR_INDEX, "index out of bounds".into()),
        PhysicsError::InvalidParameter => fail(-2, "invalid parameter".into()),
        PhysicsError::InvalidTimeStep => fail(-2, "invalid time step".into()),
        _ => fail(-3, "physics error".into()),
    }
}

fn create_pendulum() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.add_particle(1.0, Vec3::new(0.0, 5.0, 0.0), true)?;
    world.add_particle(1.0, Vec3::new(4.0, 5.0, 0.0), false)?;
    world.add_rod(0, 1, 4.0)?;
    let e = world.compute_energy();
    Ok(Session {
        world: world.clone(),
        view: PhysicsView::new(),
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
        positions_buf: {
            let mut b = alloc::vec::Vec::with_capacity(world.particles.len() * 3);
            for p in &world.particles {
                b.push(p.position.x);
                b.push(p.position.y);
                b.push(p.position.z);
            }
            b
        },
    })
}

/// Demo: a simple pendulum, a 1 kg bob on a 4 m rod hung from a pinned pivot,
/// released from horizontal. Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_pendulum() -> u32 {
    match create_pendulum() {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
}

fn create_spring_mass() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.add_particle(1.0, Vec3::new(0.0, 5.0, 0.0), true)?;
    world.add_particle(1.0, Vec3::new(0.0, 2.0, 0.0), false)?;
    world.add_spring(0, 1, 2.0, 10.0, 0.5)?;
    let e = world.compute_energy();
    Ok(Session {
        world: world.clone(),
        view: PhysicsView::new(),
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
        positions_buf: {
            let mut b = alloc::vec::Vec::with_capacity(world.particles.len() * 3);
            for p in &world.particles {
                b.push(p.position.x);
                b.push(p.position.y);
                b.push(p.position.z);
            }
            b
        },
    })
}

/// Demo: a 1 kg mass hanging from a pinned anchor on a spring (rest length
/// 2 m, k = 10 N/m, damping 0.5 N·s/m), released 3 m below it so it bobs.
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_spring_mass() -> u32 {
    match create_spring_mass() {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
}

fn create_projectile() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.ground = Some(Ground {
        y: 0.0,
        restitution: 0.25,
        friction: 0.0,
    });
    let p = world.add_particle(1.0, Vec3::new(0.0, 0.05, 0.0), false)?;
    world.particles[p].velocity = Vec3::new(10.0, 10.0, 0.0);
    let e = world.compute_energy();
    Ok(Session {
        world: world.clone(),
        view: PhysicsView::new(),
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
        positions_buf: {
            let mut b = alloc::vec::Vec::with_capacity(world.particles.len() * 3);
            for p in &world.particles {
                b.push(p.position.x);
                b.push(p.position.y);
                b.push(p.position.z);
            }
            b
        },
    })
}

/// Demo: a 1 kg projectile launched at (10, 10) m/s, 45°, over a ground
/// with restitution 0.25 and no friction, tracing a parabola.
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_projectile() -> u32 {
    match create_projectile() {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
}

fn create_chain() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.add_particle(1.0, Vec3::new(0.0, 5.0, 0.0), true)?;
    for i in 1..5 {
        world.add_particle(1.0, Vec3::new(i as f64, 5.0, 0.0), false)?;
        world.add_rod(i - 1, i, 1.0)?;
    }
    let e = world.compute_energy();
    Ok(Session {
        world: world.clone(),
        view: PhysicsView::new(),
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
        positions_buf: {
            let mut b = alloc::vec::Vec::with_capacity(world.particles.len() * 3);
            for p in &world.particles {
                b.push(p.position.x);
                b.push(p.position.y);
                b.push(p.position.z);
            }
            b
        },
    })
}

/// Demo: a hanging chain of four 1 kg links joined by 1 m rods to a pinned
/// end, released from horizontal. Returns a handle, or `0` with the error
/// recorded.
#[no_mangle]
pub extern "C" fn physics_new_chain() -> u32 {
    match create_chain() {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
}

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
    let e = world.compute_energy();
    insert(Session {
        world: world.clone(),
        view: PhysicsView::new(),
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
        positions_buf: {
            let mut b = alloc::vec::Vec::with_capacity(world.particles.len() * 3);
            for p in &world.particles {
                b.push(p.position.x);
                b.push(p.position.y);
                b.push(p.position.z);
            }
            b
        },
    })
}

/// Demo: `count` balls dropped into a walled pit
/// ([`World::setup_deterministic_ball_pit`]), a stress test for collision
/// detection. Returns a handle.
#[no_mangle]
pub extern "C" fn physics_new_ball_pit(count: u32) -> u32 {
    let mut world = World::new();
    world.setup_deterministic_ball_pit(count);

    let e = world.compute_energy();
    insert(Session {
        world: world.clone(),
        view: PhysicsView::new(),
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
        positions_buf: {
            let mut b = alloc::vec::Vec::with_capacity(world.particles.len() * 3);
            for p in &world.particles {
                b.push(p.position.x);
                b.push(p.position.y);
                b.push(p.position.z);
            }
            b
        },
    })
}

/// Pushes particle `index` with force (`fx`, `fy`, `fz`) newtons during the
/// next step. The push is queued as an input so replays stay deterministic.
#[no_mangle]
pub extern "C" fn physics_push(h: u32, index: u32, fx: f64, fy: f64, fz: f64) -> i32 {
    with_session(h, |s| {
        s.world.apply(PhysicsInput::Push {
            index: index as usize,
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
        let e = s.world.compute_energy();
        s.results = [
            e.kinetic,
            e.potential_gravity,
            e.potential_spring,
            e.total(),
        ];
        s.positions_buf.clear();
        for p in &s.world.particles {
            s.positions_buf.push(p.position.x);
            s.positions_buf.push(p.position.y);
            s.positions_buf.push(p.position.z);
        }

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

/// Number of meshes in the session's scene, so JavaScript can upload each
/// one to the GPU.
#[no_mangle]
pub extern "C" fn physics_mesh_count(h: u32) -> i32 {
    with_session(h, |s| s.view.scene.meshes.len() as i32)
}

/// Address of mesh `i`'s vertex data (`f32`s), or null if `i` or the handle
/// is invalid.
#[no_mangle]
pub extern "C" fn physics_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_session(h, |s| {
        if let Some(m) = s.view.scene.meshes.get(i as usize) {
            ptr = m.vertices.as_ptr();
            OK
        } else {
            -1
        }
    });
    ptr
}

/// Number of `f32` values in mesh `i`'s vertex data, or 0 if invalid.
#[no_mangle]
pub extern "C" fn physics_mesh_vertices_len(h: u32, i: u32) -> i32 {
    let mut len = 0;
    with_session(h, |s| {
        if let Some(m) = s.view.scene.meshes.get(i as usize) {
            len = m.vertices.len() as i32;
            OK
        } else {
            -1
        }
    });
    len
}

/// Address of mesh `i`'s triangle indices (`u32`s), or null if `i` or the
/// handle is invalid.
#[no_mangle]
pub extern "C" fn physics_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_session(h, |s| {
        if let Some(m) = s.view.scene.meshes.get(i as usize) {
            ptr = m.indices.as_ptr();
            OK
        } else {
            -1
        }
    });
    ptr
}

/// Number of triangle indices in mesh `i`, or 0 if invalid.
#[no_mangle]
pub extern "C" fn physics_mesh_indices_len(h: u32, i: u32) -> i32 {
    let mut len = 0;
    with_session(h, |s| {
        if let Some(m) = s.view.scene.meshes.get(i as usize) {
            len = m.indices.len() as i32;
            OK
        } else {
            -1
        }
    });
    len
}

/// Address of mesh `i`'s interleaved UV + tangent surface floats.
#[no_mangle]
pub extern "C" fn physics_mesh_surface_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_session(h, |s| {
        if let Some(m) = s.view.scene.meshes.get(i as usize) {
            ptr = m.surface.as_ptr();
            OK
        } else {
            -1
        }
    });
    ptr
}

/// Number of `f32` values in mesh `i`'s surface buffer, or 0 if none/invalid.
#[no_mangle]
pub extern "C" fn physics_mesh_surface_len(h: u32, i: u32) -> i32 {
    let mut len = 0;
    with_session(h, |s| {
        if let Some(m) = s.view.scene.meshes.get(i as usize) {
            len = m.surface.len() as i32;
            OK
        } else {
            -1
        }
    });
    len
}

/// Number of procedural textures registered on the session's scene.
#[no_mangle]
pub extern "C" fn physics_texture_count(h: u32) -> i32 {
    with_session(h, |s| s.view.scene.textures.len() as i32)
}

/// Width of texture `i` in texels.
#[no_mangle]
pub extern "C" fn physics_texture_width(h: u32, i: u32) -> i32 {
    with_session(h, |s| match s.view.scene.textures.get(i as usize) {
        Some(t) => t.width as i32,
        None => -1,
    })
}

/// Height of texture `i` in texels.
#[no_mangle]
pub extern "C" fn physics_texture_height(h: u32, i: u32) -> i32 {
    with_session(h, |s| match s.view.scene.textures.get(i as usize) {
        Some(t) => t.height as i32,
        None => -1,
    })
}

/// `1` if texture `i` is sRGB colour, `0` for linear data.
#[no_mangle]
pub extern "C" fn physics_texture_srgb(h: u32, i: u32) -> i32 {
    with_session(h, |s| match s.view.scene.textures.get(i as usize) {
        Some(t) => i32::from(t.srgb),
        None => -1,
    })
}

/// Address of texture `i`'s RGBA8 pixel bytes.
#[no_mangle]
pub extern "C" fn physics_texture_pixels_ptr(h: u32, i: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with_session(h, |s| match s.view.scene.textures.get(i as usize) {
        Some(t) => {
            ptr = t.pixels.as_ptr();
            OK
        }
        None => -1,
    });
    ptr
}

/// Byte length of texture `i`'s pixel buffer.
#[no_mangle]
pub extern "C" fn physics_texture_pixels_len(h: u32, i: u32) -> i32 {
    with_session(h, |s| match s.view.scene.textures.get(i as usize) {
        Some(t) => t.pixels.len() as i32,
        None => -1,
    })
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
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| slots.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => fail(ERR_HANDLE, "invalid handle".into()),
        }
    })
}

fn create_orbit() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.setup_orbit()?;
    let e = world.compute_energy();
    Ok(Session {
        world: world.clone(),
        view: PhysicsView::new(),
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
        positions_buf: {
            let mut b = alloc::vec::Vec::with_capacity(world.particles.len() * 3);
            for p in &world.particles {
                b.push(p.position.x);
                b.push(p.position.y);
                b.push(p.position.z);
            }
            b
        },
    })
}

/// Demo: a planet in a circular orbit around a fixed sun
/// ([`World::setup_orbit`]). Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_orbit() -> u32 {
    match create_orbit() {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
}

fn create_binary() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.setup_binary()?;
    let e = world.compute_energy();
    Ok(Session {
        world: world.clone(),
        view: PhysicsView::new(),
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
        positions_buf: {
            let mut b = alloc::vec::Vec::with_capacity(world.particles.len() * 3);
            for p in &world.particles {
                b.push(p.position.x);
                b.push(p.position.y);
                b.push(p.position.z);
            }
            b
        },
    })
}

/// Demo: two equal stars orbiting each other ([`World::setup_binary`]).
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_binary() -> u32 {
    match create_binary() {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
}

fn create_figure_eight() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.setup_figure_eight()?;
    let e = world.compute_energy();
    Ok(Session {
        world: world.clone(),
        view: PhysicsView::new(),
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
        positions_buf: {
            let mut b = alloc::vec::Vec::with_capacity(world.particles.len() * 3);
            for p in &world.particles {
                b.push(p.position.x);
                b.push(p.position.y);
                b.push(p.position.z);
            }
            b
        },
    })
}

/// Demo: the figure-eight three-body orbit
/// ([`World::setup_figure_eight`]). Returns a handle, or `0` with the error
/// recorded.
#[no_mangle]
pub extern "C" fn physics_new_figure_eight() -> u32 {
    match create_figure_eight() {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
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

fn create_double_pendulum(offset: f64) -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.add_particle(1.0, Vec3::new(0.0, 5.0, 0.0), true)?;
    world.add_particle(1.0, Vec3::new(2.0, 5.0, 0.0), false)?;
    world.add_particle(1.0, Vec3::new(4.0 + offset, 5.0, 0.0), false)?;
    world.add_rod(0, 1, 2.0)?;
    world.add_rod(1, 2, 2.0)?;
    let e = world.compute_energy();
    let mut positions_buf = alloc::vec::Vec::with_capacity(world.particles.len() * 3);
    for p in &world.particles {
        positions_buf.push(p.position.x);
        positions_buf.push(p.position.y);
        positions_buf.push(p.position.z);
    }
    // Aim at the pivot from far enough back that the tip's whole 4 m reach
    // stays in the picture, however wildly the pendulum swings.
    let mut view = PhysicsView::new();
    view.camera.target = Vec3::new(0.0, 5.0, 0.0);
    view.camera.distance = 14.0;
    Ok(Session {
        world: world.clone(),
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
        positions_buf,
    })
}

/// Demo: a double pendulum, two 1 kg bobs on 2 m rods released from
/// horizontal, with the tip nudged `offset` metres along x. Tiny offsets
/// grow into completely different swings: chaos. Returns a handle, or `0`.
#[no_mangle]
pub extern "C" fn physics_new_double_pendulum(offset: f64) -> u32 {
    match create_double_pendulum(offset) {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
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
    let e = world.compute_energy();
    let mut positions_buf = alloc::vec::Vec::with_capacity(world.particles.len() * 3);
    for p in &world.particles {
        positions_buf.push(p.position.x);
        positions_buf.push(p.position.y);
        positions_buf.push(p.position.z);
    }
    Ok(Session {
        world: world.clone(),
        view: PhysicsView::new(),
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
        positions_buf,
    })
}

/// Demo: a 1 kg block sliding at 10 m/s on ground with friction
/// coefficient 0.4177, so it stops after about 12.2 m (v² / 2μg).
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_sliding_block() -> u32 {
    match create_sliding_block() {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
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
            let i = z * n + x;
            if x < n - 1 {
                world.add_spring(i as usize, (i + 1) as usize, spacing, 100.0, 1.0)?;
            }
            if z < n - 1 {
                world.add_spring(i as usize, (i + n) as usize, spacing, 100.0, 1.0)?;
            }
        }
    }
    let e = world.compute_energy();
    let mut positions_buf = alloc::vec::Vec::with_capacity(world.particles.len() * 3);
    for p in &world.particles {
        positions_buf.push(p.position.x);
        positions_buf.push(p.position.y);
        positions_buf.push(p.position.z);
    }
    let mut s = Session {
        world: world.clone(),
        view: PhysicsView::new(),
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
        positions_buf,
    };
    s.view.cloth_grid = Some(n);
    let world_ref = &s.world as *const World;
    s.view.update(unsafe { &*world_ref });
    Ok(s)
}

/// Demo: mass-spring cloth, an `n` × `n` grid of 1 kg particles 1 m apart
/// joined by springs (k = 100 N/m), hung from its two back corners.
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_cloth(n: u32) -> u32 {
    match create_cloth(n) {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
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

    let e = world.compute_energy();
    let mut positions_buf = alloc::vec::Vec::with_capacity(world.particles.len() * 3);
    for pt in &world.particles {
        positions_buf.push(pt.position.x);
        positions_buf.push(pt.position.y);
        positions_buf.push(pt.position.z);
    }

    Ok(Session {
        world: world.clone(),
        view: PhysicsView::new(),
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
        positions_buf,
    })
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
    match create_driven_oscillator(m, k, c, f0, omega) {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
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
    Ok(Session {
        world,
        view: PhysicsView::new(),
        commands: simbiguity_render::CommandBuffer::new(),
        frame_buf: FrameBuf::new(),
        time: 0.0,
        step_time_ms: 0.0,
        results: [0.0; 4],
        positions_buf: alloc::vec::Vec::new(),
    })
}

/// Demo: the tennis-racket flip ([`World::setup_tennis_racket`]).
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_tennis_racket() -> u32 {
    match create_tennis_racket() {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
}

fn create_rolling_ramp() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.setup_rolling_ramp()?;
    Ok(Session {
        world,
        view: PhysicsView::new(),
        commands: simbiguity_render::CommandBuffer::new(),
        frame_buf: FrameBuf::new(),
        time: 0.0,
        step_time_ms: 0.0,
        results: [0.0; 4],
        positions_buf: alloc::vec::Vec::new(),
    })
}

/// Demo: a sphere landing and rolling on the ground
/// ([`World::setup_rolling_ramp`]). Returns a handle, or `0` with the error
/// recorded.
#[no_mangle]
pub extern "C" fn physics_new_rolling_ramp() -> u32 {
    match create_rolling_ramp() {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
}

fn create_box_drop() -> Result<Session, PhysicsError> {
    let mut world = World::new();
    world.setup_box_drop()?;
    Ok(Session {
        world,
        view: PhysicsView::new(),
        commands: simbiguity_render::CommandBuffer::new(),
        frame_buf: FrameBuf::new(),
        time: 0.0,
        step_time_ms: 0.0,
        results: [0.0; 4],
        positions_buf: alloc::vec::Vec::new(),
    })
}

/// Demo: a tilted box dropped onto the ground ([`World::setup_box_drop`]).
/// Returns a handle, or `0` with the error recorded.
#[no_mangle]
pub extern "C" fn physics_new_box_drop() -> u32 {
    match create_box_drop() {
        Ok(s) => insert(s),
        Err(e) => {
            map_error(e);
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}

#[cfg(test)]
mod tests_driven_oscillator {
    use super::*;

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
            let _ = physics_advance(h, 0.016);
            let _ = physics_encode(h, 800, 600);
            let _ = physics_particle_count(h);
            let _ = physics_positions_ptr(h);
            let _ = physics_momentum(h);
            let _ = physics_time(h);
            let _ = physics_step_time_ms(h);
            let _ = physics_set_restitution(h, 0.5);
            let _ = physics_set_friction(h, 0.5);
            let _ = physics_set_integrator(h, 1);
            let _ = physics_set_camera(h, 0.0, 0.0, 10.0);

            let mc = physics_mesh_count(h);
            if mc > 0 {
                let _ = physics_mesh_vertices_ptr(h, 0);
                let _ = physics_mesh_vertices_len(h, 0);
                let _ = physics_mesh_indices_ptr(h, 0);
                let _ = physics_mesh_indices_len(h, 0);
            }
            physics_free(h);
        }

        let h = physics_new_ball_pit(5);
        physics_free(h);

        let h = physics_new_double_pendulum(0.1);
        physics_free(h);

        let h = physics_new_cloth(2);
        physics_free(h);

        let h = physics_new_driven_oscillator(1.0, 1.0, 0.1, 1.0, 1.0);
        let _ = physics_set_driven_oscillator_omega(h, 2.0);
        let _ = physics_set_driven_oscillator_c(h, 0.2);
        physics_free(h);

        let h = physics_new_tennis_racket();
        assert!(h > 0);
        physics_free(h);

        let h = physics_new_rolling_ramp();
        assert!(h > 0);
        physics_free(h);

        let h = physics_new_box_drop();
        assert!(h > 0);
        physics_free(h);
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
}
