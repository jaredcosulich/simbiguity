//! The Smoothness demo's browser bridge: plain `extern "C"` functions over
//! [`Smooth`] handles. The demo itself (fixed steps, interpolation, the
//! staircase, TAA, the heavy moment) lives in
//! [`simbiguity_physics_view::smooth`]; this file only moves numbers.

pub use simbiguity_physics_view::smooth::Smooth;

/// The handle-based C ABI for `site/demos/smoothness`.
pub mod abi {
    use super::Smooth;
    use crate::status::{fail, ERR_HANDLE, OK};
    use std::cell::RefCell;
    use std::vec::Vec;

    thread_local! {
        static VIEWS: RefCell<Vec<Option<Smooth>>> = const { RefCell::new(Vec::new()) };
    }

    #[inline(never)]
    fn lookup_smooth(v: &mut [Option<Smooth>], h: u32) -> Option<&mut Smooth> {
        match v.get_mut((h as usize).wrapping_sub(1)) {
            Some(Some(s)) => Some(s),
            _ => {
                fail(ERR_HANDLE, "invalid smoothness handle".into());
                None
            }
        }
    }

    #[inline(never)]
    fn with_i32(h: u32, f: &mut dyn FnMut(&mut Smooth) -> i32) -> i32 {
        VIEWS.with(|v| match lookup_smooth(&mut v.borrow_mut(), h) {
            Some(s) => f(s),
            None => ERR_HANDLE,
        })
    }

    #[inline(never)]
    fn with_f64(h: u32, f: &mut dyn FnMut(&mut Smooth) -> f64) -> f64 {
        VIEWS.with(|v| match lookup_smooth(&mut v.borrow_mut(), h) {
            Some(s) => f(s),
            None => f64::NAN,
        })
    }

    #[inline(never)]
    fn with_ptr(h: u32, f: &mut dyn FnMut(&mut Smooth) -> *const ()) -> *const () {
        VIEWS.with(|v| match lookup_smooth(&mut v.borrow_mut(), h) {
            Some(s) => f(s),
            None => core::ptr::null(),
        })
    }

    #[cfg(test)]
    fn with<R>(h: u32, default: R, f: impl FnOnce(&mut Smooth) -> R) -> R {
        VIEWS.with(|v| match lookup_smooth(&mut v.borrow_mut(), h) {
            Some(s) => f(s),
            None => default,
        })
    }

    /// A new Smoothness view; 0 on failure.
    #[no_mangle]
    pub extern "C" fn physics_smooth_new() -> u32 {
        match Smooth::new() {
            Ok(s) => VIEWS.with(|v| {
                let mut v = v.borrow_mut();
                v.push(Some(s));
                v.len() as u32
            }),
            Err(_) => {
                fail(-3, "could not build the smoothness scene".into());
                0
            }
        }
    }

    /// Advances by `real_dt` seconds of wall-clock time; returns the fixed
    /// steps run, or a negative status.
    #[no_mangle]
    pub extern "C" fn physics_smooth_frame(h: u32, real_dt: f64) -> i32 {
        with_i32(h, &mut |s| match s.frame(real_dt) {
            Ok(n) => n as i32,
            Err(_) => fail(-3, "physics step failed".into()),
        })
    }

    /// `1` when the next frame at `width × height` would look the same as
    /// the last one ([`Smooth::idle`]), so the page can skip drawing it.
    #[no_mangle]
    pub extern "C" fn physics_smooth_idle(h: u32, width: u32, height: u32) -> i32 {
        with_i32(h, &mut |s| i32::from(s.idle(width, height)))
    }

    /// Sets a switch: 0 interpolation, 1 TAA, 2 camera drift, 3 the heavy
    /// moment (any non-zero value starts it), 4 pause.
    #[no_mangle]
    pub extern "C" fn physics_smooth_set(h: u32, which: u32, on: u32) -> i32 {
        with_i32(h, &mut |s| {
            let on = on != 0;
            s.touch();
            match which {
                0 => s.interpolate = on,
                1 => s.taa = on,
                2 => s.drift = on,
                4 => s.paused = on,
                3 if on => {
                    if s.heavy_moment().is_err() {
                        return fail(-3, "could not start the heavy moment".into());
                    }
                }
                3 => {}
                _ => return fail(-2, "unknown switch".into()),
            }
            OK
        })
    }

    /// Sets the internal dynamic render scale (`0.5..=1.0`) used by temporal
    /// upscaling while keeping display output at native canvas resolution.
    #[no_mangle]
    pub extern "C" fn physics_smooth_set_render_scale(h: u32, scale: f64) -> i32 {
        with_i32(h, &mut |s| {
            s.set_render_scale(scale);
            OK
        })
    }

    /// Advances the Smoothness view's Rust dynamic-resolution governor from
    /// measured frame timings (`cost_ms`, `interval_ms`, `gpu_ms`; pass `< 0`
    /// or `NaN` when unavailable) and returns the next internal render scale
    /// (or `NaN` on invalid handle).
    #[no_mangle]
    pub extern "C" fn physics_smooth_step_resolution(
        h: u32,
        cost_ms: f64,
        interval_ms: f64,
        gpu_ms: f64,
    ) -> f64 {
        let interval = (interval_ms.is_finite() && interval_ms >= 0.0).then_some(interval_ms);
        let gpu = (gpu_ms.is_finite() && gpu_ms >= 0.0).then_some(gpu_ms);
        with_f64(h, &mut |s| s.step_resolution(cost_ms, interval, gpu))
    }

    /// Configures `[min_scale, max_scale]` bounds on the Smoothness view's
    /// Rust dynamic-resolution governor.
    #[no_mangle]
    pub extern "C" fn physics_smooth_set_resolution_bounds(
        h: u32,
        min_scale: f64,
        max_scale: f64,
    ) -> i32 {
        with_i32(h, &mut |s| {
            s.set_resolution_bounds(min_scale, max_scale);
            OK
        })
    }

    /// Returns the Smoothness view's active dynamic render scale (`NaN` on invalid handle).
    #[no_mangle]
    pub extern "C" fn physics_smooth_render_scale(h: u32) -> f64 {
        with_f64(h, &mut |s| s.render_scale())
    }

    /// Sets the physical 35 mm-equivalent focal length and fixed exposure
    /// value (`EV₁₀₀`) on the smoothness view, disabling auto-exposure.
    #[no_mangle]
    pub extern "C" fn physics_smooth_set_lens(h: u32, focal_35mm: f64, ev100: f64) -> i32 {
        if !focal_35mm.is_finite() || focal_35mm <= 0.0 || !ev100.is_finite() {
            return fail(-2, "invalid lens focal length or ev100".into());
        }
        with_i32(h, &mut |s| {
            s.set_lens(focal_35mm, ev100);
            OK
        })
    }

    /// Encodes a frame; returns its length in words (read from
    /// [`physics_smooth_commands_ptr`]).
    #[no_mangle]
    pub extern "C" fn physics_smooth_encode(h: u32, width: u32, height: u32) -> i32 {
        with_i32(h, &mut |s| s.encode(width, height).len() as i32)
    }

    /// The last encoded frame.
    #[no_mangle]
    pub extern "C" fn physics_smooth_commands_ptr(h: u32) -> *const u32 {
        with_ptr(h, &mut |s| s.commands().as_ptr().cast()).cast()
    }

    /// Meshes to upload (by id).
    #[no_mangle]
    pub extern "C" fn physics_smooth_mesh_count(h: u32) -> i32 {
        with_i32(h, &mut |s| s.scene().meshes.len() as i32)
    }

    /// Mesh `i`'s interleaved vertex floats.
    #[no_mangle]
    pub extern "C" fn physics_smooth_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
        with_ptr(h, &mut |s| {
            s.scene()
                .meshes
                .get(i as usize)
                .map_or(core::ptr::null(), |m| m.vertices.as_ptr().cast())
        })
        .cast()
    }

    /// Length of mesh `i`'s vertex floats.
    #[no_mangle]
    pub extern "C" fn physics_smooth_mesh_vertices_len(h: u32, i: u32) -> i32 {
        with_i32(h, &mut |s| {
            s.scene()
                .meshes
                .get(i as usize)
                .map_or(0, |m| m.vertices.len() as i32)
        })
    }

    /// Mesh `i`'s triangle indices.
    #[no_mangle]
    pub extern "C" fn physics_smooth_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
        with_ptr(h, &mut |s| {
            s.scene()
                .meshes
                .get(i as usize)
                .map_or(core::ptr::null(), |m| m.indices.as_ptr().cast())
        })
        .cast()
    }

    /// Length of mesh `i`'s indices.
    #[no_mangle]
    pub extern "C" fn physics_smooth_mesh_indices_len(h: u32, i: u32) -> i32 {
        with_i32(h, &mut |s| {
            s.scene()
                .meshes
                .get(i as usize)
                .map_or(0, |m| m.indices.len() as i32)
        })
    }

    /// Readouts: `[time, total_steps, last_steps, alpha, bob_x, bob_y,
    /// hash_hi, hash_lo]` — the hash split into two exact 32-bit halves.
    #[no_mangle]
    pub extern "C" fn physics_smooth_readout(h: u32, i: u32) -> f64 {
        with_f64(h, &mut |s| {
            let bob = s.bob_drawn();
            let hash = s.state_hash();
            match i {
                0 => s.time(),
                1 => s.total_steps() as f64,
                2 => f64::from(s.last_steps()),
                3 => s.alpha(),
                4 => bob.x,
                5 => bob.y,
                6 => f64::from((hash >> 32) as u32),
                7 => f64::from(hash as u32),
                _ => f64::NAN,
            }
        })
    }

    /// Frees a view.
    #[no_mangle]
    pub extern "C" fn physics_smooth_free(h: u32) -> i32 {
        VIEWS.with(
            |v| match v.borrow_mut().get_mut((h as usize).wrapping_sub(1)) {
                Some(slot @ Some(_)) => {
                    *slot = None;
                    OK
                }
                _ => fail(ERR_HANDLE, "invalid smoothness handle".into()),
            },
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The page's whole conversation with a view, natively: create it,
        /// bank one 60 Hz step, encode a frame, read where the readouts
        /// stand, then free it. Steps come back as the count run, the
        /// frame's length matches the commands pointer, and the hash comes
        /// back as two exact 32-bit halves of the view's state hash.
        #[test]
        fn a_view_steps_encodes_and_reads_out() {
            let h = physics_smooth_new();
            assert_ne!(h, 0);
            assert_eq!(physics_smooth_frame(h, 1.0 / 60.0), 1);
            let len = physics_smooth_encode(h, 64, 40);
            assert!(len > 0);
            assert!(!physics_smooth_commands_ptr(h).is_null());
            assert_eq!(physics_smooth_readout(h, 1), 1.0);
            assert_eq!(physics_smooth_readout(h, 2), 1.0);
            let hash = with(h, 0, |s| s.state_hash());
            let hi = physics_smooth_readout(h, 6) as u64;
            let lo = physics_smooth_readout(h, 7) as u64;
            assert_eq!((hi << 32) | lo, hash);
            assert!(physics_smooth_readout(h, 99).is_nan());
            assert_eq!(physics_smooth_free(h), OK);
        }

        /// Switches reach the view: pause stops the steps, TAA and
        /// interpolation flip their flags, the heavy moment adds books,
        /// and a switch number the view does not have is refused.
        #[test]
        fn switches_set_the_view() {
            let h = physics_smooth_new();
            assert_eq!(physics_smooth_set(h, 4, 1), OK);
            assert_eq!(physics_smooth_frame(h, 1.0), 0);
            assert_eq!(physics_smooth_set(h, 1, 0), OK);
            assert_eq!(physics_smooth_set(h, 0, 0), OK);
            assert_eq!(physics_smooth_set(h, 2, 0), OK);
            assert_eq!(physics_smooth_set(h, 3, 0), OK);
            assert_eq!(with(h, 0, |s| s.world().bodies.len()), 0);
            assert_eq!(physics_smooth_set(h, 3, 1), OK);
            assert!(with(h, false, |s| !s.taa
                && !s.interpolate
                && !s.drift
                && s.paused));
            assert!(with(h, 0, |s| s.world().bodies.len()) > 0);
            assert_eq!(physics_smooth_set(h, 9, 1), -2);
            physics_smooth_free(h);
        }

        /// Every mesh the scene uses can be read for upload: lengths and
        /// pointers agree, and a mesh number past the end reads as empty.
        #[test]
        fn meshes_are_readable_for_upload() {
            let h = physics_smooth_new();
            let n = physics_smooth_mesh_count(h);
            assert!(n >= 3);
            for i in 0..n as u32 {
                assert!(physics_smooth_mesh_vertices_len(h, i) > 0);
                assert!(physics_smooth_mesh_indices_len(h, i) > 0);
                assert!(!physics_smooth_mesh_vertices_ptr(h, i).is_null());
                assert!(!physics_smooth_mesh_indices_ptr(h, i).is_null());
            }
            assert_eq!(physics_smooth_mesh_vertices_len(h, n as u32), 0);
            assert!(physics_smooth_mesh_indices_ptr(h, n as u32).is_null());
            physics_smooth_free(h);
        }

        /// A freed or made-up handle is refused with the handle error
        /// everywhere, rather than reaching another view's memory.
        #[test]
        fn freed_handles_are_refused() {
            let h = physics_smooth_new();
            assert_eq!(physics_smooth_free(h), OK);
            assert_eq!(physics_smooth_free(h), ERR_HANDLE);
            assert_eq!(physics_smooth_frame(h, 0.1), ERR_HANDLE);
            assert_eq!(physics_smooth_idle(0, 1, 1), ERR_HANDLE);
            assert!(physics_smooth_commands_ptr(h).is_null());
            assert!(physics_smooth_readout(h, 0).is_nan());
            assert_eq!(physics_smooth_set_render_scale(h, 0.67), ERR_HANDLE);
        }

        /// `physics_smooth_set_render_scale` forwards clamped scale updates to
        /// the underlying `Smooth` view without perturbing the simulation.
        #[test]
        fn set_render_scale_forwards_clamped_scale_to_view() {
            let h = physics_smooth_new();
            assert_eq!(physics_smooth_set_render_scale(h, 0.67), OK);
            assert!((with(h, 0.0, |s| s.render_scale) - 0.67).abs() < 1e-12);
            assert_eq!(physics_smooth_set_render_scale(h, 0.1), OK);
            assert_eq!(with(h, 0.0, |s| s.render_scale), 0.5);
            assert_eq!(physics_smooth_set_lens(h, 50.0, 11.0), OK);
            assert_eq!(physics_smooth_set_lens(h, 0.0, 11.0), -2);
            assert_eq!(physics_smooth_set_render_scale(h, 1.0), OK);
            assert_eq!(physics_smooth_set_resolution_bounds(h, 0.5, 0.85), OK);
            assert!((physics_smooth_render_scale(h) - 0.85).abs() < 1e-12);
            let lowered = physics_smooth_step_resolution(h, 30.0, 30.0, -1.0);
            assert!((0.5..0.85).contains(&lowered), "lowered={lowered}");
            assert!((physics_smooth_render_scale(h) - lowered).abs() < 1e-12);
            assert_eq!(physics_smooth_free(h), OK);
            assert_eq!(physics_smooth_set_lens(h, 50.0, 11.0), ERR_HANDLE);
            assert!(physics_smooth_render_scale(h).is_nan());
            assert!(physics_smooth_step_resolution(h, 16.0, 16.0, -1.0).is_nan());
            assert_eq!(
                physics_smooth_set_resolution_bounds(h, 0.5, 1.0),
                ERR_HANDLE
            );
        }
    }
}
