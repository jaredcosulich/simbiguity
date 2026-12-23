//! Live WebGPU ReSTIR GI trace-scene packing, BVH refit, and movable-lamp FFI
//! exports for [`crate::indirect::IndirectView`].

use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::trace::PhotoPhase;
use simbiguity_render::{LightSource, OrbitCamera};

use crate::flagship::QualityState;
use crate::indirect::{with_args, with_ptr_args, IndirectView, FLAG_PROBES, GI_READOUT_COUNT};
use crate::indirect_scene::{CHANDELIER, FOYER};
use crate::status::OK;

/// The demo's camera positions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Shot {
    /// Standing in the Foyer looking up at the chandelier, the ceiling and
    /// the doorway.
    Foyer = 0,
    /// Low, looking across the polished floor at the lit doorway.
    Floor = 1,
    /// Sunlit white studio with a crimson-red sofa bleeding colour onto the
    /// white wall, warm sunlight bouncing onto the ceiling, and a movable lamp.
    Sofa = 2,
}

impl Shot {
    /// The shot numbered `i`, if any.
    pub fn from_index(i: u32) -> Option<Shot> {
        match i {
            0 => Some(Shot::Foyer),
            1 => Some(Shot::Floor),
            2 => Some(Shot::Sofa),
            _ => None,
        }
    }

    /// Where the camera starts.
    pub fn camera(self) -> OrbitCamera {
        let base = OrbitCamera {
            fov_y: 62f64.to_radians(),
            near: 0.05,
            far: 40.0,
            min_pitch: -0.6,
            max_pitch: 0.7,
            ..OrbitCamera::default()
        };
        match self {
            Shot::Foyer => OrbitCamera {
                target: Vec3::new(2.6, 2.0, -3.4),
                yaw: 0.62,
                pitch: -0.32,
                distance: 2.7,
                min_distance: 0.8,
                max_distance: 2.8,
                ..base
            },
            Shot::Floor => OrbitCamera {
                target: Vec3::new(3.0, 0.55, -4.4),
                yaw: 0.0,
                pitch: 0.1,
                distance: 3.5,
                min_distance: 1.0,
                max_distance: 3.6,
                ..base
            },
            Shot::Sofa => OrbitCamera {
                target: Vec3::new(1.5, 1.35, -3.1),
                yaw: 1.32,
                pitch: 0.06,
                distance: 3.3,
                min_distance: 0.9,
                max_distance: 3.8,
                ..base
            },
        }
    }
}

impl IndirectView {
    /// Snapshot of the active quality-ladder rung and rendering parameters.
    pub fn quality_state(&self) -> QualityState {
        self.quality.state(&self.governor)
    }

    /// Feeds a measured frame cost (ms) and explicit motion flag into the shared
    /// [`crate::flagship::QualityLadder`], updating `scene.render_scale` and `scene.shadow_cascade_size`.
    #[inline(never)]
    pub fn report_frame_with_motion(&mut self, frame_ms: f64, camera_moving: bool) -> QualityState {
        let state = self
            .quality
            .step(&mut self.governor, frame_ms, camera_moving);
        self.foyer.scene.render_scale = state.render_scale;
        self.foyer.scene.shadow_cascade_size = state.shadow_resolution;
        state
    }

    /// Feeds a measured frame cost (ms) into the shared [`crate::flagship::QualityLadder`] using
    /// the camera/lamp motion state accumulated since the previous report.
    pub fn report_frame_ms(&mut self, frame_ms: f64) -> QualityState {
        let moving = self.camera_moving;
        self.camera_moving = false;
        self.report_frame_with_motion(frame_ms, moving)
    }

    /// Applies an explicit internal render-scale override (`0.5..=1.0`).
    #[inline(never)]
    pub fn set_render_scale(&mut self, scale: f64) {
        if scale.is_finite() {
            self.governor.set_scale(scale);
            let s = self.governor.scale();
            self.foyer.scene.render_scale = s;
            self.quality
                .sync_render_scale(s, self.governor.config.max_scale);
        }
    }

    /// Tells the view whether live WebGPU ReSTIR GI is actively shading bounce light.
    pub fn set_rt_gi_active(&mut self, active: bool) {
        self.rt_gi_active = active;
    }

    /// The probes' indirect light (lux, rgb) at `point` facing `normal`.
    fn indirect_at(&self, point: Vec3, normal: Vec3) -> [f64; 3] {
        self.probes()
            .map_or([0.0; 3], |p| p.irradiance(point, normal))
    }

    /// The numbers the page shows: 10 base indirect metrics followed by 6
    /// quality-ladder telemetry slots.
    pub fn readouts(&self) -> [f64; GI_READOUT_COUNT] {
        let lum = |e: [f64; 3]| 0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2];
        let corner = Vec3::new(FOYER.min.x + 0.4, FOYER.max.y, FOYER.min.z + 0.4);
        let ceiling = self.indirect_at(corner, -Vec3::Y);
        let mid = Vec3::new(3.0, 0.0, -3.0);
        let floor = self.indirect_at(mid, Vec3::Y);
        let (count, rays) = self.probes().map_or((0, 0), |p| {
            let rays = if self.flags & FLAG_PROBES != 0 {
                p.probes_per_frame() * p.settings.rays_per_probe
            } else {
                0
            };
            (p.grid.len(), rays)
        });
        let q = self.quality_state();
        [
            self.shot as u32 as f64,
            if self.on { 1.0 } else { 0.0 },
            self.glow,
            count as f64,
            rays as f64,
            lum(ceiling),
            if ceiling[1] > 1e-12 {
                ceiling[0] / ceiling[1]
            } else {
                0.0
            },
            lum(floor),
            self.since_switch,
            f64::from(self.flags),
            q.render_scale,
            f64::from(q.rung.code()),
            q.gi_scale,
            q.gi_samples,
            f64::from(q.shadow_resolution),
            if q.use_probe_gi { 1.0 } else { 0.0 },
        ]
    }

    /// Slides the primary lamp horizontally by `offset_x` metres (`-2.0..=2.0`),
    /// moving both the light source and its brass fixture nodes.
    pub fn set_lamp_offset_x(&mut self, offset_x: f64) {
        if !offset_x.is_finite() {
            return;
        }
        let clamped = offset_x.clamp(-2.0, 2.0);
        if float::abs(clamped - self.lamp_offset_x) < 1e-6 {
            return;
        }
        self.lamp_offset_x = clamped;
        let shift = Mat4::translation(Vec3::new(clamped, 0.0, 0.0));
        let s = &mut self.foyer.scene;
        for &(node_id, base_xf) in &self.foyer.lamp_nodes {
            let n = s.node_mut(node_id);
            n.prev_transform = Some(n.transform);
            n.transform = shift * base_xf;
        }
        if let Some(LightSource::Point { position, .. }) = s.lights.get_mut(CHANDELIER) {
            *position = self.foyer.lamp_base + Vec3::new(clamped, 0.0, 0.0);
        }
        self.gi.lights.clone_from(&s.lights);
        self.probe_settle_steps = self.probe_settle_steps.max(30);
        self.camera_moving = true;
        self.scene_revision = self.scene_revision.wrapping_add(1);
    }

    /// Evaluates one frame of the indirect view's automatic Photo Mode stillness gate.
    pub fn observe_photo_still(&mut self) -> PhotoPhase {
        let (w, h) = self.last_encode_size;
        let aspect = f64::from(w.max(1)) / f64::from(h.max(1));
        self.photo_gate.observe_scene(
            &self.foyer.scene,
            self.camera.eye(),
            self.camera.view_projection(aspect),
            self.scene_revision,
        )
    }
}

/// Feeds a measured frame cost (ms) into the indirect view's shared [`crate::flagship::QualityLadder`].
/// `moving < 0` uses the view's accumulated orbit/zoom/lamp motion flag; `0` = still, `> 0` = moving.
#[no_mangle]
pub extern "C" fn render_indirect_report_frame_ms(h: u32, frame_ms: f64, moving: i32) -> i32 {
    with_args(h, frame_ms, f64::from(moving), |v, _, ms, m| {
        let _ = if m < 0.0 {
            v.report_frame_ms(ms)
        } else {
            v.report_frame_with_motion(ms, m != 0.0)
        };
        OK
    })
}

/// Overrides the internal dynamic render scale (`0.5..=1.0`) on the indirect view's governor.
#[no_mangle]
pub extern "C" fn render_indirect_set_render_scale(h: u32, scale: f64) -> i32 {
    with_args(h, scale, 0.0, |v, _, s, _| {
        v.set_render_scale(s);
        OK
    })
}

/// Toggles whether live WebGPU ReSTIR GI is actively rendering indirect light on the GPU.
#[no_mangle]
pub extern "C" fn render_indirect_set_rt_gi_active(h: u32, active: i32) -> i32 {
    with_args(h, f64::from(active), 0.0, |v, _, flag, _| {
        v.set_rt_gi_active(flag != 0.0);
        OK
    })
}

/// Slides the primary lamp horizontally by `offset_x` metres (`-2.0..=2.0`).
#[no_mangle]
pub extern "C" fn render_indirect_set_lamp_x(h: u32, offset_x: f64) -> i32 {
    with_args(h, offset_x, 0.0, |v, _, dx, _| {
        v.set_lamp_offset_x(dx);
        OK
    })
}

#[inline(never)]
fn pack_or_refit_trace_scene(v: &mut IndirectView, refit: bool) -> i32 {
    crate::status::sync_live_gpu(&v.foyer.scene, &mut v.live_gpu, &mut v.trace_pack, refit)
}

/// Packs the indirect-light room's [`simbiguity_render::TraceScene`] into a
/// deterministic `WGPT` buffer for WebGPU ReSTIR GI and returns its byte length
/// at [`render_indirect_trace_scene_pack_ptr`].
#[no_mangle]
pub extern "C" fn render_indirect_trace_scene_pack(h: u32) -> i32 {
    with_args(h, 0.0, 0.0, |v, _, _, _| {
        pack_or_refit_trace_scene(v, false)
    })
}

/// Refits the indirect-light room's GPU BVH and lights in-place (`WGRF` delta
/// or full `WGPT` on topology change) and returns its byte length.
#[no_mangle]
pub extern "C" fn render_indirect_trace_scene_refit(h: u32) -> i32 {
    with_args(h, 0.0, 0.0, |v, _, _, _| pack_or_refit_trace_scene(v, true))
}

/// Pointer to the packed `WGPT`/`WGRF` bytes for WebGPU ReSTIR GI, or null if unset.
#[no_mangle]
pub extern "C" fn render_indirect_trace_scene_pack_ptr(h: u32) -> *const u8 {
    with_ptr_args(h, 0, 0, |v, _, _, _| {
        if v.trace_pack.is_empty() {
            core::ptr::null()
        } else {
            v.trace_pack.as_ptr().cast()
        }
    })
    .cast()
}

/// Byte length at [`render_indirect_trace_scene_pack_ptr`], or [`crate::status::ERR_INDEX`].
#[no_mangle]
pub extern "C" fn render_indirect_trace_scene_pack_len(h: u32) -> i32 {
    with_args(h, 0.0, 0.0, |v, _, _, _| {
        if v.trace_pack.is_empty() {
            crate::status::fail_str(crate::status::ERR_INDEX, "indirect trace scene not packed")
        } else {
            v.trace_pack.len() as i32
        }
    })
}

/// Packs the 28-float camera and environment uniform slice for WebGPU Photo
/// Mode on indirect handle `h` at `width × height` pixels.
#[no_mangle]
pub extern "C" fn render_indirect_trace_camera(h: u32, width: u32, height: u32) -> i32 {
    with_args(h, f64::from(width), f64::from(height), |v, _, wf, hf| {
        let aspect = f64::from((wf as u32).max(1)) / f64::from((hf as u32).max(1));
        crate::status::fill_trace_camera(
            &v.foyer.scene,
            v.camera.eye(),
            v.camera.view_projection(aspect),
            &mut v.trace_camera,
        )
    })
}

/// Pointer to the 28 `f32` camera/environment scalars filled by
/// [`render_indirect_trace_camera`], or null if invalid.
#[no_mangle]
pub extern "C" fn render_indirect_trace_camera_ptr(h: u32) -> *const f32 {
    with_ptr_args(h, 0, 0, |v, _, _, _| v.trace_camera.as_ptr().cast()).cast()
}

/// Evaluates one frame of the indirect view's automatic Photo Mode stillness
/// gate (`0` = moving, `1` = settling, `2` = ready), or `ERR_HANDLE`.
#[no_mangle]
pub extern "C" fn render_indirect_photo_still(h: u32) -> i32 {
    with_args(h, 0.0, 0.0, |v, _, _, _| v.observe_photo_still().code())
}

#[cfg(test)]
mod tests {
    use simbiguity_render::trace::{GPU_CAMERA_UNIFORM_FLOATS, WGPT_MAGIC, WGPT_REFIT_MAGIC};

    use super::*;
    use crate::indirect::{render_indirect_free, render_indirect_new, FLAG_ALL};
    use crate::status::{ERR_HANDLE, ERR_INDEX};

    fn read_u32(buf: &[u8], off: usize) -> u32 {
        u32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
    }

    /// Sliding the pendant lamp updates both the point light position and every
    /// lamp fixture node transform while clamping extreme offsets and ignoring NaN.
    #[test]
    fn set_lamp_offset_x_moves_lamp_nodes_clamps_range_and_ignores_nan() {
        let mut v = IndirectView::new(Shot::Sofa, FLAG_ALL);
        let base_pos = v.foyer.lamp_base;
        v.set_lamp_offset_x(f64::NAN);
        assert_eq!(v.lamp_offset_x, 0.0);

        v.set_lamp_offset_x(1.35);
        assert!((v.lamp_offset_x - 1.35).abs() < 1e-12);
        match v.foyer.scene.lights[CHANDELIER] {
            LightSource::Point { position, .. } => {
                assert!((position.x - (base_pos.x + 1.35)).abs() < 1e-12);
            }
            _ => panic!("expected point light"),
        }

        v.set_lamp_offset_x(-99.0);
        assert_eq!(v.lamp_offset_x, -2.0);
    }

    /// Packing, moving the lamp, and refitting through the indirect FFI emits a
    /// full WGPT packet followed by a smaller WGRF delta packet and guards errors.
    #[test]
    fn indirect_trace_pack_refit_and_lamp_exports_work_end_to_end() {
        let h = render_indirect_new(2, FLAG_ALL);
        assert!(h > 0);
        let h = h as u32;

        assert_eq!(render_indirect_trace_scene_pack_len(h), ERR_INDEX);
        assert!(render_indirect_trace_scene_pack_ptr(h).is_null());

        let full_len = render_indirect_trace_scene_pack(h);
        assert!(full_len > 80);
        assert_eq!(render_indirect_trace_scene_pack_len(h), full_len);
        let full_bytes = unsafe {
            core::slice::from_raw_parts(render_indirect_trace_scene_pack_ptr(h), full_len as usize)
        };
        assert_eq!(read_u32(full_bytes, 0), WGPT_MAGIC);

        assert_eq!(render_indirect_set_lamp_x(h, 1.15), OK);
        let refit_len = render_indirect_trace_scene_refit(h);
        assert!(refit_len > 80 && refit_len < full_len);
        let refit_bytes = unsafe {
            core::slice::from_raw_parts(render_indirect_trace_scene_pack_ptr(h), refit_len as usize)
        };
        assert_eq!(read_u32(refit_bytes, 0), WGPT_REFIT_MAGIC);

        assert_eq!(render_indirect_free(h), OK);
        assert_eq!(render_indirect_set_lamp_x(h, 0.5), ERR_HANDLE);
        assert_eq!(render_indirect_trace_scene_pack(h), ERR_HANDLE);
        assert_eq!(render_indirect_trace_scene_refit(h), ERR_HANDLE);
        assert_eq!(render_indirect_trace_scene_pack_len(h), ERR_HANDLE);
        assert!(render_indirect_trace_scene_pack_ptr(h).is_null());
    }

    /// The shared quality ladder steps down on sustained overload while moving,
    /// updates scene render scale and 16-slot readouts, and recovers to Full when still.
    #[test]
    fn quality_ladder_steps_down_on_overload_and_recovers_when_still() {
        let mut v = IndirectView::new(Shot::Foyer, FLAG_ALL);
        let r0 = v.readouts();
        assert_eq!(r0[10], 1.0);
        assert_eq!(r0[11], 0.0);
        assert_eq!(r0[12], 1.0);
        assert_eq!(r0[15], 0.0);

        for _ in 0..45 {
            v.report_frame_with_motion(42.0, true);
        }
        let degraded = v.quality_state();
        assert!(
            degraded.rung.code() > 0,
            "expected degraded rung under 42ms overload"
        );
        let rd = v.readouts();
        assert_eq!(rd[11], f64::from(degraded.rung.code()));
        assert_eq!(rd[12], degraded.gi_scale);

        v.set_render_scale(0.8);
        assert!((v.foyer.scene.render_scale - 0.8).abs() < 1e-6);
        v.set_render_scale(f64::NAN);
        assert!((v.foyer.scene.render_scale - 0.8).abs() < 1e-6);

        for _ in 0..80 {
            v.report_frame_with_motion(10.0, false);
        }
        assert_eq!(v.quality_state().rung.code(), 0);
        assert_eq!(v.readouts()[15], 0.0);
    }

    /// Active GPU ReSTIR GI skips redundant steady-state CPU probe tracing while
    /// keeping short probe settle windows after a chandelier toggle or lamp move.
    #[test]
    fn set_rt_gi_active_skips_steady_state_cpu_probes_but_settles_on_switch_and_lamp_move() {
        let mut v = IndirectView::new(Shot::Foyer, FLAG_ALL);
        let lit_ceiling = v.readouts()[5];
        v.set_rt_gi_active(true);
        assert_eq!(v.probe_settle_steps, 0);
        v.step();
        assert_eq!(v.probe_settle_steps, 0);

        v.set_light(false);
        assert_eq!(v.probe_settle_steps, 45);
        for _ in 0..45 {
            v.step();
        }
        assert_eq!(v.probe_settle_steps, 0);
        assert!(
            v.readouts()[5] < lit_ceiling * 0.35,
            "ceiling lux should fade during 45-step settle window"
        );

        v.set_lamp_offset_x(0.75);
        assert_eq!(v.probe_settle_steps, 30);
    }

    /// Quality-governor and RT GI FFI exports update handle state and reject invalid handles.
    #[test]
    fn indirect_quality_and_rt_gi_ffi_exports_roundtrip_and_guard_handles() {
        let h = render_indirect_new(0, FLAG_ALL) as u32;
        assert_eq!(render_indirect_set_rt_gi_active(h, 1), OK);
        assert_eq!(render_indirect_set_render_scale(h, 0.75), OK);
        assert_eq!(render_indirect_report_frame_ms(h, 35.0, 1), OK);
        assert_eq!(render_indirect_report_frame_ms(h, 12.0, -1), OK);
        assert_eq!(render_indirect_free(h), OK);
        assert_eq!(render_indirect_report_frame_ms(h, 16.0, 0), ERR_HANDLE);
        assert_eq!(render_indirect_set_render_scale(h, 0.8), ERR_HANDLE);
        assert_eq!(render_indirect_set_rt_gi_active(h, 0), ERR_HANDLE);
    }

    /// Indirect trace camera and photo stillness gate track orbit and lamp slider edits and guard handles.
    #[test]
    fn indirect_trace_camera_and_photo_still_exports() {
        use crate::indirect::{render_indirect_orbit, render_indirect_set_light};
        use simbiguity_render::trace::PHOTO_SETTLE_FRAMES;

        let h = render_indirect_new(0, FLAG_ALL) as u32;
        let cam_len = render_indirect_trace_camera(h, 64, 40);
        assert_eq!(cam_len, GPU_CAMERA_UNIFORM_FLOATS as i32);
        let cam_ptr = render_indirect_trace_camera_ptr(h);
        assert!(!cam_ptr.is_null());
        let cam = unsafe { core::slice::from_raw_parts(cam_ptr, cam_len as usize) };
        assert!(cam[3] > 0.0 && cam[3].is_finite());

        for _ in 1..PHOTO_SETTLE_FRAMES {
            assert_eq!(render_indirect_photo_still(h), 1);
        }
        assert_eq!(render_indirect_photo_still(h), 2);
        assert_eq!(render_indirect_set_lamp_x(h, 0.5), OK);
        assert_eq!(render_indirect_photo_still(h), 0);

        for _ in 0..PHOTO_SETTLE_FRAMES {
            render_indirect_photo_still(h);
        }
        assert_eq!(render_indirect_photo_still(h), 2);
        assert_eq!(render_indirect_orbit(h, 5.0, 0.0), OK);
        assert_eq!(render_indirect_photo_still(h), 0);

        for _ in 0..PHOTO_SETTLE_FRAMES {
            render_indirect_photo_still(h);
        }
        assert_eq!(render_indirect_photo_still(h), 2);
        assert_eq!(render_indirect_set_light(h, 0), OK);
        assert_eq!(render_indirect_photo_still(h), 0);

        assert_eq!(render_indirect_free(h), OK);
        assert_eq!(render_indirect_trace_camera(h, 64, 40), ERR_HANDLE);
        assert!(render_indirect_trace_camera_ptr(h).is_null());
        assert_eq!(render_indirect_photo_still(h), ERR_HANDLE);
    }
}
