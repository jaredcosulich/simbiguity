//! The camera demo's browser bridge: a dark room with one bulb and a
//! window, seen through a camera with an aperture, a shutter and an ISO
//! setting, rendered in high dynamic range with a filmic tone curve and
//! bloom. The scene itself is built in [`crate::camera_scene`].
//!
//! Exports (`render_camera_*`) follow the same rules as the other views: plain
//! numbers in, status codes out, bulk data through linear memory.

use std::boxed::Box;

use simbiguity_render::{ExposureMode, GradingPreset, OrbitCamera, Scene};

pub use crate::camera_view::{CameraView, Dials, CAM_READOUT_COUNT};
use crate::status::{BridgeSlot, ViewTable, OK};

type Slot = (CameraView, [f64; CAM_READOUT_COUNT]);

impl BridgeSlot for Slot {
    fn scene(&self) -> &Scene {
        &self.0.scene
    }
    fn camera_mut(&mut self) -> Option<&mut OrbitCamera> {
        Some(&mut self.0.camera)
    }
    fn encode_len(&mut self, width: u32, height: u32) -> i32 {
        self.0.encode(width, height).len() as i32
    }
    fn commands_ptr(&self) -> *const u32 {
        self.0.out.words().as_ptr()
    }
    fn fill_readouts(&mut self) -> i32 {
        self.1 = self.0.readouts();
        CAM_READOUT_COUNT as i32
    }
    fn readouts_ptr(&self) -> *const f64 {
        self.1.as_ptr()
    }
    fn as_any_mut(&mut self) -> &mut dyn core::any::Any {
        self
    }
}

thread_local! {
    static VIEWS: ViewTable = const { ViewTable::new("camera") };
}

fn with_view(h: u32, f: &mut dyn FnMut(&mut CameraView) -> i32) -> i32 {
    VIEWS.with(|t| {
        t.with_slot(
            h,
            &mut |slot| match slot.as_any_mut().downcast_mut::<Slot>() {
                Some((v, _)) => f(v),
                None => OK,
            },
        )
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
        t.push(Box::new((
            CameraView::new(dials, daylight != 0, bloom != 0),
            [0.0; CAM_READOUT_COUNT],
        )))
    }) as u32
}

/// Frees view `h`.
#[no_mangle]
pub extern "C" fn render_camera_free(h: u32) -> i32 {
    VIEWS.with(|t| t.free(h))
}

/// Encodes a frame; returns its word count (words at `render_camera_commands_ptr`).
#[no_mangle]
pub extern "C" fn render_camera_encode(h: u32, width: u32, height: u32) -> i32 {
    VIEWS.with(|t| t.encode(h, width, height))
}

/// Where the last encoded frame's words start.
#[no_mangle]
pub extern "C" fn render_camera_commands_ptr(h: u32) -> *const u32 {
    VIEWS.with(|t| t.commands_ptr(h))
}

/// Orbits the camera by degrees.
#[no_mangle]
pub extern "C" fn render_camera_orbit(h: u32, d_yaw_deg: f64, d_pitch_deg: f64) -> i32 {
    VIEWS.with(|t| t.orbit(h, d_yaw_deg, d_pitch_deg))
}

/// Zooms the camera by `factor` (below 1 moves closer).
#[no_mangle]
pub extern "C" fn render_camera_zoom(h: u32, factor: f64) -> i32 {
    VIEWS.with(|t| t.zoom(h, factor))
}

/// Updates the physical camera's lens dials, focus distance, autofocus toggle
/// (`0`/`1`), and 3D colour-grading LUT preset (`0` neutral, `1` daylight film,
/// `2` overcast).
#[no_mangle]
pub extern "C" fn render_camera_set_lens(
    h: u32,
    aperture: f64,
    shutter: f64,
    iso: f64,
    focus_m: f64,
    autofocus: u32,
    grading: u32,
) -> i32 {
    with_view(h, &mut |v| {
        v.set_lens(
            aperture,
            shutter,
            iso,
            focus_m,
            autofocus != 0,
            GradingPreset::from_u32(grading),
        );
        OK
    })
}

/// Advances the spinning fan and deterministic grain frame index by `dt` seconds.
#[no_mangle]
pub extern "C" fn render_camera_step(h: u32, dt: f64) -> i32 {
    with_view(h, &mut |v| {
        v.step(dt);
        OK
    })
}

/// Returns the camera's current focus distance in metres (or `NaN` on invalid handle).
#[no_mangle]
pub extern "C" fn render_camera_focus_m(h: u32) -> f64 {
    let mut focus = f64::NAN;
    with_view(h, &mut |v| {
        focus = v.focus_m();
        OK
    });
    focus
}

#[inline(never)]
fn set_u32_param(h: u32, val: u32, is_blades: bool) -> i32 {
    with_view(h, &mut |v| {
        if is_blades {
            v.set_blades(val.min(255) as u8);
        } else {
            v.set_mode(ExposureMode::from_u32(val));
        }
        OK
    })
}

/// Sets the camera's exposure mode (`0` = manual, `1` = aperture priority).
#[no_mangle]
pub extern "C" fn render_camera_set_mode(h: u32, mode: u32) -> i32 {
    set_u32_param(h, mode, false)
}

/// Sets the aperture diaphragm blade count (`0` = glare off, `5..=9` = starburst + ghosts).
#[no_mangle]
pub extern "C" fn render_camera_set_blades(h: u32, blades: u32) -> i32 {
    set_u32_param(h, blades, true)
}

/// Writes the metered `[shutter_s, iso]` as two `f64` values to `out_ptr`.
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn render_camera_metered(h: u32, out_ptr: *mut f64) -> i32 {
    if out_ptr.is_null() {
        return crate::status::ERR_INDEX;
    }
    let mut vals = [0.0f64; 2];
    let rc = with_view(h, &mut |v| {
        vals = v.metered();
        OK
    });
    if rc == OK {
        // SAFETY: `h` is live (checked above) and `out_ptr` holds at least two f64s.
        unsafe {
            *out_ptr = vals[0];
            *out_ptr.add(1) = vals[1];
        }
    }
    rc
}

/// Fills the readouts buffer; returns its length.
#[no_mangle]
pub extern "C" fn render_camera_readouts(h: u32) -> i32 {
    VIEWS.with(|t| t.readouts(h))
}

/// Where the readouts buffer starts.
#[no_mangle]
pub extern "C" fn render_camera_readouts_ptr(h: u32) -> *const f64 {
    VIEWS.with(|t| t.readouts_ptr(h))
}

/// How many meshes the scene has.
#[no_mangle]
pub extern "C" fn render_camera_mesh_count(h: u32) -> i32 {
    VIEWS.with(|t| t.mesh_count(h))
}

/// Where mesh `i`'s vertex floats start.
#[no_mangle]
pub extern "C" fn render_camera_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    VIEWS.with(|t| t.mesh_ptr(h, i, 0)).cast()
}

/// How many vertex floats mesh `i` has.
#[no_mangle]
pub extern "C" fn render_camera_mesh_vertices_len(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(h, i, 0))
}

/// Where mesh `i`'s indices start.
#[no_mangle]
pub extern "C" fn render_camera_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    VIEWS.with(|t| t.mesh_ptr(h, i, 2)).cast()
}

/// How many indices mesh `i` has.
#[no_mangle]
pub extern "C" fn render_camera_mesh_indices_len(h: u32, i: u32) -> i32 {
    VIEWS.with(|t| t.mesh_stat(h, i, 2))
}

/// Runs `f` on live camera handle `h`, returning `0` if invalid.
pub(crate) fn fingerprint_with(h: u32, f: fn(&CameraView) -> u64) -> u64 {
    let mut out = 0u64;
    with_view(h, &mut |v| {
        out = f(v);
        OK
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera_scene::NIGHT_NITS;
    use crate::status::{ERR_HANDLE, ERR_INDEX};
    use simbiguity_render::tonemap::exposure;
    use simbiguity_render::{Command, CommandBuffer, PhysicalCamera, Program};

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

    /// Cross-check required by the plan: `simbiguity_render::PhysicalCamera::circle_of_confusion`
    /// agrees to floating-point precision with `simbiguity_optics::lens::{ThinLens, defocus_blur}`
    /// when the sensor sits at the sharp image of `focus_m`.
    #[test]
    fn physical_camera_coc_matches_optics_thin_lens_defocus_blur() {
        use simbiguity_optics::lens::{defocus_blur, ThinLens};

        let cases = [
            (50.0, 2.0, 2.0, 4.0),
            (50.0, 1.8, 1.65, 3.7),
            (35.0, 1.4, 3.1, 1.2),
            (85.0, 2.8, 2.5, 10.0),
            (50.0, 16.0, 2.0, 2.0),
        ];
        for (focal_mm, f_number, focus_m, depth_m) in cases {
            let cam = PhysicalCamera {
                focal_length_mm: focal_mm,
                sensor_mm: 36.0,
                f_number,
                focus_m,
                ..PhysicalCamera::default()
            };
            let render_mm = cam.circle_of_confusion(depth_m);

            let f_m = focal_mm / 1000.0;
            let a_m = f_m / f_number;
            let lens = ThinLens::new(f_m).unwrap();
            let screen_m = lens.image(focus_m).unwrap().distance;
            let obj_img_m = lens.image(depth_m).unwrap().distance;
            let optics_mm = defocus_blur(a_m, obj_img_m, screen_m).unwrap() * 1000.0;

            assert!(
                (render_mm - optics_mm).abs() < 1e-9,
                "case ({focal_mm}mm f/{f_number} focus={focus_m}m depth={depth_m}m): render={render_mm} vs optics={optics_mm}"
            );
        }
    }

    /// `set_lens`, `step`, and `focus_m` (both native and through C-ABI exports)
    /// update aperture/shutter/ISO/grading, rotate the fan blades with distinct
    /// `prev_transform` for velocity, advance the grain frame index, and pull
    /// autofocus onto the crosshair surface.
    #[test]
    fn set_lens_step_and_autofocus_update_camera_rig() {
        let mut v = CameraView::new(ROOM, true, true);
        v.set_lens(
            1.8,
            1.0 / 60.0,
            200.0,
            1.65,
            false,
            GradingPreset::DaylightFilm,
        );
        assert_eq!(v.scene.post.camera.lens.f_number, 1.8);
        assert_eq!(v.scene.post.camera.grading, GradingPreset::DaylightFilm);
        assert!((v.focus_m() - 1.65).abs() < 1e-12);

        let first_blade = v.rig.fan_blades[0].0;
        let before_xform = v.scene.node(first_blade).transform;
        let before_frame = v.scene.post.camera.frame_index;
        v.step(1.0 / 60.0);
        let after_node = v.scene.node(first_blade);
        assert_ne!(after_node.transform, before_xform);
        assert!(after_node.prev_transform.is_some());
        assert_ne!(after_node.prev_transform, Some(after_node.transform));
        assert_eq!(v.scene.post.camera.frame_index, before_frame + 1);

        let snapped = v.pull_autofocus(0.0);
        assert!(snapped.is_finite() && snapped > 0.25, "snap: {snapped}");
        let smoothed = v.pull_autofocus(0.1);
        assert!(
            smoothed.is_finite() && smoothed > 0.25,
            "smooth: {smoothed}"
        );

        // FFI exports round-trip and reject invalid handles.
        let h = render_camera_new(2.0, 1.0 / 30.0, 800.0, 1, 1);
        assert_eq!(
            render_camera_set_lens(h, 16.0, 1.0 / 15.0, 3200.0, 2.4, 1, 2),
            OK
        );
        let af_focus = render_camera_focus_m(h);
        assert!(
            af_focus.is_finite() && af_focus > 0.25,
            "autofocus: {af_focus}"
        );
        assert_eq!(render_camera_step(h, 1.0 / 60.0), OK);
        assert_eq!(render_camera_free(h), OK);
        assert!(render_camera_focus_m(h).is_nan());
    }

    /// Aperture-priority mode meters shutter and ISO to match `scene.ev100`,
    /// `set_blades` toggles glare share and roundness, and the FFI exports
    /// round-trip `[shutter_s, iso]` while guarding null pointers and freed handles.
    #[test]
    fn mode_blades_and_metered_exports_round_trip() {
        let mut night = CameraView::new(ROOM, false, true);
        night.set_mode(ExposureMode::AperturePriority);
        assert!(
            (night.scene.post.camera.lens.ev100() - night.scene.ev100).abs() <= 1e-9,
            "night AP EV mismatch"
        );
        let [shutter_night, iso_night] = night.metered();
        assert!(shutter_night > 0.0 && iso_night >= 100.0);

        let mut day = CameraView::new(ROOM, true, true);
        day.set_mode(ExposureMode::AperturePriority);
        let [shutter_day, iso_day] = day.metered();
        assert!(
            iso_day <= iso_night && shutter_day <= shutter_night,
            "day ({shutter_day}s, ISO {iso_day}) should be faster/lower ISO than night ({shutter_night}s, ISO {iso_night})"
        );

        night.set_blades(0);
        assert_eq!(night.scene.post.camera.glare_share, 0.0);
        night.set_blades(6);
        assert_eq!(night.scene.post.camera.lens.blades, 6);
        assert!(night.scene.post.camera.glare_share > 0.0);
        night.set_mode(ExposureMode::Manual);
        assert_eq!(night.metered(), [ROOM.shutter, ROOM.iso]);

        let read_metered = |handle: u32| -> (i32, [f64; 2]) {
            let mut buf = [0.0f64; 2];
            let rc = render_camera_metered(handle, buf.as_mut_ptr());
            (rc, buf)
        };
        let h = render_camera_new(ROOM.aperture, ROOM.shutter, ROOM.iso, 0, 1);
        assert_eq!(render_camera_set_mode(h, 1), OK);
        assert_eq!(render_camera_set_blades(h, 6), OK);
        let (rc, metered) = read_metered(h);
        assert_eq!(rc, OK);
        assert!(metered[0] > 0.0 && metered[1] >= 100.0);
        assert_eq!(render_camera_metered(h, core::ptr::null_mut()), ERR_INDEX);
        assert_eq!(render_camera_free(h), OK);
        assert_eq!(render_camera_set_mode(h, 1), ERR_HANDLE);
        assert_eq!(render_camera_set_blades(h, 6), ERR_HANDLE);
        assert_eq!(read_metered(h).0, ERR_HANDLE);
    }
}
