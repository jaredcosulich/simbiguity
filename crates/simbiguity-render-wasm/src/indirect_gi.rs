//! Live WebGPU ReSTIR GI trace-scene packing, BVH refit, and movable-lamp FFI
//! exports for [`crate::indirect::IndirectView`].

use simbiguity_math::{float, Mat4, Vec3};
use simbiguity_render::{LightSource, LiveGpuScene, OrbitCamera};

use crate::indirect::{with_f64_fn, with_fn, with_ptr_fn, IndirectView};
use crate::indirect_scene::CHANDELIER;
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
    }
}

/// Slides the primary lamp horizontally by `offset_x` metres (`-2.0..=2.0`).
#[no_mangle]
pub extern "C" fn render_indirect_set_lamp_x(h: u32, offset_x: f64) -> i32 {
    with_f64_fn(h, offset_x, |v, dx| {
        v.set_lamp_offset_x(dx);
        OK
    })
}

/// Packs the indirect-light room's [`simbiguity_render::TraceScene`] into a
/// deterministic `WGPT` buffer for WebGPU ReSTIR GI and returns its byte length
/// at [`render_indirect_trace_scene_pack_ptr`].
#[no_mangle]
pub extern "C" fn render_indirect_trace_scene_pack(h: u32) -> i32 {
    with_fn(h, |v, _| {
        let live = LiveGpuScene::from_scene(&v.foyer.scene);
        v.trace_pack = live.pack_full();
        v.live_gpu = Some(live);
        v.trace_pack.len() as i32
    })
}

/// Refits the indirect-light room's GPU BVH and lights in-place (`WGRF` delta
/// or full `WGPT` on topology change) and returns its byte length.
#[no_mangle]
pub extern "C" fn render_indirect_trace_scene_refit(h: u32) -> i32 {
    with_fn(h, |v, _| {
        if let Some(live) = v.live_gpu.as_mut() {
            v.trace_pack = live.sync_scene(&v.foyer.scene);
        } else {
            let live = LiveGpuScene::from_scene(&v.foyer.scene);
            v.trace_pack = live.pack_full();
            v.live_gpu = Some(live);
        }
        v.trace_pack.len() as i32
    })
}

/// Pointer to the packed `WGPT`/`WGRF` bytes for WebGPU ReSTIR GI, or null if unset.
#[no_mangle]
pub extern "C" fn render_indirect_trace_scene_pack_ptr(h: u32) -> *const u8 {
    with_ptr_fn(h, |v, _| {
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
    with_fn(h, |v, _| {
        if v.trace_pack.is_empty() {
            crate::status::fail_str(crate::status::ERR_INDEX, "indirect trace scene not packed")
        } else {
            v.trace_pack.len() as i32
        }
    })
}

#[cfg(test)]
mod tests {
    use simbiguity_render::trace::{WGPT_MAGIC, WGPT_REFIT_MAGIC};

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
}
