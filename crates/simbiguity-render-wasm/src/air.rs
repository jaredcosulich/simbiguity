//! The "light in the air" demo's browser bridge: three rooms
//! ([`crate::air_scene`]) filled with dust, smoke or fog, with the air
//! switchable on and off and the dust motes stepped on a fixed clock.
//!
//! Exports (`render_air_*`) follow the same rules as the other views: plain
//! numbers in, status codes out, bulk data through linear memory.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_render::media::transmittance;
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, OrbitCamera, Scene};

use crate::air_scene::{air_scene, room_medium, AirRoom};
use crate::status::OK;

/// Values `render_air_readouts` reports, in order.
pub const AIR_READOUT_COUNT: usize = 7;

/// The motes' fixed step, seconds: they always advance in steps of this
/// size, whatever the frame rate, so a run is reproducible.
pub const STEP: f64 = 1.0 / 60.0;

/// One room of the demo and its frame buffers.
#[derive(Debug, Clone)]
pub struct AirView {
    /// The scene.
    pub scene: Scene,
    /// Where the camera stands.
    pub camera: OrbitCamera,
    /// Which room.
    pub room: AirRoom,
    /// Whether the air is on.
    pub air: bool,
    /// Wall-clock time not yet stepped, seconds.
    pending: f64,
    buf: FrameBuf,
    out: CommandBuffer,
}

impl AirView {
    /// Room `room`, with its air on or off.
    pub fn new(room: AirRoom, air: bool) -> AirView {
        let camera = match room {
            AirRoom::Sunbeam => OrbitCamera {
                target: Vec3::new(0.9, 0.9, -0.2),
                yaw: -100f64.to_radians(),
                pitch: 0.12,
                distance: 2.9,
                min_distance: 1.2,
                max_distance: 3.0,
                ..OrbitCamera::default()
            },
            AirRoom::Study => OrbitCamera {
                target: Vec3::new(0.1, 1.0, -0.8),
                yaw: 30f64.to_radians(),
                pitch: 0.2,
                distance: 2.8,
                min_distance: 1.0,
                max_distance: 3.0,
                ..OrbitCamera::default()
            },
            AirRoom::Hallway => OrbitCamera {
                target: Vec3::new(0.0, 1.45, -6.0),
                yaw: 0.0,
                pitch: 0.06,
                distance: 6.8,
                min_distance: 2.0,
                max_distance: 6.9,
                ..OrbitCamera::default()
            },
        };
        AirView {
            scene: air_scene(room, air),
            camera,
            room,
            air,
            pending: 0.0,
            buf: FrameBuf::with_shadow_cache(),
            out: CommandBuffer::new(),
        }
    }

    /// Advances the motes by `seconds` of wall-clock time, in fixed
    /// [`STEP`]s; a remainder waits for the next call.
    pub fn advance(&mut self, seconds: f64) {
        if !(seconds.is_finite() && seconds > 0.0) {
            return;
        }
        // A long pause (a hidden tab) is not worth replaying: cap it.
        self.pending += seconds.min(1.0);
        while self.pending >= STEP {
            if let Some(m) = self.scene.motes.as_mut() {
                m.step(STEP);
            }
            self.pending -= STEP;
        }
    }

    /// Encodes one frame; returns its words.
    pub fn encode(&mut self, width: u32, height: u32) -> &[u32] {
        encode_frame(
            &self.scene,
            &self.camera,
            width,
            height,
            &mut self.buf,
            &mut self.out,
        );
        self.out.words()
    }

    /// The numbers the page shows: `[room, air on (1/0), extinction σt
    /// per metre, the fraction of light that crosses 10 m, visibility in
    /// metres (where a dark object fades to 2 % contrast, ln 50 / σt),
    /// motes, simulated seconds]`. The air's numbers are the room's medium
    /// even when it is switched off, so the page can say what it would be.
    pub fn readouts(&self) -> [f64; AIR_READOUT_COUNT] {
        let m = room_medium(self.room);
        let sigma_t = (m.scattering + m.absorption) * m.density;
        let visibility = if sigma_t > 0.0 {
            50f64.ln() / sigma_t
        } else {
            f64::INFINITY
        };
        let (motes, seconds) = self.scene.motes.as_ref().map_or((0.0, 0.0), |m| {
            (m.positions().len() as f64, m.steps() as f64 * STEP)
        });
        [
            self.room as u32 as f64,
            if self.air { 1.0 } else { 0.0 },
            sigma_t,
            transmittance(sigma_t, 10.0),
            visibility,
            motes,
            seconds,
        ]
    }
}

type Slot = (AirView, [f64; AIR_READOUT_COUNT]);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

#[inline(never)]
fn with_fn(h: u32, f: fn(&mut AirView, &mut [f64; AIR_READOUT_COUNT]) -> i32) -> i32 {
    with_dyn(h, &mut |v, r| f(v, r))
}

#[inline(never)]
fn with_f64_fn(h: u32, a: f64, f: fn(&mut AirView, f64) -> i32) -> i32 {
    with_dyn(h, &mut |v, _| f(v, a))
}

#[inline(never)]
fn with_ptr_fn(
    h: u32,
    f: fn(&mut AirView, &mut [f64; AIR_READOUT_COUNT]) -> *const (),
) -> *const () {
    let mut ptr = core::ptr::null();
    with_dyn(h, &mut |v, r| {
        ptr = f(v, r);
        OK
    });
    ptr
}

#[inline(never)]
fn with_dyn(h: u32, f: &mut dyn FnMut(&mut AirView, &mut [f64; AIR_READOUT_COUNT]) -> i32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, r)) => f(v, r),
            None => crate::status::fail_handle("air", h),
        }
    })
}

/// A new view: room (`0` sunbeam, `1` study, `2` hallway) and whether the
/// air is on (`1`) or off (`0`). Returns its handle (never `0`), or
/// [`crate::status::ERR_INDEX`] for a room that does not exist.
#[no_mangle]
pub extern "C" fn render_air_new(room: u32, air: u32) -> i32 {
    let Some(room) = AirRoom::from_index(room) else {
        return crate::status::fail_index("room", room);
    };
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        t.push(Some((
            AirView::new(room, air != 0),
            [0.0; AIR_READOUT_COUNT],
        )));
        t.len() as i32
    })
}

/// Frees view `h`.
#[no_mangle]
pub extern "C" fn render_air_free(h: u32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => crate::status::fail_handle("air", h),
        }
    })
}

/// Advances the motes by `seconds` of wall-clock time (fixed steps).
#[no_mangle]
pub extern "C" fn render_air_advance(h: u32, seconds: f64) -> i32 {
    with_f64_fn(h, seconds, |v, s| {
        v.advance(s);
        OK
    })
}

/// Encodes a frame; returns its word count (words at `render_air_commands_ptr`).
#[no_mangle]
pub extern "C" fn render_air_encode(h: u32, width: u32, height: u32) -> i32 {
    with_dyn(h, &mut |v, _| v.encode(width, height).len() as i32)
}

/// Where the last encoded frame's words start.
#[no_mangle]
pub extern "C" fn render_air_commands_ptr(h: u32) -> *const u32 {
    with_ptr_fn(h, |v, _| v.out.words().as_ptr().cast()).cast()
}

/// Orbits the camera by degrees.
#[no_mangle]
pub extern "C" fn render_air_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with_dyn(h, &mut |v, _| {
        v.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Zooms the camera by `factor` (below 1 moves closer).
#[no_mangle]
pub extern "C" fn render_air_zoom(h: u32, factor: f64) -> i32 {
    with_f64_fn(h, factor, |v, f| {
        v.camera.zoom(f);
        OK
    })
}

/// Fills the readouts buffer; returns its length.
#[no_mangle]
pub extern "C" fn render_air_readouts(h: u32) -> i32 {
    with_fn(h, |v, r| {
        *r = v.readouts();
        AIR_READOUT_COUNT as i32
    })
}

/// Where the readouts buffer starts.
#[no_mangle]
pub extern "C" fn render_air_readouts_ptr(h: u32) -> *const f64 {
    with_ptr_fn(h, |_, r| r.as_ptr().cast()).cast()
}

#[inline(never)]
fn air_mesh_stat(h: u32, i: u32, kind: u32) -> i32 {
    with_dyn(h, &mut |v, _| {
        crate::status::scene_mesh_stat(&v.scene, i, kind)
    })
}

#[inline(never)]
fn air_mesh_ptr(h: u32, i: u32, kind: u32) -> *const () {
    let mut ptr = core::ptr::null();
    with_dyn(h, &mut |v, _| {
        ptr = crate::status::scene_mesh_ptr(&v.scene, i, kind);
        OK
    });
    ptr
}

/// How many meshes the scene has.
#[no_mangle]
pub extern "C" fn render_air_mesh_count(h: u32) -> i32 {
    with_fn(h, |v, _| v.scene.meshes.len() as i32)
}

/// Where mesh `i`'s vertex floats start.
#[no_mangle]
pub extern "C" fn render_air_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    air_mesh_ptr(h, i, 0).cast()
}

/// How many vertex floats mesh `i` has.
#[no_mangle]
pub extern "C" fn render_air_mesh_vertices_len(h: u32, i: u32) -> i32 {
    air_mesh_stat(h, i, 0)
}

/// Where mesh `i`'s indices start.
#[no_mangle]
pub extern "C" fn render_air_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    air_mesh_ptr(h, i, 2).cast()
}

/// How many indices mesh `i` has.
#[no_mangle]
pub extern "C" fn render_air_mesh_indices_len(h: u32, i: u32) -> i32 {
    air_mesh_stat(h, i, 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::{ERR_HANDLE, ERR_INDEX};
    use simbiguity_render::{Command, Program};

    fn frame(h: u32) -> Vec<Command> {
        let n = render_air_encode(h, 320, 200);
        assert!(n > 0);
        // SAFETY: the view is alive and its buffer holds `n` words until the
        // next encode on this thread.
        let words = unsafe { core::slice::from_raw_parts(render_air_commands_ptr(h), n as usize) };
        CommandBuffer::decode(words).unwrap_or_default()
    }

    fn draws_air(commands: &[Command]) -> bool {
        commands
            .iter()
            .any(|c| matches!(c, Command::FullscreenPass(Program::Air)))
    }

    fn readouts(h: u32) -> [f64; AIR_READOUT_COUNT] {
        assert_eq!(render_air_readouts(h), AIR_READOUT_COUNT as i32);
        let mut r = [0.0; AIR_READOUT_COUNT];
        // SAFETY: the readouts buffer of a live view is AIR_READOUT_COUNT long.
        r.copy_from_slice(unsafe {
            core::slice::from_raw_parts(render_air_readouts_ptr(h), AIR_READOUT_COUNT)
        });
        r
    }

    /// The page's whole life through the exports: make the sunbeam room,
    /// draw a frame (it marches the air), orbit and zoom, free it, and find
    /// the handle gone after.
    #[test]
    fn a_view_draws_its_air_and_frees() {
        let h = render_air_new(0, 1);
        assert!(h > 0);
        let h = h as u32;
        assert!(draws_air(&frame(h)));
        assert_eq!(render_air_orbit(h, 10.0, 5.0), OK);
        assert_eq!(render_air_zoom(h, 0.9), OK);
        assert_eq!(render_air_free(h), OK);
        assert_eq!(render_air_free(h), ERR_HANDLE);
        assert_eq!(render_air_encode(h, 320, 200), ERR_HANDLE);
    }

    /// Switching the air off removes the ray-march pass entirely: perfectly
    /// clear air costs nothing and changes nothing on screen.
    #[test]
    fn clear_air_draws_no_air_pass() {
        let h = render_air_new(0, 0) as u32;
        assert!(!draws_air(&frame(h)));
        assert_eq!(render_air_free(h), OK);
    }

    /// Handles and indices from the page are checked: there is no room 3,
    /// no view 0, and asking for a mesh past the end is an error, never a
    /// read of memory that is not a mesh.
    #[test]
    fn bad_rooms_handles_and_meshes_are_refused() {
        assert_eq!(render_air_new(3, 1), ERR_INDEX);
        assert_eq!(render_air_readouts(0), ERR_HANDLE);
        assert_eq!(render_air_advance(0, 1.0), ERR_HANDLE);
        let h = render_air_new(2, 1) as u32;
        let meshes = render_air_mesh_count(h);
        assert!(meshes > 0);
        assert!(render_air_mesh_vertices_len(h, 0) > 0);
        assert!(render_air_mesh_indices_len(h, 0) > 0);
        assert!(!render_air_mesh_vertices_ptr(h, 0).is_null());
        assert!(!render_air_mesh_indices_ptr(h, 0).is_null());
        assert_eq!(render_air_mesh_indices_len(h, meshes as u32), ERR_INDEX);
        assert_eq!(render_air_free(h), OK);
    }

    /// The readouts are Beer–Lambert worked out for the room's air: the
    /// light left after 10 m is e^(−σt·10), and visibility, where a dark
    /// object fades to 2 % contrast, is ln 50 / σt. The numbers describe the
    /// room's air even when it is switched off, so the page can name it.
    #[test]
    fn readouts_follow_beer_lambert() {
        for air in [1, 0] {
            let h = render_air_new(2, air) as u32;
            let r = readouts(h);
            assert_eq!(r[0], 2.0);
            assert_eq!(r[1], air as f64);
            let sigma_t = r[2];
            assert!(sigma_t > 0.0);
            assert!((r[3] - (-sigma_t * 10.0).exp()).abs() < 1e-12);
            assert!((r[4] - 50f64.ln() / sigma_t).abs() < 1e-9);
            assert_eq!(render_air_free(h), OK);
        }
    }

    /// The motes step on a fixed 1/60 s clock whatever the frame rate: two
    /// views fed the same total time in different-sized chunks end up in
    /// bit-identical places, which is what lets a `#t=4` link always show
    /// the same picture.
    #[test]
    fn motes_advance_on_a_fixed_clock() {
        let mut a = AirView::new(AirRoom::Sunbeam, true);
        let mut b = AirView::new(AirRoom::Sunbeam, true);
        a.advance(0.5);
        for _ in 0..30 {
            b.advance(1.0 / 60.0 + 1e-12);
        }
        let (ma, mb) = (a.scene.motes.as_ref(), b.scene.motes.as_ref());
        let (Some(ma), Some(mb)) = (ma, mb) else {
            panic!("the sunbeam room has motes");
        };
        assert_eq!(ma.steps(), 30);
        assert_eq!(ma.steps(), mb.steps());
        assert_eq!(ma.positions(), mb.positions());
        assert!(a.readouts()[5] > 0.0);
        assert!((a.readouts()[6] - 0.5).abs() < 1e-9);
    }

    /// Nonsense times from the page (negative, NaN) do nothing, and a long
    /// pause such as a hidden tab is capped at one second rather than
    /// replayed step by step.
    #[test]
    fn bad_and_huge_times_are_ignored_or_capped() {
        let mut v = AirView::new(AirRoom::Sunbeam, true);
        v.advance(-1.0);
        v.advance(f64::NAN);
        assert_eq!(v.readouts()[6], 0.0);
        v.advance(3600.0);
        // One second's worth of whole steps; any rounding remainder below
        // one step waits for the next call rather than being lost.
        let stepped = v.readouts()[6];
        assert!(
            (1.0 - STEP - 1e-9..=1.0 + 1e-9).contains(&stepped),
            "{stepped}"
        );
    }
}
