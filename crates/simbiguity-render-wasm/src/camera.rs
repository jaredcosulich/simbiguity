//! The camera demo's browser bridge: a dark room with one bulb and a
//! window, seen through a camera with an aperture, a shutter and an ISO
//! setting, rendered in high dynamic range with a filmic tone curve and
//! bloom. The scene itself is built in [`crate::camera_scene`].
//!
//! Exports (`render_camera_*`) follow the same rules as the other views: plain
//! numbers in, status codes out, bulk data through linear memory.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_render::tonemap::{ev100, exposure};
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, Mesh, OrbitCamera, Scene};

use crate::camera_scene::{
    bulb_nits, camera_scene, BULB_LUMENS, BULB_RADIUS, NIGHT_NITS, PLASTER, SKY_NITS,
};
use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};

/// Values `render_camera_readouts` reports, in order.
pub const CAM_READOUT_COUNT: usize = 7;

/// The camera's three dials.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dials {
    /// f-number `N`: f/2 is wide open, f/16 a pinhole by comparison.
    pub aperture: f64,
    /// Shutter time, seconds.
    pub shutter: f64,
    /// Sensor sensitivity, ISO.
    pub iso: f64,
}

impl Dials {
    /// The exposure value these dials make, EV₁₀₀.
    pub fn ev100(&self) -> f64 {
        ev100(self.aperture, self.shutter, self.iso)
    }
}

/// One camera-demo scene and its frame buffers.
#[derive(Debug, Clone)]
pub struct CameraView {
    /// The scene.
    pub scene: Scene,
    /// Where the camera stands.
    pub camera: OrbitCamera,
    /// Its dials.
    pub dials: Dials,
    /// Whether daylight comes in through the window.
    pub daylight: bool,
    buf: FrameBuf,
    out: CommandBuffer,
}

impl CameraView {
    /// The room with the camera's dials set to `dials`, daylight in the
    /// window or not, and the bloom on or off.
    pub fn new(dials: Dials, daylight: bool, bloom: bool) -> CameraView {
        CameraView {
            scene: camera_scene(dials.ev100(), daylight, bloom),
            camera: OrbitCamera {
                target: Vec3::new(-0.7, 1.0, -0.8),
                yaw: 38f64.to_radians(),
                pitch: 8f64.to_radians(),
                distance: 3.6,
                min_distance: 1.5,
                max_distance: 6.0,
                min_pitch: -0.3,
                max_pitch: 1.2,
                ..OrbitCamera::default()
            },
            dials,
            daylight,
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

    /// The numbers the page shows: `[EV₁₀₀, the exposure multiplier, the
    /// bulb's luminance, what it exposes to, the window's luminance, what
    /// it exposes to, what the plaster wall under the bulb exposes to]`.
    /// An exposed value of 1 is "white" before the tone curve; far above 1
    /// is blown out, far below 0.01 is lost in black.
    pub fn readouts(&self) -> [f64; CAM_READOUT_COUNT] {
        let ev = self.scene.ev100;
        let k = exposure(ev);
        let bulb = bulb_nits(BULB_LUMENS, BULB_RADIUS);
        let window = if self.daylight { SKY_NITS } else { NIGHT_NITS };
        [
            ev,
            k,
            bulb,
            bulb * k,
            window,
            window * k,
            self.plaster_nits() * k,
        ]
    }

    /// The luminance of the plaster back wall at the cabinet's height
    /// straight behind the bulb: reflectance × illuminance / π (a matte
    /// surface), counting the bulb and the room's bounced light.
    fn plaster_nits(&self) -> f64 {
        let at = Vec3::new(0.3, 1.0, -1.96);
        let lux: f64 = self
            .scene
            .lights
            .iter()
            .map(|l| simbiguity_render::brdf::illuminance(l, at, Vec3::Z))
            .sum::<f64>()
            + self.scene.ambient_lux;
        let rho = f64::from(PLASTER[1]);
        rho * lux / core::f64::consts::PI
    }
}

type Slot = (CameraView, [f64; CAM_READOUT_COUNT]);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

fn with(h: u32, f: impl FnOnce(&mut CameraView, &mut [f64; CAM_READOUT_COUNT]) -> i32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, r)) => f(v, r),
            None => fail(ERR_HANDLE, std::format!("no camera view with handle {h}")),
        }
    })
}

/// A new camera view: aperture f-number, shutter seconds, ISO, daylight
/// (`0`/`1`), bloom (`0`/`1`). Returns its handle (never `0`).
#[no_mangle]
pub extern "C" fn render_camera_new(
    aperture: f64,
    shutter: f64,
    iso: f64,
    daylight: u32,
    bloom: u32,
) -> u32 {
    let dials = Dials {
        aperture,
        shutter,
        iso,
    };
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        t.push(Some((
            CameraView::new(dials, daylight != 0, bloom != 0),
            [0.0; CAM_READOUT_COUNT],
        )));
        t.len() as u32
    })
}

/// Frees view `h`.
#[no_mangle]
pub extern "C" fn render_camera_free(h: u32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => fail(ERR_HANDLE, std::format!("no camera view with handle {h}")),
        }
    })
}

/// Encodes a frame; returns its word count (words at `render_camera_commands_ptr`).
#[no_mangle]
pub extern "C" fn render_camera_encode(h: u32, width: u32, height: u32) -> i32 {
    with(h, |v, _| v.encode(width, height).len() as i32)
}

/// Where the last encoded frame's words start.
#[no_mangle]
pub extern "C" fn render_camera_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with(h, |v, _| {
        ptr = v.out.words().as_ptr();
        OK
    });
    ptr
}

/// Orbits the camera by degrees.
#[no_mangle]
pub extern "C" fn render_camera_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with(h, |v, _| {
        v.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Zooms the camera by `factor` (below 1 moves closer).
#[no_mangle]
pub extern "C" fn render_camera_zoom(h: u32, factor: f64) -> i32 {
    with(h, |v, _| {
        v.camera.zoom(factor);
        OK
    })
}

/// Fills the readouts buffer; returns its length.
#[no_mangle]
pub extern "C" fn render_camera_readouts(h: u32) -> i32 {
    with(h, |v, r| {
        *r = v.readouts();
        CAM_READOUT_COUNT as i32
    })
}

/// Where the readouts buffer starts.
#[no_mangle]
pub extern "C" fn render_camera_readouts_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with(h, |_, r| {
        ptr = r.as_ptr();
        OK
    });
    ptr
}

fn with_mesh(h: u32, i: u32, f: impl FnOnce(&Mesh) -> i32) -> i32 {
    with(h, |v, _| match v.scene.meshes.get(i as usize) {
        Some(m) => f(m),
        None => fail(ERR_INDEX, std::format!("no mesh {i}")),
    })
}

/// How many meshes the scene has.
#[no_mangle]
pub extern "C" fn render_camera_mesh_count(h: u32) -> i32 {
    with(h, |v, _| v.scene.meshes.len() as i32)
}

/// Where mesh `i`'s vertex floats start.
#[no_mangle]
pub extern "C" fn render_camera_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.vertices.as_ptr();
        OK
    });
    ptr
}

/// How many vertex floats mesh `i` has.
#[no_mangle]
pub extern "C" fn render_camera_mesh_vertices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.vertices.len() as i32)
}

/// Where mesh `i`'s indices start.
#[no_mangle]
pub extern "C" fn render_camera_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_mesh(h, i, |m| {
        ptr = m.indices.as_ptr();
        OK
    });
    ptr
}

/// How many indices mesh `i` has.
#[no_mangle]
pub extern "C" fn render_camera_mesh_indices_len(h: u32, i: u32) -> i32 {
    with_mesh(h, i, |m| m.indices.len() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::ERR_INDEX;
    use simbiguity_render::{Command, Program};

    const ROOM: Dials = Dials {
        aperture: 2.0,
        shutter: 1.0 / 30.0,
        iso: 800.0,
    };
    const WINDOW: Dials = Dials {
        aperture: 8.0,
        shutter: 1.0 / 250.0,
        iso: 100.0,
    };

    /// "Sunny 16": f/16 at 1/100 s and ISO 100 is EV₁₀₀ = log₂(16²·100)
    /// = log₂ 25 600 ≈ 14.64. The dials hand their three numbers to the
    /// engine's `ev100` unchanged.
    #[test]
    fn dials_make_sunny_sixteen() {
        let d = Dials {
            aperture: 16.0,
            shutter: 0.01,
            iso: 100.0,
        };
        assert!((d.ev100() - 14.644).abs() < 1e-3, "{}", d.ev100());
    }

    /// The page's two presets differ by log₂((8²/2²)·(250/30)·(800/100)) =
    /// 4 + 3.06 + 3 ≈ 10 stops: the window preset keeps about 1/1 000 of
    /// the light the room preset does.
    #[test]
    fn the_two_presets_are_about_ten_stops_apart() {
        let stops = WINDOW.ev100() - ROOM.ev100();
        assert!((stops - 10.059).abs() < 1e-3, "{stops}");
    }

    /// The honest camera: by day, exposed for the room, the window's sky
    /// is far above white (blown out) while the plaster wall sits in range;
    /// exposed for the window, the sky is in range and the wall falls far
    /// below it. No one exposure keeps both.
    #[test]
    fn no_single_exposure_holds_the_window_and_the_room() {
        let room = CameraView::new(ROOM, true, true).readouts();
        let window = CameraView::new(WINDOW, true, true).readouts();
        assert!(room[5] > 4.0, "window exposed for the room: {}", room[5]);
        assert!(room[6] > 0.005 && room[6] < 4.0, "wall: {}", room[6]);
        assert!(window[5] < 4.0, "window exposed for itself: {}", window[5]);
        assert!(
            window[6] < 0.005,
            "wall exposed for the window: {}",
            window[6]
        );
    }

    /// The readouts are `[EV, k, bulb nits, bulb·k, window nits, window·k,
    /// wall·k]`: each "value" is its luminance times the same exposure k.
    #[test]
    fn readouts_are_luminance_times_exposure() {
        let r = CameraView::new(ROOM, false, true).readouts();
        assert_eq!(r[0], ROOM.ev100());
        assert_eq!(r[1], exposure(r[0]));
        assert_eq!(r[3], r[2] * r[1]);
        assert_eq!(r[4], NIGHT_NITS);
        assert_eq!(r[5], r[4] * r[1]);
    }

    /// A camera frame is drawn in HDR: it decodes cleanly and ends with the
    /// tone-map pass to the screen.
    #[test]
    fn a_camera_frame_ends_with_the_tone_map() {
        let mut v = CameraView::new(ROOM, false, true);
        let cmds = CommandBuffer::decode(v.encode(320, 200)).unwrap();
        let last = cmds
            .iter()
            .rev()
            .find(|c| matches!(c, Command::FullscreenPass(_)));
        assert_eq!(last, Some(&Command::FullscreenPass(Program::Tonemap)));
    }

    /// The exports round trip through a handle: a new view's readouts fill
    /// seven numbers, its meshes are all reachable and one past the end is
    /// an index error, and once freed the handle is refused.
    #[test]
    fn exports_work_through_a_handle() {
        let h = render_camera_new(2.0, 1.0 / 30.0, 800.0, 1, 1);
        assert_ne!(h, 0);
        assert_eq!(render_camera_readouts(h), CAM_READOUT_COUNT as i32);
        let n = render_camera_mesh_count(h);
        assert!(n > 0);
        assert!(render_camera_mesh_vertices_len(h, 0) > 0);
        assert_eq!(render_camera_mesh_indices_len(h, n as u32), ERR_INDEX);
        assert!(render_camera_encode(h, 64, 40) > 2);
        assert_eq!(render_camera_orbit(h, 10.0, 5.0), OK);
        assert_eq!(render_camera_zoom(h, 0.9), OK);
        assert_eq!(render_camera_free(h), OK);
        assert_eq!(render_camera_free(h), ERR_HANDLE);
        assert_eq!(render_camera_encode(h, 64, 40), ERR_HANDLE);
        assert_eq!(render_camera_readouts(0), ERR_HANDLE);
    }

    /// The page reads a frame straight out of WebAssembly memory: it asks
    /// `render_camera_encode` how many words were written, then reads that
    /// many from `render_camera_commands_ptr`. Those words must be exactly
    /// the frame a native view with the same dials encodes (rendering is
    /// deterministic), and they must decode back into commands. A freed
    /// handle has no buffer, so it gives the null pointer.
    #[test]
    fn commands_ptr_points_at_the_encoded_frame() {
        let h = render_camera_new(ROOM.aperture, ROOM.shutter, ROOM.iso, 0, 1);
        let n = render_camera_encode(h, 64, 40);
        assert!(n > 2);
        // SAFETY: the view is alive and its buffer holds `n` words until the
        // next encode on this thread.
        let words =
            unsafe { core::slice::from_raw_parts(render_camera_commands_ptr(h), n as usize) };
        let mut native = CameraView::new(ROOM, false, true);
        assert_eq!(words, native.encode(64, 40));
        assert!(CommandBuffer::decode(words).is_ok());
        assert_eq!(render_camera_free(h), OK);
        assert!(render_camera_commands_ptr(h).is_null());
    }

    /// `render_camera_readouts` fills a buffer of seven numbers and
    /// `render_camera_readouts_ptr` says where it is. Read through the
    /// pointer, they are the same seven numbers a native view computes:
    /// the first is EV₁₀₀ = log₂(N²/t) − log₂(ISO/100) = log₂(4·30) − 3
    /// ≈ 3.91 for f/2, 1/30 s, ISO 800, and the second
    /// is the exposure multiplier for that EV. An unknown handle gives the
    /// null pointer.
    #[test]
    fn readouts_ptr_reads_back_the_readouts() {
        let h = render_camera_new(ROOM.aperture, ROOM.shutter, ROOM.iso, 1, 1);
        assert_eq!(render_camera_readouts(h), CAM_READOUT_COUNT as i32);
        // SAFETY: a live view's readouts buffer is CAM_READOUT_COUNT long.
        let r = unsafe {
            core::slice::from_raw_parts(render_camera_readouts_ptr(h), CAM_READOUT_COUNT)
        };
        assert_eq!(r, CameraView::new(ROOM, true, true).readouts());
        assert!((r[0] - 3.907).abs() < 0.01, "EV {}", r[0]);
        assert_eq!(r[1], exposure(r[0]));
        assert_eq!(render_camera_free(h), OK);
        assert!(render_camera_readouts_ptr(h).is_null());
    }

    /// Every mesh's vertex and index buffers can be read through their
    /// pointers: the floats are the mesh's own vertices (six per vertex,
    /// position then normal), the indices come in whole triangles, and
    /// every index names a vertex that exists, so the GPU never reads past
    /// the end of the buffer. A mesh index past the end, or a freed handle,
    /// gives the null pointer instead of a dangling address.
    #[test]
    fn mesh_ptrs_read_back_each_mesh() {
        let h = render_camera_new(ROOM.aperture, ROOM.shutter, ROOM.iso, 1, 1);
        let native = CameraView::new(ROOM, true, true);
        let n = render_camera_mesh_count(h);
        assert_eq!(n as usize, native.scene.meshes.len());
        for i in 0..n as u32 {
            let m = &native.scene.meshes[i as usize];
            let vlen = render_camera_mesh_vertices_len(h, i) as usize;
            let ilen = render_camera_mesh_indices_len(h, i) as usize;
            // SAFETY: the view is alive and mesh `i` holds `vlen` floats and
            // `ilen` indices.
            let (verts, idx) = unsafe {
                (
                    core::slice::from_raw_parts(render_camera_mesh_vertices_ptr(h, i), vlen),
                    core::slice::from_raw_parts(render_camera_mesh_indices_ptr(h, i), ilen),
                )
            };
            assert_eq!(verts, m.vertices.as_slice());
            assert_eq!(idx, m.indices.as_slice());
            assert_eq!(vlen % simbiguity_render::mesh::VERTEX_STRIDE, 0);
            assert_eq!(ilen % 3, 0);
            let vertex_count = vlen / simbiguity_render::mesh::VERTEX_STRIDE;
            assert!(idx.iter().all(|&k| (k as usize) < vertex_count));
        }
        assert!(render_camera_mesh_vertices_ptr(h, n as u32).is_null());
        assert!(render_camera_mesh_indices_ptr(h, n as u32).is_null());
        assert_eq!(render_camera_free(h), OK);
        assert!(render_camera_mesh_vertices_ptr(h, 0).is_null());
        assert!(render_camera_mesh_indices_ptr(h, 0).is_null());
    }
}
