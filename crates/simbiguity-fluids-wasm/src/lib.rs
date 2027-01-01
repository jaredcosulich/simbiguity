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
//! # simbiguity-fluids-wasm
//!
//! A hand-written bridge from JavaScript to [`simbiguity_fluids`]: plain
//! `extern "C"` functions over numbers, in the same style as the waves and
//! render bridges.
//!
//! **The contract.**
//! - Each room or tank lives in a table inside WASM; JS holds a `u32`
//!   **handle** (`0` means creation failed: read the reason from
//!   `fluids_last_error_ptr()/fluids_last_error_len()`).
//! - Calls that can fail return `i32`: `>= 0` is the answer, `< 0` a code
//!   from [`status`].
//! - **Rooms** (3D smoke and steam) hand over three things: their meshes
//!   once, the smoke as a byte per cell for a 3D texture each frame
//!   (`fluids_room_volume`), and the frame's draw commands (`fluids_room_encode`),
//!   which the shared WebGL2 executor replays.
//! - **Tanks** (2D, stirred by the learner) draw finished RGBA pixels
//!   (`fluids_tank_render`), which the page copies to a canvas.
//!
//! Every export is an ordinary Rust function, so the bridge is unit-tested
//! natively.

mod determinism;
pub use determinism::{fluids_det_probe, fluids_det_replay, fluids_fingerprint};
pub mod pool;
pub mod room;
pub mod room_gpu;
pub mod status;
mod surface_exports;
mod surface_scene;
pub mod surface_view;
pub mod tank;
mod threads;

pub use surface_exports::{
    fluids_surface_commands_ptr, fluids_surface_dim, fluids_surface_drop, fluids_surface_encode,
    fluids_surface_new, fluids_surface_new_scaled, fluids_surface_orbit, fluids_surface_zoom,
};

#[cfg(not(target_os = "wasi"))]
use std::cell::RefCell;
use std::string::ToString;
use std::vec::Vec;

use pool::{PoolKind, PoolView, POOL_READOUT_COUNT};
use room::{RoomKind, RoomView};
use simbiguity_fluids::{Fluid, Preconditioner};
use status::{fail, ERR_HANDLE, ERR_PARAM, OK};
use surface_view::LiquidSurfaceView;
use tank::TankView;

/// Status code: a mesh index past the scene's last mesh.
pub const ERR_INDEX: i32 = -3;

/// Numbers in the readouts buffer: simulated time (s), steps, pressure-solve
/// iterations last step, largest divergence (1/s), total smoke, fastest
/// speed (m/s).
pub const READOUT_COUNT: usize = 6;

pub(crate) enum Session {
    Room(Box<RoomView>),
    Tank(Box<TankView>),
    Pool(Box<PoolView>),
    Surface(Box<LiquidSurfaceView>),
}

const _: () = assert!(POOL_READOUT_COUNT == READOUT_COUNT);

pub(crate) struct Slot {
    pub(crate) session: Session,
    pub(crate) readouts: [f64; READOUT_COUNT],
}

#[cfg(not(target_os = "wasi"))]
thread_local! {
    static SLOTS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

#[cfg(target_os = "wasi")]
struct WasiSlots(std::sync::Mutex<Vec<Option<Slot>>>);

#[cfg(target_os = "wasi")]
// SAFETY: On `wasm32-wasip1-threads`, `Fluid` holds `Option<Arc<dyn Executor>>`
// which is always populated with `Arc<ThreadPool>` (`Send + Sync`), and all
// `extern "C"` bridge exports run on the main host thread while `SLOTS` is
// synchronized by `Mutex`.
unsafe impl Sync for WasiSlots {}

#[cfg(target_os = "wasi")]
static SLOTS: WasiSlots = WasiSlots(std::sync::Mutex::new(Vec::new()));

pub(crate) fn with_slots_mut<R>(f: impl FnOnce(&mut Vec<Option<Slot>>) -> R) -> R {
    #[cfg(not(target_os = "wasi"))]
    {
        SLOTS.with(|slots| f(&mut slots.borrow_mut()))
    }
    #[cfg(target_os = "wasi")]
    {
        let mut guard = match SLOTS.0.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        f(&mut guard)
    }
}

pub(crate) fn with_slots_ref<R>(f: impl FnOnce(&Vec<Option<Slot>>) -> R) -> R {
    #[cfg(not(target_os = "wasi"))]
    {
        SLOTS.with(|slots| f(&slots.borrow()))
    }
    #[cfg(target_os = "wasi")]
    {
        let guard = match SLOTS.0.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        f(&guard)
    }
}

pub(crate) fn insert(mut session: Session) -> u32 {
    threads::attach_current_pool(&mut session);
    with_slots_mut(|slots| {
        let slot = Slot {
            session,
            readouts: [0.0; READOUT_COUNT],
        };
        if let Some(i) = slots.iter().position(Option::is_none) {
            slots[i] = Some(slot);
            return i as u32 + 1;
        }
        slots.push(Some(slot));
        slots.len() as u32
    })
}

/// Configures the number of worker threads used by the fluids pressure solver
/// (`1..=16`; `0` or `1` runs single-threaded). Returns the number of threads
/// actually started (`1` on non-threads WASM targets).
#[no_mangle]
pub extern "C" fn fluids_set_threads(n: u32) -> u32 {
    threads::set_pool_threads(n)
}

/// Returns the active thread count for the fluids solver (`1` when serial or
/// on non-threads targets).
#[no_mangle]
pub extern "C" fn fluids_threads() -> u32 {
    threads::active_pool_threads()
}

pub(crate) fn with_slot(h: u32, f: impl FnOnce(&mut Slot) -> i32) -> i32 {
    with_slots_mut(|slots| match slots.get_mut((h as usize).wrapping_sub(1)) {
        Some(Some(s)) => f(s),
        _ => fail(ERR_HANDLE, "no such room or tank".to_string()),
    })
}

fn with_room(h: u32, f: impl FnOnce(&mut RoomView) -> i32) -> i32 {
    with_slot(h, |s| match &mut s.session {
        Session::Room(r) => f(r),
        _ => fail(ERR_HANDLE, "that handle is not a room".to_string()),
    })
}

fn with_tank(h: u32, f: impl FnOnce(&mut TankView) -> i32) -> i32 {
    with_slot(h, |s| match &mut s.session {
        Session::Tank(t) => f(t),
        _ => fail(ERR_HANDLE, "that handle is not a tank".to_string()),
    })
}

fn with_pool(h: u32, f: impl FnOnce(&mut PoolView) -> i32) -> i32 {
    with_slot(h, |s| match &mut s.session {
        Session::Pool(p) => f(p),
        _ => fail(ERR_HANDLE, "that handle is not a pool".to_string()),
    })
}

/// A session drawn as RGBA pixels (a tank or a pool): its image, width and
/// height.
fn with_picture(h: u32, f: impl FnOnce(&[u8], usize, usize) -> i32) -> i32 {
    with_slot(h, |s| match &s.session {
        Session::Tank(t) => f(&t.image, t.width, t.height),
        Session::Pool(p) => f(&p.image, p.width, p.height),
        Session::Room(_) | Session::Surface(_) => {
            fail(ERR_HANDLE, "a 3D scene has no picture".to_string())
        }
    })
}

/// A pointer out of a session, or null for a bad handle.
fn pointer<T>(h: u32, f: impl FnOnce(&mut Slot) -> *const T) -> *const T {
    let mut ptr = core::ptr::null();
    with_slot(h, |s| {
        ptr = f(s);
        OK
    });
    ptr
}

fn fmt_u32(prefix: &str, mut n: u32, suffix: &str) -> String {
    let mut out = String::from(prefix);
    if n == 0 {
        out.push('0');
    } else {
        let mut buf = [0u8; 10];
        let mut i = buf.len();
        while n > 0 {
            i -= 1;
            buf[i] = b'0' + (n % 10) as u8;
            n /= 10;
        }
        for &b in &buf[i..] {
            out.push(b as char);
        }
    }
    out.push_str(suffix);
    out
}

pub(crate) fn fluid_error_message(e: simbiguity_fluids::FluidError) -> String {
    match e {
        simbiguity_fluids::FluidError::InvalidParameter(what) => {
            let mut s = String::from("invalid parameter: ");
            s.push_str(what);
            s
        }
        simbiguity_fluids::FluidError::UnpairedPeriodic(axis) => {
            let mut s = String::from("the ");
            s.push_str(axis);
            s.push_str(" axis is periodic on one side only");
            s
        }
        simbiguity_fluids::FluidError::OutOfBounds => String::from("position is outside the grid"),
        simbiguity_fluids::FluidError::NotConverged { .. } => {
            String::from("the solver stopped before converging")
        }
    }
}

pub(crate) fn parse_preconditioner_or_fail(code: u32) -> Option<Preconditioner> {
    match code {
        0 => Some(Preconditioner::Multigrid),
        1 => Some(Preconditioner::Mic0),
        _ => {
            fail(
                ERR_PARAM,
                fmt_u32(
                    "no preconditioner ",
                    code,
                    "; use 0 (multigrid) or 1 (MIC(0))",
                ),
            );
            None
        }
    }
}

fn parse_room_kind(kind: u32) -> Option<RoomKind> {
    match RoomKind::from_u32(kind) {
        Some(k) => Some(k),
        None => {
            fail(
                ERR_PARAM,
                fmt_u32("no scene ", kind, "; scenes are 0, 1 and 2"),
            );
            None
        }
    }
}

pub(crate) fn parse_pool_kind(kind: u32) -> Option<PoolKind> {
    match PoolKind::from_u32(kind) {
        Some(k) => Some(k),
        None => {
            fail(
                ERR_PARAM,
                fmt_u32("no pool scene ", kind, "; scenes are 0, 1 and 2"),
            );
            None
        }
    }
}

/// Builds 3D scene `kind`: 0 a candle in still air, 1 the candle in a
/// draught from an open window, 2 a kettle's steam. Returns a handle, or 0.
#[no_mangle]
pub extern "C" fn fluids_room_new(kind: u32) -> u32 {
    let Some(kind) = parse_room_kind(kind) else {
        return 0;
    };
    match RoomView::new(kind) {
        Ok(r) => insert(Session::Room(Box::new(r))),
        Err(e) => {
            fail(ERR_PARAM, fluid_error_message(e));
            0
        }
    }
}

/// Builds 3D scene `kind` at resolution `nx` (`8..=64`) with preconditioner
/// `precon` (`0` = Multigrid, `1` = MIC(0)). Returns a handle, or 0.
#[no_mangle]
pub extern "C" fn fluids_room_new_scaled(kind: u32, nx: u32, precon: u32) -> u32 {
    let Some(kind) = parse_room_kind(kind) else {
        return 0;
    };
    let Some(preconditioner) = parse_preconditioner_or_fail(precon) else {
        return 0;
    };
    match RoomView::new_with(kind, nx as usize, preconditioner) {
        Ok(r) => insert(Session::Room(Box::new(r))),
        Err(e) => {
            fail(ERR_PARAM, fluid_error_message(e));
            0
        }
    }
}

/// A 2D tank of water with dye in it. Returns a handle, or 0.
#[no_mangle]
pub extern "C" fn fluids_tank_new() -> u32 {
    match TankView::new() {
        Ok(t) => insert(Session::Tank(Box::new(t))),
        Err(e) => {
            fail(ERR_PARAM, fluid_error_message(e));
            0
        }
    }
}

/// A 2D tank scaled by `scale` (`1` or `2`) with preconditioner `precon`
/// (`0` = Multigrid, `1` = MIC(0)). Returns a handle, or 0.
#[no_mangle]
pub extern "C" fn fluids_tank_new_scaled(scale: u32, precon: u32) -> u32 {
    let Some(preconditioner) = parse_preconditioner_or_fail(precon) else {
        return 0;
    };
    match TankView::new_with(scale as usize, preconditioner) {
        Ok(t) => insert(Session::Tank(Box::new(t))),
        Err(e) => {
            fail(ERR_PARAM, fluid_error_message(e));
            0
        }
    }
}

/// Frees a room or tank.
#[no_mangle]
pub extern "C" fn fluids_free(h: u32) -> i32 {
    with_slots_mut(|slots| match slots.get_mut((h as usize).wrapping_sub(1)) {
        Some(s @ Some(_)) => {
            *s = None;
            OK
        }
        _ => fail(ERR_HANDLE, "no such room or tank".to_string()),
    })
}

/// Steps a room or tank `steps` fixed steps (at most 600 per call).
#[no_mangle]
pub extern "C" fn fluids_advance(h: u32, steps: u32) -> i32 {
    if steps > 600 {
        return fail(ERR_PARAM, "at most 600 steps per call".to_string());
    }
    with_slot(h, |s| {
        match &mut s.session {
            Session::Room(r) => r.advance(steps),
            Session::Tank(t) => t.advance(steps),
            Session::Pool(p) => p.advance(steps),
            Session::Surface(v) => v.advance(steps),
        }
        OK
    })
}

/// The fixed time step of a room, tank, pool or 3D surface, seconds (negative
/// status on a bad handle).
#[no_mangle]
pub extern "C" fn fluids_dt(h: u32) -> f64 {
    let mut dt = f64::from(ERR_HANDLE);
    with_slot(h, |s| {
        dt = match &s.session {
            Session::Pool(p) => p.liquid.params().dt,
            Session::Surface(v) => v.liquid.params().dt,
            _ => fluid_of(s).map_or(dt, |f| f.params().dt),
        };
        OK
    });
    dt
}

fn fluid_of(s: &Slot) -> Option<&Fluid> {
    match &s.session {
        Session::Room(r) => Some(&r.fluid),
        Session::Tank(t) => Some(&t.fluid),
        Session::Pool(_) | Session::Surface(_) => None,
    }
}

/// The readouts a learner sees, computed from the fluid.
pub fn readouts(fluid: &Fluid) -> [f64; READOUT_COUNT] {
    let f = fluid.fields();
    let fastest =
        f.u.iter()
            .flat_map(|c| c.iter())
            .fold(0.0f64, |m, v| m.max(v.abs()));
    [
        f.time,
        f.steps as f64,
        f64::from(f.last_solve.iterations),
        fluid.max_divergence(),
        fluid.total_smoke(),
        fastest,
    ]
}

/// Fills the readouts buffer (see [`READOUT_COUNT`]; a pool fills it with
/// its own numbers, see [`pool::POOL_READOUT_COUNT`]); returns its length.
#[no_mangle]
pub extern "C" fn fluids_readouts(h: u32) -> i32 {
    with_slot(h, |s| {
        s.readouts = match (&s.session, fluid_of(s)) {
            (Session::Pool(p), _) => p.readouts,
            (Session::Surface(v), _) => v.readouts,
            (_, Some(f)) => readouts(f),
            (_, None) => [0.0; READOUT_COUNT],
        };
        READOUT_COUNT as i32
    })
}

/// Where the readouts buffer is.
#[no_mangle]
pub extern "C" fn fluids_readouts_ptr(h: u32) -> *const f64 {
    pointer(h, |s| s.readouts.as_ptr())
}

/// Pressure-solve iterations taken by the last step of any room, tank, pool or
/// 3D liquid surface.
#[no_mangle]
pub extern "C" fn fluids_last_iterations(h: u32) -> i32 {
    with_slot(h, |s| match &s.session {
        Session::Room(r) => r.fluid.fields().last_solve.iterations as i32,
        Session::Tank(t) => t.fluid.fields().last_solve.iterations as i32,
        Session::Pool(p) => p.liquid.fields().last_solve.iterations as i32,
        Session::Surface(v) => v.liquid.fields().last_solve.iterations as i32,
    })
}

// ── Rooms ────────────────────────────────────────────────────────────────

/// Cells of the room's smoke volume along `axis` (0 x, 1 y, 2 z).
#[no_mangle]
pub extern "C" fn fluids_room_volume_dim(h: u32, axis: u32) -> i32 {
    with_room(h, |r| match r.fluid.grid().dims().get(axis as usize) {
        Some(n) => *n as i32,
        None => fail(ERR_PARAM, "axis is 0, 1 or 2".to_string()),
    })
}

/// Writes the smoke as one byte per cell; returns the byte count.
#[no_mangle]
pub extern "C" fn fluids_room_volume(h: u32) -> i32 {
    with_room(h, |r| r.volume().len() as i32)
}

/// Where the bytes from the last `fluids_room_volume` are.
#[no_mangle]
pub extern "C" fn fluids_room_volume_ptr(h: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with_room(h, |r| {
        ptr = r.volume().as_ptr();
        OK
    });
    ptr
}

/// Encodes one frame at `width × height`; returns its word count.
#[no_mangle]
pub extern "C" fn fluids_room_encode(h: u32, width: u32, height: u32) -> i32 {
    with_room(h, |r| r.encode(width, height).len() as i32)
}

/// Where the last frame's words are.
#[no_mangle]
pub extern "C" fn fluids_room_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_room(h, |r| {
        ptr = r.encode_words().as_ptr();
        OK
    });
    ptr
}

/// Turns the camera by degrees of yaw and pitch.
#[no_mangle]
pub extern "C" fn fluids_room_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with_room(h, |r| {
        r.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Moves the camera in (`factor` < 1) or out.
#[no_mangle]
pub extern "C" fn fluids_room_zoom(h: u32, factor: f64) -> i32 {
    with_room(h, |r| {
        r.camera.zoom(factor);
        OK
    })
}

/// Packs the room's GPU compute parameters for horizontal resolution `nx`
/// (`8..=256`, or `0` to clear the GPU volume dimension override and revert
/// ray-march step counts to the CPU grid). Returns the float count (0 when
/// cleared), or a negative status code.
#[no_mangle]
pub extern "C" fn fluids_room_gpu_params(h: u32, nx: u32) -> i32 {
    if nx == 0 {
        return with_room(h, |r| {
            r.clear_gpu_volume_dims();
            0
        });
    }
    if !(8..=256).contains(&nx) {
        return fail(ERR_PARAM, "room resolution (8 to 256)".to_string());
    }
    with_room(h, |r| r.fill_gpu_params(nx as usize).len() as i32)
}

/// Where the `f32` parameter block from the last `fluids_room_gpu_params` is.
#[no_mangle]
pub extern "C" fn fluids_room_gpu_params_ptr(h: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_room(h, |r| {
        ptr = r.gpu_params_slice().as_ptr();
        OK
    });
    ptr
}

fn with_scene_meshes(h: u32, f: impl FnOnce(&[simbiguity_render::Mesh]) -> i32) -> i32 {
    with_slot(h, |s| match &s.session {
        Session::Room(r) => f(&r.scene.meshes),
        Session::Surface(v) => f(&v.scene.meshes),
        _ => fail(ERR_HANDLE, "that handle has no 3D meshes".to_string()),
    })
}

fn with_mesh(h: u32, i: u32, f: impl FnOnce(&simbiguity_render::Mesh) -> i32) -> i32 {
    with_scene_meshes(h, |meshes| match meshes.get(i as usize) {
        Some(m) => f(m),
        None => fail(ERR_INDEX, fmt_u32("no mesh ", i, "")),
    })
}

/// How many meshes the 3D room or liquid surface scene has.
#[no_mangle]
pub extern "C" fn fluids_mesh_count(h: u32) -> i32 {
    with_scene_meshes(h, |meshes| meshes.len() as i32)
}

/// Where mesh `i`'s vertex floats start.
#[no_mangle]
pub extern "C" fn fluids_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.vertices.as_ptr();
        OK
    });
    ptr
}

/// How many vertex floats mesh `i` has.
#[no_mangle]
pub extern "C" fn fluids_mesh_vertices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.vertices.len() as i32)
}

/// Where mesh `i`'s indices start.
#[no_mangle]
pub extern "C" fn fluids_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.indices.as_ptr();
        OK
    });
    ptr
}

/// How many indices mesh `i` has.
#[no_mangle]
pub extern "C" fn fluids_mesh_indices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.indices.len() as i32)
}

// ── Tanks ────────────────────────────────────────────────────────────────

/// Stirs the tank at `(fx, fy)` (fractions of the picture, y down) with a
/// drag of `(vx, vy)` picture-widths per second, dropping `dye` there.
#[no_mangle]
pub extern "C" fn fluids_tank_stir(h: u32, fx: f64, fy: f64, vx: f64, vy: f64, dye: f64) -> i32 {
    if ![fx, fy, vx, vy, dye].iter().all(|v| v.is_finite()) {
        return fail(ERR_PARAM, "stir needs finite numbers".to_string());
    }
    with_tank(h, |t| {
        t.stir(fx.clamp(0.0, 1.0), fy.clamp(0.0, 1.0), vx, vy, dye.max(0.0));
        OK
    })
}

/// Sets the tank turning like a whirlpool at `speed` m/s.
#[no_mangle]
pub extern "C" fn fluids_tank_swirl(h: u32, speed: f64) -> i32 {
    if !(speed.is_finite() && speed.abs() <= 2.0) {
        return fail(ERR_PARAM, "swirl speed must be within ±2 m/s".to_string());
    }
    with_tank(h, |t| {
        t.swirl(speed);
        OK
    })
}

/// Draws the tank's dye into its RGBA image.
#[no_mangle]
pub extern "C" fn fluids_tank_render(h: u32) -> i32 {
    with_tank(h, |t| {
        t.render();
        OK
    })
}

/// The tank or pool picture's width in pixels.
#[no_mangle]
pub extern "C" fn fluids_image_width(h: u32) -> i32 {
    with_picture(h, |_, w, _| w as i32)
}

/// The tank or pool picture's height in pixels.
#[no_mangle]
pub extern "C" fn fluids_image_height(h: u32) -> i32 {
    with_picture(h, |_, _, ht| ht as i32)
}

/// Where the tank or pool picture's RGBA bytes are.
#[no_mangle]
pub extern "C" fn fluids_image_ptr(h: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with_picture(h, |image, _, _| {
        ptr = image.as_ptr();
        OK
    });
    ptr
}

// ── Pools (liquid water seen from the side) ─────────────────────────────

/// Builds liquid scene `kind`: 0 a tap filling a basin, 1 a tank emptying
/// through a hole, 2 a pebble dropped into a still pond. Returns a handle,
/// or 0.
#[no_mangle]
pub extern "C" fn fluids_pool_new(kind: u32) -> u32 {
    let Some(kind) = parse_pool_kind(kind) else {
        return 0;
    };
    match PoolView::new(kind) {
        Ok(p) => insert(Session::Pool(Box::new(p))),
        Err(e) => {
            fail(ERR_PARAM, fluid_error_message(e));
            0
        }
    }
}

/// Builds liquid scene `kind` scaled by `scale` (`1` or `2`), selecting
/// `precon` (`0` = Multigrid, `1` = MIC(0)) and narrow-band width
/// `narrow_band` (`0` = full particles). Returns a handle, or 0.
#[no_mangle]
pub extern "C" fn fluids_pool_new_scaled(
    kind: u32,
    scale: u32,
    precon: u32,
    narrow_band: u32,
) -> u32 {
    let Some(kind) = parse_pool_kind(kind) else {
        return 0;
    };
    let Some(preconditioner) = parse_preconditioner_or_fail(precon) else {
        return 0;
    };
    match PoolView::new_with(kind, scale as usize, preconditioner, narrow_band as usize) {
        Ok(p) => insert(Session::Pool(Box::new(p))),
        Err(e) => {
            fail(ERR_PARAM, fluid_error_message(e));
            0
        }
    }
}

/// Enables (`enabled != 0`) or disables (`0`) the narrow-band debug view on
/// a pool, colouring narrow-band cells, interior cells and particles.
#[no_mangle]
pub extern "C" fn fluids_pool_set_debug(h: u32, enabled: u32) -> i32 {
    with_pool(h, |p| {
        p.debug_narrow_band = enabled != 0;
        OK
    })
}

/// Drops a pebble into the pool at `fx` (a fraction of the picture's width).
#[no_mangle]
pub extern "C" fn fluids_pool_drop(h: u32, fx: f64) -> i32 {
    if !fx.is_finite() {
        return fail(ERR_PARAM, "drop position must be a number".to_string());
    }
    with_pool(h, |p| {
        p.drop_pebble(fx);
        OK
    })
}

/// Draws the pool's water into its RGBA image.
#[no_mangle]
pub extern "C" fn fluids_pool_render(h: u32) -> i32 {
    with_pool(h, |p| {
        p.render();
        OK
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A handle is a ticket: valid until freed, then refused with
    /// `ERR_HANDLE`, so a page holding a stale number gets an error
    /// instead of someone else's simulation.
    #[test]
    fn a_freed_handle_is_refused() {
        let h = fluids_tank_new();
        assert!(h > 0);
        assert_eq!(fluids_advance(h, 1), OK);
        assert_eq!(fluids_free(h), OK);
        assert_eq!(fluids_advance(h, 1), ERR_HANDLE);
        assert_eq!(fluids_free(h), ERR_HANDLE);
        assert_eq!(fluids_advance(0, 1), ERR_HANDLE);
    }

    /// Scenes are numbered 0, 1 and 2; asking for scene 7 returns the
    /// failure handle 0 and leaves a reason the page can show.
    #[test]
    fn an_unknown_scene_fails_with_a_reason() {
        assert_eq!(fluids_room_new(7), 0);
        assert!(status::last_error().contains("no scene 7"));
    }

    /// A room's calls refuse a tank handle and vice versa: the page cannot
    /// stir smoke that is not a tank.
    #[test]
    fn rooms_and_tanks_refuse_each_others_calls() {
        let tank = fluids_tank_new();
        assert_eq!(fluids_room_zoom(tank, 0.9), ERR_HANDLE);
        assert_eq!(fluids_room_volume(tank), ERR_HANDLE);
        let room = fluids_room_new(0);
        assert_eq!(fluids_tank_swirl(room, 0.1), ERR_HANDLE);
        assert_eq!(fluids_image_width(room), ERR_HANDLE);
        fluids_free(tank);
        fluids_free(room);
    }

    /// The page may step at most 600 at once (ten seconds of tank), so one
    /// bad call cannot freeze the browser tab.
    #[test]
    fn advance_refuses_huge_step_counts() {
        let h = fluids_tank_new();
        assert_eq!(fluids_advance(h, 601), ERR_PARAM);
        fluids_free(h);
    }

    /// The readouts buffer holds six numbers, in order: time, steps,
    /// iterations, divergence, smoke and fastest speed. After two tank
    /// steps of 1/60 s (plus the one the constructor takes to drop the
    /// dye), time is 3/60 s and steps is 3.
    #[test]
    fn readouts_report_time_and_steps() {
        let h = fluids_tank_new();
        fluids_advance(h, 2);
        assert_eq!(fluids_readouts(h), READOUT_COUNT as i32);
        let r = SLOTS.with(|s| s.borrow()[h as usize - 1].as_ref().map(|s| s.readouts));
        let r = r.expect("live slot");
        assert!((r[0] - 3.0 / 60.0).abs() < 1e-12);
        assert_eq!(r[1], 3.0);
        assert!(r[4] > 0.0, "the three drops of dye are counted");
        assert!(!fluids_readouts_ptr(h).is_null());
        fluids_free(h);
        assert!(fluids_readouts_ptr(h).is_null());
    }

    /// Stirring needs real numbers and a swirl must stay gentle; NaN or a
    /// 5 m/s whirlpool is refused with `ERR_PARAM`.
    #[test]
    fn stir_and_swirl_validate_their_numbers() {
        let h = fluids_tank_new();
        assert_eq!(fluids_tank_stir(h, 0.5, 0.5, f64::NAN, 0.0, 0.1), ERR_PARAM);
        assert_eq!(fluids_tank_stir(h, 0.5, 0.5, 1.0, 0.0, 0.1), OK);
        assert_eq!(fluids_tank_swirl(h, 5.0), ERR_PARAM);
        assert_eq!(fluids_tank_swirl(h, 0.2), OK);
        fluids_free(h);
    }

    /// The room hands over a volume of one byte per cell, and its sizes
    /// match the grid: 24 × 40 × 24 cells.
    #[test]
    fn a_room_volume_matches_its_grid() {
        let h = fluids_room_new(0);
        let dims: Vec<i32> = (0..3).map(|a| fluids_room_volume_dim(h, a)).collect();
        assert_eq!(dims, [24, 40, 24]);
        assert_eq!(fluids_room_volume(h), 24 * 40 * 24);
        assert_eq!(fluids_room_volume_dim(h, 3), ERR_PARAM);
        assert!(fluids_mesh_count(h) > 0);
        assert_eq!(fluids_mesh_vertices_len(h, 999), ERR_INDEX);
        fluids_free(h);
    }

    /// The whole room round trip the page makes each frame: read the step,
    /// turn and zoom the camera, encode a frame, and find the words, the
    /// smoke bytes and every mesh's vertices and indices by pointer.
    #[test]
    fn a_room_frame_is_reachable_through_its_pointers() {
        let h = fluids_room_new(1);
        assert!((fluids_dt(h) - room::ROOM_DT).abs() < 1e-15);
        assert_eq!(fluids_room_orbit(h, 10.0, 5.0), OK);
        assert_eq!(fluids_room_zoom(h, 0.9), OK);
        assert!(fluids_room_encode(h, 320, 240) > 2);
        assert!(!fluids_room_commands_ptr(h).is_null());
        fluids_room_volume(h);
        assert!(!fluids_room_volume_ptr(h).is_null());
        assert!(fluids_mesh_indices_len(h, 0) > 0);
        assert!(!fluids_mesh_vertices_ptr(h, 0).is_null());
        assert!(!fluids_mesh_indices_ptr(h, 0).is_null());
        assert!(fluids_mesh_indices_ptr(h, 999).is_null());
        fluids_free(h);
        assert_eq!(fluids_dt(h), f64::from(ERR_HANDLE));
    }

    /// The tank draws its own RGBA picture, 600 × 400 pixels, which the
    /// page copies out by pointer.
    #[test]
    fn a_tank_picture_is_reachable_through_its_pointer() {
        let h = fluids_tank_new();
        assert_eq!(fluids_tank_render(h), OK);
        assert_eq!((fluids_image_width(h), fluids_image_height(h)), (600, 400));
        assert!(!fluids_image_ptr(h).is_null());
        fluids_free(h);
        assert!(fluids_image_ptr(h).is_null());
    }

    /// Liquid scenes are numbered 0, 1 and 2 too; scene 9 returns the
    /// failure handle 0 with a reason that names the valid scenes.
    #[test]
    fn an_unknown_pool_scene_fails_with_a_reason() {
        assert_eq!(fluids_pool_new(9), 0);
        assert!(status::last_error().contains("no pool scene 9"));
    }

    /// The page's whole round trip with a pond: step it, read its own six
    /// readouts, drop a pebble, draw it and find the 576 × 384 picture by
    /// pointer (96 × 64 cells of 6 pixels). The step is the pool's 1/240 s.
    #[test]
    fn a_pool_round_trip_through_the_bridge() {
        let h = fluids_pool_new(2);
        assert!(h > 0);
        assert!((fluids_dt(h) - pool::POOL_DT).abs() < 1e-15);
        assert_eq!(fluids_advance(h, 2), OK);
        assert_eq!(fluids_readouts(h), READOUT_COUNT as i32);
        let r = SLOTS.with(|s| s.borrow()[h as usize - 1].as_ref().map(|s| s.readouts));
        let r = r.expect("live slot");
        assert!((r[0] - 2.0 * pool::POOL_DT).abs() < 1e-12, "time {}", r[0]);
        assert!(r[1] > 0.0, "the pond holds water");
        assert_eq!(fluids_pool_drop(h, 0.25), OK);
        assert_eq!(fluids_pool_render(h), OK);
        assert_eq!((fluids_image_width(h), fluids_image_height(h)), (576, 384));
        assert!(!fluids_image_ptr(h).is_null());
        fluids_free(h);
    }

    /// A pebble needs a real place to land: NaN is refused with
    /// `ERR_PARAM`, and pool calls refuse a tank's handle, as tank calls
    /// refuse a pool's.
    #[test]
    fn pools_validate_drops_and_refuse_other_handles() {
        let pond = fluids_pool_new(2);
        assert_eq!(fluids_pool_drop(pond, f64::NAN), ERR_PARAM);
        assert_eq!(fluids_tank_swirl(pond, 0.1), ERR_HANDLE);
        let tank = fluids_tank_new();
        assert_eq!(fluids_pool_render(tank), ERR_HANDLE);
        assert_eq!(fluids_pool_drop(tank, 0.5), ERR_HANDLE);
        let room = fluids_room_new(0);
        assert_eq!(fluids_image_ptr(room), core::ptr::null());
        fluids_free(pond);
        fluids_free(tank);
        fluids_free(room);
    }

    /// Scaled constructors validate scene/preconditioner/scale codes, toggle
    /// narrow-band debug on pools, and report last pressure-solve iterations
    /// for rooms, tanks and pools.
    #[test]
    fn scaled_exports_debug_toggle_and_last_iterations_work() {
        assert_eq!(fluids_room_new_scaled(0, 16, 9), 0);
        assert!(status::last_error().contains("no preconditioner 9"));
        assert_eq!(fluids_tank_new_scaled(5, 0), 0);
        assert_eq!(fluids_pool_new_scaled(0, 5, 0, 3), 0);

        let room = fluids_room_new_scaled(0, 16, 0);
        assert!(room > 0);
        assert_eq!(fluids_room_volume_dim(room, 0), 16);
        assert_eq!(fluids_advance(room, 2), OK);
        assert!(fluids_last_iterations(room) >= 0);

        let tank = fluids_tank_new_scaled(1, 1);
        assert!(tank > 0);
        assert_eq!(fluids_advance(tank, 1), OK);
        assert!(fluids_last_iterations(tank) >= 0);

        let pool = fluids_pool_new_scaled(2, 1, 0, 3);
        assert!(pool > 0);
        assert_eq!(fluids_pool_set_debug(pool, 1), OK);
        assert_eq!(fluids_pool_set_debug(tank, 1), ERR_HANDLE);
        assert_eq!(fluids_advance(pool, 1), OK);
        assert!(fluids_last_iterations(pool) >= 0);
        assert_eq!(fluids_last_iterations(0), ERR_HANDLE);

        fluids_free(room);
        fluids_free(tank);
        fluids_free(pool);
    }

    /// `fluids_room_gpu_params` packs 48 floats for valid resolutions, rejects
    /// invalid sizes or non-room handles, and clears the override when `nx == 0`.
    #[test]
    fn fluids_room_gpu_params_validates_and_clears() {
        let room = fluids_room_new(0);
        let tank = fluids_tank_new();
        assert_eq!(fluids_room_gpu_params(room, 4), ERR_PARAM);
        assert_eq!(fluids_room_gpu_params(room, 512), ERR_PARAM);
        assert_eq!(fluids_room_gpu_params(tank, 128), ERR_HANDLE);
        assert_eq!(
            fluids_room_gpu_params(room, 128),
            room::GPU_PARAMS_LEN as i32
        );
        let ptr = fluids_room_gpu_params_ptr(room);
        assert!(!ptr.is_null());
        // SAFETY: `ptr` points to the 48-element `[f32; 48]` buffer inside `RoomView`.
        let packed = unsafe { core::slice::from_raw_parts(ptr, room::GPU_PARAMS_LEN) };
        assert_eq!(packed[0], 128.0);
        assert_eq!(packed[1], 213.0);
        assert_eq!(packed[2], 128.0);
        assert_eq!(fluids_room_gpu_params(room, 0), 0);
        assert!(fluids_room_gpu_params_ptr(tank).is_null());
        fluids_free(room);
        fluids_free(tank);
    }

    /// Calling `fluids_room_gpu_params` or encoding GPU ray-march steps never
    /// mutates the CPU fluid state: two identical CPU candle runs produce the
    /// exact same `fluids_fingerprint` hash.
    #[test]
    fn fluids_cpu_fallback_state_hash_unchanged() {
        let a = fluids_room_new(0);
        let b = fluids_room_new(0);
        assert_eq!(fluids_room_gpu_params(b, 128), room::GPU_PARAMS_LEN as i32);
        assert_eq!(fluids_room_gpu_params(b, 0), 0);
        assert_eq!(fluids_advance(a, 15), OK);
        assert_eq!(fluids_advance(b, 15), OK);
        assert_eq!(fluids_fingerprint(a), fluids_fingerprint(b));
        assert_ne!(fluids_fingerprint(a), 0);
        fluids_free(a);
        fluids_free(b);
    }

    /// `fluids_set_threads` and `fluids_threads` attach and clear the solver
    /// thread pool across active room, tank, and pool sessions, returning `1`
    /// when reset to serial execution.
    #[test]
    fn fluids_thread_pool_exports_attach_and_reset() {
        assert_eq!(fluids_threads(), 1);
        let room = fluids_room_new(0);
        let tank = fluids_tank_new();
        let pool = fluids_pool_new_scaled(2, 1, 0, 3);
        let n = fluids_set_threads(2);
        assert_eq!(n, 2);
        assert_eq!(fluids_threads(), 2);
        let room2 = fluids_room_new(0);
        assert_eq!(fluids_advance(room, 1), OK);
        assert_eq!(fluids_advance(room2, 1), OK);
        assert_eq!(fluids_set_threads(1), 1);
        assert_eq!(fluids_threads(), 1);
        fluids_free(room);
        fluids_free(room2);
        fluids_free(tank);
        fluids_free(pool);
    }
}
