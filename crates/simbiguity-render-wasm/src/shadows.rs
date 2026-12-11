//! The shadows demo's browser bridge: three rooms ([`crate::shadows_scene`])
//! whose lights cast soft shadows, with the light's size as the one dial.
//!
//! Exports (`render_shadows_*`) follow the same rules as the other views: plain
//! numbers in, status codes out, bulk data through linear memory.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, Mesh, OrbitCamera, Scene};

use crate::shadows_scene::{seat_penumbra, shadows_scene, Room, BULB_AT, SEAT_TOP, SIZES};
use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};

/// Values `render_shadows_readouts` reports, in order.
pub const SH_READOUT_COUNT: usize = 4;

/// One shadows-demo room and its frame buffers.
#[derive(Debug, Clone)]
pub struct ShadowsView {
    /// The scene.
    pub scene: Scene,
    /// Where the camera stands.
    pub camera: OrbitCamera,
    /// Which room.
    pub room: Room,
    /// Index into [`SIZES`].
    pub size: usize,
    buf: FrameBuf,
    out: CommandBuffer,
}

impl ShadowsView {
    /// Room `room` with its light at size index `size`.
    pub fn new(room: Room, size: usize) -> ShadowsView {
        let size = size.min(SIZES.len() - 1);
        let camera = match room {
            Room::Bulb => OrbitCamera {
                target: Vec3::new(0.0, 0.75, 0.0),
                yaw: 25f64.to_radians(),
                pitch: 22f64.to_radians(),
                distance: 3.2,
                min_distance: 1.0,
                max_distance: 5.0,
                ..OrbitCamera::default()
            },
            Room::Window => OrbitCamera {
                target: Vec3::new(0.3, 0.6, 0.0),
                yaw: -70f64.to_radians(),
                pitch: 28f64.to_radians(),
                distance: 1.9,
                min_distance: 0.8,
                max_distance: 2.0,
                ..OrbitCamera::default()
            },
            Room::Lattice => OrbitCamera {
                target: Vec3::new(0.0, 1.2, 0.0),
                yaw: 30f64.to_radians(),
                pitch: 12f64.to_radians(),
                distance: 2.0,
                min_distance: 1.0,
                max_distance: 2.2,
                ..OrbitCamera::default()
            },
        };
        ShadowsView {
            scene: shadows_scene(room, size),
            camera,
            room,
            size,
            buf: FrameBuf::new(),
            out: CommandBuffer::new(),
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

    /// The numbers the page shows: `[room, light size (metres for a bulb,
    /// degrees for the sun), the chair seat's penumbra on the floor in
    /// centimetres (bulb room only, else 0), the seat's height under the
    /// bulb in metres]`.
    pub fn readouts(&self) -> [f64; SH_READOUT_COUNT] {
        let (bulb, sun) = SIZES[self.size];
        let size = if self.room == Room::Window {
            sun.to_degrees()
        } else {
            bulb
        };
        let penumbra = if self.room == Room::Bulb {
            seat_penumbra(bulb) * 100.0
        } else {
            0.0
        };
        [
            self.room as u32 as f64,
            size,
            penumbra,
            BULB_AT.y - SEAT_TOP,
        ]
    }
}

type Slot = (ShadowsView, [f64; SH_READOUT_COUNT]);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

fn with(h: u32, mut f: impl FnMut(&mut ShadowsView, &mut [f64; SH_READOUT_COUNT]) -> i32) -> i32 {
    with_dyn(h, &mut f)
}

#[inline(never)]
fn with_dyn(
    h: u32,
    f: &mut dyn FnMut(&mut ShadowsView, &mut [f64; SH_READOUT_COUNT]) -> i32,
) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, r)) => f(v, r),
            None => crate::status::fail_handle("shadows", h),
        }
    })
}

/// A new shadows view: room (`0` bulb, `1` window, `2` lattice) and light
/// size index (`0..4`). Returns its handle (never `0`), or [`ERR_INDEX`]
/// for a room that does not exist.
#[no_mangle]
pub extern "C" fn render_shadows_new(room: u32, size: u32) -> i32 {
    let Some(room) = Room::from_index(room) else {
        return fail(ERR_INDEX, std::format!("no room {room}"));
    };
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        t.push(Some((
            ShadowsView::new(room, size as usize),
            [0.0; SH_READOUT_COUNT],
        )));
        t.len() as i32
    })
}

/// Frees view `h`.
#[no_mangle]
pub extern "C" fn render_shadows_free(h: u32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => fail(ERR_HANDLE, std::format!("no shadows view with handle {h}")),
        }
    })
}

/// Encodes a frame; returns its word count (words at `render_shadows_commands_ptr`).
#[no_mangle]
pub extern "C" fn render_shadows_encode(h: u32, width: u32, height: u32) -> i32 {
    with(h, |v, _| v.encode(width, height).len() as i32)
}

/// Where the last encoded frame's words start.
#[no_mangle]
pub extern "C" fn render_shadows_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with(h, |v, _| {
        ptr = v.out.words().as_ptr();
        OK
    });
    ptr
}

/// Orbits the camera by degrees.
#[no_mangle]
pub extern "C" fn render_shadows_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with(h, |v, _| {
        v.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Zooms the camera by `factor` (below 1 moves closer).
#[no_mangle]
pub extern "C" fn render_shadows_zoom(h: u32, factor: f64) -> i32 {
    with(h, |v, _| {
        v.camera.zoom(factor);
        OK
    })
}

/// Fills the readouts buffer; returns its length.
#[no_mangle]
pub extern "C" fn render_shadows_readouts(h: u32) -> i32 {
    with(h, |v, r| {
        *r = v.readouts();
        SH_READOUT_COUNT as i32
    })
}

/// Where the readouts buffer starts.
#[no_mangle]
pub extern "C" fn render_shadows_readouts_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with(h, |_, r| {
        ptr = r.as_ptr();
        OK
    });
    ptr
}

fn with_mesh(h: u32, i: u32, mut f: impl FnMut(&Mesh) -> i32) -> i32 {
    with_mesh_dyn(h, i, &mut f)
}

#[inline(never)]
fn with_mesh_dyn(h: u32, i: u32, f: &mut dyn FnMut(&Mesh) -> i32) -> i32 {
    with_dyn(h, &mut |v, _| match v.scene.meshes.get(i as usize) {
        Some(m) => f(m),
        None => crate::status::fail_index("mesh", i),
    })
}

/// How many meshes the scene has.
#[no_mangle]
pub extern "C" fn render_shadows_mesh_count(h: u32) -> i32 {
    with(h, |v, _| v.scene.meshes.len() as i32)
}

/// Where mesh `i`'s vertex floats start.
#[no_mangle]
pub extern "C" fn render_shadows_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.vertices.as_ptr();
        OK
    });
    ptr
}

/// How many vertex floats mesh `i` has.
#[no_mangle]
pub extern "C" fn render_shadows_mesh_vertices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.vertices.len() as i32)
}

/// Where mesh `i`'s indices start.
#[no_mangle]
pub extern "C" fn render_shadows_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.indices.as_ptr();
        OK
    });
    ptr
}

/// How many indices mesh `i` has.
#[no_mangle]
pub extern "C" fn render_shadows_mesh_indices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.indices.len() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::Command;

    fn frame(h: u32) -> Vec<Command> {
        let n = render_shadows_encode(h, 320, 200);
        assert!(n > 0);
        // SAFETY: the view is alive and its buffer holds `n` words until the
        // next encode on this thread.
        let words =
            unsafe { core::slice::from_raw_parts(render_shadows_commands_ptr(h), n as usize) };
        CommandBuffer::decode(words).unwrap_or_default()
    }

    fn readouts(h: u32) -> [f64; SH_READOUT_COUNT] {
        assert_eq!(render_shadows_readouts(h), SH_READOUT_COUNT as i32);
        let mut r = [0.0; SH_READOUT_COUNT];
        // SAFETY: the readouts buffer of a live view is SH_READOUT_COUNT long.
        r.copy_from_slice(unsafe {
            core::slice::from_raw_parts(render_shadows_readouts_ptr(h), SH_READOUT_COUNT)
        });
        r
    }

    /// The page's whole life through the exports: make the bulb room, draw
    /// a frame (its bulb's cube map is drawn face by face before the
    /// picture), orbit and zoom, free it, and find the handle gone after.
    #[test]
    fn a_view_draws_its_shadows_and_frees() {
        let h = render_shadows_new(0, 2);
        assert!(h > 0);
        let h = h as u32;
        let faces = frame(h)
            .iter()
            .filter(|c| matches!(c, Command::BindCubeFace { .. }))
            .count();
        assert_eq!(faces, 6);
        assert_eq!(render_shadows_orbit(h, 10.0, 5.0), OK);
        assert_eq!(render_shadows_zoom(h, 0.9), OK);
        assert_eq!(render_shadows_free(h), OK);
        assert_eq!(render_shadows_free(h), ERR_HANDLE);
        assert_eq!(render_shadows_encode(h, 320, 200), ERR_HANDLE);
    }

    /// Handles and indices from the page are checked: there is no room 3,
    /// no view 0, and asking for a mesh past the end is an error, never a
    /// read of memory that is not a mesh.
    #[test]
    fn bad_rooms_handles_and_meshes_are_refused() {
        assert_eq!(render_shadows_new(3, 0), ERR_INDEX);
        assert_eq!(render_shadows_readouts(0), ERR_HANDLE);
        let h = render_shadows_new(1, 0) as u32;
        let meshes = render_shadows_mesh_count(h);
        assert!(meshes > 0);
        assert!(render_shadows_mesh_vertices_len(h, 0) > 0);
        assert!(render_shadows_mesh_indices_len(h, 0) > 0);
        assert!(!render_shadows_mesh_vertices_ptr(h, 0).is_null());
        assert!(!render_shadows_mesh_indices_ptr(h, 0).is_null());
        assert_eq!(render_shadows_mesh_indices_len(h, meshes as u32), ERR_INDEX);
        assert_eq!(render_shadows_free(h), OK);
    }

    /// The window room reports the sun's size in degrees (the smallest
    /// step is the real sun, about 0.27°) and no seat penumbra, since there
    /// is no chair under a bulb to measure.
    #[test]
    fn window_readouts_give_the_sun_in_degrees() {
        let h = render_shadows_new(1, 0) as u32;
        let r = readouts(h);
        assert_eq!(r[0], 1.0);
        assert!((r[1] - 0.266).abs() < 1e-3, "{r:?}");
        assert_eq!(r[2], 0.0);
        assert_eq!(render_shadows_free(h), OK);
    }

    /// Under the bulb, a bigger bulb casts a wider penumbra: each size step
    /// widens the seat's soft edge, as similar triangles say it must. The
    /// seat sits 1.6 − 0.47 = 1.13 m below the bulb.
    #[test]
    fn bigger_bulbs_widen_the_seat_penumbra() {
        let widths: Vec<f64> = (0..SIZES.len())
            .map(|s| ShadowsView::new(Room::Bulb, s).readouts()[2])
            .collect();
        assert!(widths.windows(2).all(|w| w[0] < w[1]), "{widths:?}");
        let drop = ShadowsView::new(Room::Bulb, 0).readouts()[3];
        assert!((drop - 1.13).abs() < 1e-12);
    }

    /// A size past the last step is clamped to the largest light rather
    /// than reading past the end of the table.
    #[test]
    fn sizes_past_the_end_are_clamped() {
        assert_eq!(ShadowsView::new(Room::Lattice, 99).size, SIZES.len() - 1);
    }
}
