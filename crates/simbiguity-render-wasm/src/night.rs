//! The "night vision" demo's browser bridge: the moonlit room
//! ([`crate::night_scene`]) seen through a human eye, with the vision
//! stage switchable off to compare with a camera, and the eye's adaptation
//! stepped on a fixed clock.
//!
//! Exports (`render_night_*`) follow the same rules as the other views:
//! plain numbers in, status codes out, bulk data through linear memory.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_render::vision::{
    acuity_cycles_per_degree, mesopic, photopic_luminance, saturation, scotopic_luminance,
};
use simbiguity_render::{encode_frame, CommandBuffer, Eye, FrameBuf, OrbitCamera, Scene};

use crate::night_scene::{
    average_luminance, night_scene, NightMode, CHART, HALL_NITS, LAMP_AT, LAMP_LUMENS, LUX_MAX,
    LUX_MIN, MOONLIGHT_LUX, RED_PATCH,
};
use crate::status::OK;

/// Values `render_night_readouts` reports, in order.
pub const NIGHT_READOUT_COUNT: usize = 8;

/// The eye's fixed step, seconds: it always adapts in steps of this size,
/// whatever the frame rate, so a walk into the dark replays exactly.
pub const STEP: f64 = 1.0 / 60.0;

/// Where the red patch sits on the chart, metres (row 3, column 3).
pub const RED_PATCH_AT: Vec3 = Vec3::new(-0.09, 1.26, -1.935);

/// The room seen one way, and its frame buffers.
#[derive(Debug, Clone)]
pub struct NightView {
    /// The scene.
    pub scene: Scene,
    /// Where the camera stands.
    pub camera: OrbitCamera,
    /// Which view.
    pub mode: NightMode,
    /// Moonlight (or the dimmer's light), lux.
    pub lux: f64,
    /// Whether the lamp is on.
    pub lamp: bool,
    /// Whether the eye's night vision is applied (off: a camera).
    pub vision: bool,
    /// The viewer's eye.
    pub eye: Eye,
    /// Fixed steps taken.
    steps: u64,
    /// Wall-clock time not yet stepped, seconds.
    pending: f64,
    buf: FrameBuf,
    out: CommandBuffer,
}

impl NightView {
    /// The room in `mode`, with `lux` of light on the chart (the chart
    /// mode's dimmer; the others use moonlight), the lamp on or off (lamp
    /// mode only) and the eye's night vision on or off.
    pub fn new(mode: NightMode, lux: f64, lamp: bool, vision: bool) -> NightView {
        let lux = match mode {
            NightMode::Chart if lux.is_finite() => lux.clamp(LUX_MIN, LUX_MAX),
            _ => MOONLIGHT_LUX,
        };
        let lamp = mode == NightMode::Lamp && lamp;
        let eye = match mode {
            NightMode::Hall => Eye::adapted_to(HALL_NITS),
            _ => Eye::adapted_to(average_luminance(lux, lamp)),
        };
        NightView {
            scene: night_scene(lux, lamp, vision, eye.ev100()),
            camera: OrbitCamera {
                target: Vec3::new(0.0, 1.1, -1.2),
                yaw: 0.0,
                pitch: 0.08,
                distance: 3.4,
                min_distance: 1.0,
                max_distance: 3.6,
                ..OrbitCamera::default()
            },
            mode,
            lux,
            lamp,
            vision,
            eye,
            steps: 0,
            pending: 0.0,
            buf: FrameBuf::with_shadow_cache(),
            out: CommandBuffer::new(),
        }
    }

    /// Simulated seconds so far.
    pub fn seconds(&self) -> f64 {
        self.steps as f64 * STEP
    }

    /// Advances the eye by `seconds` of wall-clock time, in fixed
    /// [`STEP`]s; a remainder waits for the next call. A long pause (a
    /// hidden tab) is capped at one second unless `catch_up` (used to jump
    /// to a held time).
    pub fn advance(&mut self, seconds: f64, catch_up: bool) {
        if !(seconds.is_finite() && seconds > 0.0) {
            return;
        }
        self.pending += if catch_up {
            seconds.min(3600.0)
        } else {
            seconds.min(1.0)
        };
        let target = average_luminance(self.lux, self.lamp);
        // Count whole steps once (with a hair of slack for rounding), so
        // holding at 150 s takes exactly 9000 steps rather than losing one
        // to repeated subtraction.
        let n = ((self.pending + 1e-9) / STEP).floor();
        for _ in 0..n as u64 {
            self.eye.step(target, STEP);
        }
        self.steps += n as u64;
        self.pending = (self.pending - n * STEP).max(0.0);
        self.scene.ev100 = self.eye.ev100();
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

    /// Illuminance on the chart's red patch, lux: the moonlight plus, with
    /// the lamp on, the lamp's inverse-square share.
    pub fn red_patch_lux(&self) -> f64 {
        let mut e = self.lux;
        if self.lamp {
            let d = LAMP_AT - RED_PATCH_AT;
            let d2 = d.dot(d);
            let cos = (d.z / d2.sqrt()).max(0.0);
            e += LAMP_LUMENS / (4.0 * core::f64::consts::PI) * cos / d2;
        }
        e
    }

    /// The numbers the page shows: `[mode, light on the chart (lux), the
    /// eye's adaptation luminance (cd/m²), the cones' share of vision at
    /// it (m), how much of the red patch's colour survives (0..1), the
    /// finest detail the eye resolves (cycles/degree), simulated seconds,
    /// night vision on (1/0)]`.
    pub fn readouts(&self) -> [f64; NIGHT_READOUT_COUNT] {
        let la = self.eye.adaptation_luminance();
        let e = self.red_patch_lux();
        let red = CHART[RED_PATCH].map(|c| f64::from(c) * e / core::f64::consts::PI);
        [
            self.mode as u32 as f64,
            self.lux,
            la,
            mesopic(
                la,
                la * scotopic_luminance([1.0; 3]) / photopic_luminance([1.0; 3]),
            )
            .m,
            saturation(red),
            acuity_cycles_per_degree(la),
            self.seconds(),
            if self.vision { 1.0 } else { 0.0 },
        ]
    }
}

type Slot = (NightView, [f64; NIGHT_READOUT_COUNT]);

thread_local! {
    static VIEWS: RefCell<Vec<Option<Slot>>> = const { RefCell::new(Vec::new()) };
}

#[inline(never)]
fn with_fn(h: u32, f: fn(&mut NightView, &mut [f64; NIGHT_READOUT_COUNT]) -> i32) -> i32 {
    with_dyn(h, &mut |v, r| f(v, r))
}

#[inline(never)]
fn with_ptr_fn(
    h: u32,
    f: fn(&mut NightView, &mut [f64; NIGHT_READOUT_COUNT]) -> *const (),
) -> *const () {
    let mut ptr = core::ptr::null();
    with_dyn(h, &mut |v, r| {
        ptr = f(v, r);
        OK
    });
    ptr
}

#[inline(never)]
fn with_dyn(
    h: u32,
    f: &mut dyn FnMut(&mut NightView, &mut [f64; NIGHT_READOUT_COUNT]) -> i32,
) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize)
            .checked_sub(1)
            .and_then(|i| t.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some((v, r)) => f(v, r),
            None => crate::status::fail_handle("night", h),
        }
    })
}

/// Creates a view: `mode` 0 chart, 1 lamp, 2 hall; `lux` the chart's
/// light; `lamp` and `vision` 1 for on. Returns its handle (≥ 1), or
/// `ERR_INDEX` for an unknown mode.
#[no_mangle]
pub extern "C" fn render_night_new(mode: u32, lux: f64, lamp: u32, vision: u32) -> i32 {
    let Some(mode) = NightMode::from_index(mode) else {
        return crate::status::fail_index("night mode", mode);
    };
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        t.push(Some((
            NightView::new(mode, lux, lamp != 0, vision != 0),
            [0.0; NIGHT_READOUT_COUNT],
        )));
        t.len() as i32
    })
}

/// Frees view `h`.
#[no_mangle]
pub extern "C" fn render_night_free(h: u32) -> i32 {
    VIEWS.with(|t| {
        let mut t = t.borrow_mut();
        match (h as usize).checked_sub(1).and_then(|i| t.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => crate::status::fail_handle("night", h),
        }
    })
}

/// Advances view `h`'s eye by `seconds` (fixed steps); `catch_up` 1 to
/// jump straight to a held time.
#[no_mangle]
pub extern "C" fn render_night_advance(h: u32, seconds: f64, catch_up: u32) -> i32 {
    with_dyn(h, &mut |v, _| {
        v.advance(seconds, catch_up != 0);
        OK
    })
}

/// Encodes view `h` at `width × height`; returns the word count.
#[no_mangle]
pub extern "C" fn render_night_encode(h: u32, width: u32, height: u32) -> i32 {
    with_dyn(h, &mut |v, _| v.encode(width, height).len() as i32)
}

/// Where view `h`'s last frame's words start.
#[no_mangle]
pub extern "C" fn render_night_commands_ptr(h: u32) -> *const u32 {
    with_ptr_fn(h, |v, _| v.out.words().as_ptr().cast()).cast()
}

/// Orbits view `h`'s camera by degrees.
#[no_mangle]
pub extern "C" fn render_night_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    with_dyn(h, &mut |v, _| {
        v.camera
            .orbit(d_yaw_deg.to_radians(), d_pitch_deg.to_radians());
        OK
    })
}

/// Zooms view `h`'s camera by `factor`.
#[no_mangle]
pub extern "C" fn render_night_zoom(h: u32, factor: f64) -> i32 {
    with_dyn(h, &mut |v, _| {
        v.camera.zoom(factor);
        OK
    })
}

/// Fills view `h`'s readouts ([`NightView::readouts`]); returns how many.
#[no_mangle]
pub extern "C" fn render_night_readouts(h: u32) -> i32 {
    with_fn(h, |v, r| {
        *r = v.readouts();
        NIGHT_READOUT_COUNT as i32
    })
}

/// Where view `h`'s readouts are.
#[no_mangle]
pub extern "C" fn render_night_readouts_ptr(h: u32) -> *const f64 {
    with_ptr_fn(h, |_, r| r.as_ptr().cast()).cast()
}

#[inline(never)]
fn night_mesh_stat(h: u32, i: u32, kind: u32) -> i32 {
    with_dyn(h, &mut |v, _| {
        crate::status::scene_mesh_stat(&v.scene, i, kind)
    })
}

#[inline(never)]
fn night_mesh_ptr(h: u32, i: u32, kind: u32) -> *const () {
    let mut ptr = core::ptr::null();
    with_dyn(h, &mut |v, _| {
        ptr = crate::status::scene_mesh_ptr(&v.scene, i, kind);
        OK
    });
    ptr
}

/// How many meshes view `h`'s scene has.
#[no_mangle]
pub extern "C" fn render_night_mesh_count(h: u32) -> i32 {
    with_fn(h, |v, _| v.scene.meshes.len() as i32)
}

/// Where mesh `i`'s vertex floats start.
#[no_mangle]
pub extern "C" fn render_night_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    night_mesh_ptr(h, i, 0).cast()
}

/// How many vertex floats mesh `i` has.
#[no_mangle]
pub extern "C" fn render_night_mesh_vertices_len(h: u32, i: u32) -> i32 {
    night_mesh_stat(h, i, 0)
}

/// Where mesh `i`'s indices start.
#[no_mangle]
pub extern "C" fn render_night_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    night_mesh_ptr(h, i, 2).cast()
}

/// How many indices mesh `i` has.
#[no_mangle]
pub extern "C" fn render_night_mesh_indices_len(h: u32, i: u32) -> i32 {
    night_mesh_stat(h, i, 2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::{ERR_HANDLE, ERR_INDEX};
    use simbiguity_render::{Command, Uniform};

    fn frame(h: u32) -> Vec<Command> {
        let n = render_night_encode(h, 320, 200);
        assert!(n > 0);
        // SAFETY: the view is alive and its buffer holds `n` words until the
        // next encode on this thread.
        let words =
            unsafe { core::slice::from_raw_parts(render_night_commands_ptr(h), n as usize) };
        CommandBuffer::decode(words).unwrap_or_default()
    }

    fn vision_uniform(commands: &[Command]) -> Option<[f32; 4]> {
        commands.iter().find_map(|c| match c {
            Command::SetUniformVec4(Uniform::Vision, v) => Some(*v),
            _ => None,
        })
    }

    fn readouts(h: u32) -> [f64; NIGHT_READOUT_COUNT] {
        assert_eq!(render_night_readouts(h), NIGHT_READOUT_COUNT as i32);
        let mut r = [0.0; NIGHT_READOUT_COUNT];
        // SAFETY: the readouts buffer of a live view is NIGHT_READOUT_COUNT long.
        r.copy_from_slice(unsafe {
            core::slice::from_raw_parts(render_night_readouts_ptr(h), NIGHT_READOUT_COUNT)
        });
        r
    }

    /// The page's whole life through the exports: make the room, draw a
    /// frame with the vision stage switched on, read the readouts through
    /// linear memory, orbit and zoom, free it, and find the handle gone
    /// after.
    #[test]
    fn a_view_draws_with_vision_and_frees() {
        let h = render_night_new(0, 0.5, 0, 1);
        assert!(h > 0);
        let h = h as u32;
        let seen = vision_uniform(&frame(h));
        assert!(seen.is_some_and(|v| v[0] > 0.0), "{seen:?}");
        let r = readouts(h);
        assert_eq!([r[0], r[1], r[7]], [0.0, 0.5, 1.0]);
        assert_eq!(render_night_orbit(h, 10.0, 5.0), OK);
        assert_eq!(render_night_zoom(h, 0.9), OK);
        assert_eq!(render_night_free(h), OK);
        assert_eq!(render_night_encode(h, 320, 200), ERR_HANDLE);
        assert_eq!(render_night_free(h), ERR_HANDLE);
    }

    /// Seen by a camera, the tone-map pass still sends the vision uniform,
    /// but as zeros, so the shader leaves colours alone.
    #[test]
    fn a_camera_view_sends_a_zero_vision_uniform() {
        let h = render_night_new(0, 0.5, 0, 0) as u32;
        assert_eq!(vision_uniform(&frame(h)), Some([0.0; 4]));
        render_night_free(h);
    }

    /// An unknown mode is refused, and an unknown handle reports an error
    /// rather than reading another view's memory.
    #[test]
    fn bad_modes_and_handles_are_refused() {
        assert_eq!(render_night_new(7, 0.5, 0, 1), ERR_INDEX);
        assert_eq!(render_night_advance(0, 1.0, 0), ERR_HANDLE);
        assert!(render_night_readouts_ptr(9999).is_null());
        let h = render_night_new(0, 0.5, 0, 1) as u32;
        assert!(render_night_mesh_count(h) > 0);
        assert_eq!(render_night_mesh_vertices_len(h, 999), ERR_INDEX);
        assert!(render_night_mesh_indices_len(h, 0) > 0);
        render_night_free(h);
    }

    /// The dimmer only works in chart mode and is clamped to its range; the
    /// other modes are always moonlit, and the lamp only exists in lamp mode.
    #[test]
    fn modes_choose_their_light() {
        assert_eq!(
            NightView::new(NightMode::Chart, 1e6, false, true).lux,
            LUX_MAX
        );
        assert_eq!(
            NightView::new(NightMode::Chart, f64::NAN, false, true).lux,
            MOONLIGHT_LUX
        );
        assert_eq!(
            NightView::new(NightMode::Hall, 300.0, true, true).lux,
            MOONLIGHT_LUX
        );
        assert!(!NightView::new(NightMode::Hall, 0.1, true, true).lamp);
        assert!(NightView::new(NightMode::Lamp, 0.1, true, true).lamp);
    }

    /// The readouts in daylight: the dimmer at 500 lux, cones only (m = 1),
    /// the red patch in full colour, sharp eyesight, no time passed, vision
    /// on.
    #[test]
    fn readouts_in_daylight() {
        let r = NightView::new(NightMode::Chart, LUX_MAX, false, true).readouts();
        assert_eq!(r[0], 0.0);
        assert_eq!(r[1], LUX_MAX);
        assert!((r[3] - 1.0).abs() < 1e-9);
        assert!((r[4] - 1.0).abs() < 1e-9);
        assert!(r[5] > 30.0);
        assert_eq!([r[6], r[7]], [0.0, 1.0]);
    }

    /// By starlight (0.01 lux) the red patch has lost its colour and the
    /// eye resolves only coarse detail.
    #[test]
    fn readouts_by_starlight() {
        let r = NightView::new(NightMode::Chart, LUX_MIN, false, true).readouts();
        assert!(r[3] < 0.01, "m = {}", r[3]);
        assert!(r[4] < 0.01, "red = {}", r[4]);
        assert!(r[5] < 10.0, "acuity = {}", r[5]);
    }

    /// The lamp brings colour back where it falls: the red patch beside it
    /// is far better lit with the lamp on, and keeps more of its colour.
    #[test]
    fn the_lamp_brings_red_back() {
        let off = NightView::new(NightMode::Lamp, 0.1, false, true);
        let on = NightView::new(NightMode::Lamp, 0.1, true, true);
        assert!(on.red_patch_lux() > 10.0 * off.red_patch_lux());
        assert!(on.readouts()[4] > off.readouts()[4]);
    }

    /// Holding the walk at 150 s takes exactly 9000 fixed steps, and the
    /// eye has adapted down from the hall toward the dark room.
    #[test]
    fn holding_at_150_seconds_takes_9000_steps() {
        let mut v = NightView::new(NightMode::Hall, 0.1, false, true);
        let start = v.eye.adaptation_luminance();
        v.advance(150.0, true);
        assert_eq!(v.steps, 9000);
        assert!((v.seconds() - 150.0).abs() < 1e-9);
        assert!(v.eye.adaptation_luminance() < start / 10.0);
        assert_eq!(v.scene.ev100, v.eye.ev100());
    }

    /// A hidden tab's long pause is capped at one second (60 steps), so the
    /// eye does not leap ahead when the page comes back; nonsense times are
    /// ignored.
    #[test]
    fn long_pauses_are_capped() {
        let mut v = NightView::new(NightMode::Hall, 0.1, false, true);
        v.advance(30.0, false);
        assert_eq!(v.steps, 60);
        v.advance(f64::NAN, false);
        v.advance(-1.0, false);
        assert_eq!(v.steps, 60);
    }

    /// Frame-rate independence: stepping 1/30 s at a time or 1/120 s at a
    /// time for the same total gives bit-identical eyes.
    #[test]
    fn adaptation_is_frame_rate_independent() {
        let (mut a, mut b) = (
            NightView::new(NightMode::Hall, 0.1, false, true),
            NightView::new(NightMode::Hall, 0.1, false, true),
        );
        for _ in 0..60 {
            a.advance(1.0 / 30.0, false);
        }
        for _ in 0..240 {
            b.advance(1.0 / 120.0, false);
        }
        assert_eq!(a.steps, b.steps);
        assert_eq!(a.eye, b.eye);
    }

    /// The page uploads the room's meshes by reading them straight out of
    /// WASM linear memory. Read through the pointer and length exports,
    /// each mesh must be exactly the mesh the view holds, its floats must
    /// come in whole vertices (six: position and normal), and every index
    /// must name a vertex that exists. A mesh or view that is not there
    /// gives a null pointer instead of an address.
    #[test]
    fn mesh_buffers_read_through_linear_memory_match_the_scene() {
        let h = render_night_new(1, 0.1, 1, 1) as u32;
        let count = render_night_mesh_count(h);
        assert!(count > 0);
        for i in 0..count as u32 {
            let nv = render_night_mesh_vertices_len(h, i) as usize;
            let ni = render_night_mesh_indices_len(h, i) as usize;
            // SAFETY: the view is alive and mesh `i` holds `nv` floats and
            // `ni` indices, as the length exports just reported.
            let (verts, idx) = unsafe {
                (
                    core::slice::from_raw_parts(render_night_mesh_vertices_ptr(h, i), nv),
                    core::slice::from_raw_parts(render_night_mesh_indices_ptr(h, i), ni),
                )
            };
            let stride = simbiguity_render::mesh::VERTEX_STRIDE;
            assert_eq!(nv % stride, 0, "mesh {i}");
            assert_eq!(ni % 3, 0, "mesh {i}");
            assert!(idx.iter().all(|&k| (k as usize) < nv / stride), "mesh {i}");
            with_dyn(h, &mut |v, _| {
                let m = &v.scene.meshes[i as usize];
                assert_eq!(verts, m.vertices.as_slice(), "mesh {i}");
                assert_eq!(idx, m.indices.as_slice(), "mesh {i}");
                OK
            });
        }
        assert!(render_night_mesh_vertices_ptr(h, 999).is_null());
        assert!(render_night_mesh_indices_ptr(h, 999).is_null());
        assert_eq!(render_night_free(h), OK);
        assert!(render_night_mesh_vertices_ptr(h, 0).is_null());
        assert!(render_night_mesh_indices_ptr(h, 0).is_null());
    }
}
