//! Auto-exposure GPU pixel-reduction and dynamic-resolution governor exports
//! for [`crate::house::HouseView`].

use crate::house::{with_dyn, with_f64_2, HouseView};
use crate::status::{fail, ERR_INDEX, OK};

impl HouseView {
    /// Advances eye auto-exposure by `dt` seconds from pre-tonemap exposed
    /// linear HDR RGB pixels produced by the GPU luminance-reduction pass
    /// (`LUM_REDUCE_TARGET`), returning the adapted EV₁₀₀.
    pub fn step_exposure_rgb(&mut self, exposed_rgb: &[f32], dt: f64) -> f64 {
        if dt.is_finite() && dt > 0.0 && exposed_rgb.len() >= 3 {
            self.look
                .step_exposure_from_rgb(&mut self.scene, exposed_rgb, dt)
        } else {
            self.scene.ev100
        }
    }

    /// Advances the Rust dynamic-resolution governor
    /// ([`simbiguity_render::Look::step_resolution`]) from the measured frame
    /// timings (`cost_ms`, optional `interval_ms`, optional `gpu_ms`) and
    /// returns the next internal render scale.
    pub fn step_resolution(
        &mut self,
        cost_ms: f64,
        interval_ms: Option<f64>,
        gpu_ms: Option<f64>,
    ) -> f64 {
        self.look
            .step_resolution(&mut self.scene, cost_ms, interval_ms, gpu_ms)
    }

    /// Updates the dynamic-resolution governor bounds `[min_scale, max_scale]`
    /// (e.g. from device-tier settings) and syncs `scene.render_scale`.
    pub fn set_resolution_bounds(&mut self, min_scale: f64, max_scale: f64) -> f64 {
        self.look
            .set_resolution_bounds(&mut self.scene, min_scale, max_scale)
    }

    /// Overrides the active dynamic render scale (clamped to governor bounds)
    /// and syncs `scene.render_scale`.
    pub fn set_render_scale(&mut self, scale: f64) -> f64 {
        self.look.set_render_scale(&mut self.scene, scale)
    }

    /// Current dynamic internal render scale (`min_scale..=max_scale`).
    pub fn render_scale(&self) -> f64 {
        self.scene.render_scale
    }
}

/// Advances eye auto-exposure by `dt` seconds from a flat interleaved
/// `[r, g, b, ...]` buffer of pre-tonemap exposed linear HDR pixels produced
/// by the GPU luminance-reduction pass (`LUM_REDUCE_TARGET`).
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn house_step_exposure_rgb(h: u32, ptr: *const f32, float_len: u32, dt: f64) -> i32 {
    if !dt.is_finite() || dt < 0.0 {
        return fail(ERR_INDEX, std::string::String::from("invalid exposure dt"));
    }
    if ptr.is_null() || !(3..=65_536 * 3).contains(&float_len) {
        return fail(
            ERR_INDEX,
            std::string::String::from("invalid luminance RGB buffer"),
        );
    }
    let rgb = unsafe { core::slice::from_raw_parts(ptr, float_len as usize) };
    with_dyn(h, &mut |v, _| {
        v.step_exposure_rgb(rgb, dt);
        OK
    })
}

/// Advances the Rust dynamic-resolution governor from measured frame timings
/// (`cost_ms`, `interval_ms`, `gpu_ms`; pass `< 0` or `NaN` for unavailable
/// `interval_ms` / `gpu_ms`) and returns the next internal render scale
/// (or `NaN` on invalid handle).
#[no_mangle]
pub extern "C" fn house_step_resolution(
    h: u32,
    cost_ms: f64,
    interval_ms: f64,
    gpu_ms: f64,
) -> f64 {
    let mut scale = f64::NAN;
    let interval = (interval_ms.is_finite() && interval_ms >= 0.0).then_some(interval_ms);
    let gpu = (gpu_ms.is_finite() && gpu_ms >= 0.0).then_some(gpu_ms);
    with_dyn(h, &mut |v, _| {
        scale = v.step_resolution(cost_ms, interval, gpu);
        OK
    });
    scale
}

/// Configures `[min_scale, max_scale]` bounds on the house's Rust
/// dynamic-resolution governor (e.g. from device-tier settings).
#[no_mangle]
pub extern "C" fn house_set_resolution_bounds(h: u32, min_scale: f64, max_scale: f64) -> i32 {
    with_f64_2(h, min_scale, max_scale, |v, lo, hi| {
        v.set_resolution_bounds(lo, hi);
        OK
    })
}

/// Overrides the house's active dynamic render scale (clamped to governor bounds).
#[no_mangle]
pub extern "C" fn house_set_render_scale(h: u32, scale: f64) -> i32 {
    with_f64_2(h, scale, 0.0, |v, s, _| {
        v.set_render_scale(s);
        OK
    })
}

/// Returns the house's current dynamic internal render scale (`NaN` on invalid handle).
#[no_mangle]
pub extern "C" fn house_render_scale(h: u32) -> f64 {
    let mut scale = f64::NAN;
    with_dyn(h, &mut |v, _| {
        scale = v.render_scale();
        OK
    });
    scale
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::house::{house_free, house_new};
    use crate::status::ERR_HANDLE;

    /// Verifies `house_step_exposure_rgb` and the dynamic-resolution C-ABI
    /// exports drive Rust's `Look` governor and reject invalid handles/inputs.
    #[test]
    fn house_exposure_rgb_and_resolution_exports_drive_rust_look() {
        let h = house_new();
        assert_ne!(h, 0);

        let rgb = [4.0f32; 16 * 16 * 3];
        assert_eq!(
            house_step_exposure_rgb(h, rgb.as_ptr(), rgb.len() as u32, 0.25),
            OK
        );
        assert_eq!(
            house_step_exposure_rgb(h, core::ptr::null(), 12, 0.25),
            ERR_INDEX
        );
        assert_eq!(house_step_exposure_rgb(h, rgb.as_ptr(), 2, 0.25), ERR_INDEX);
        assert_eq!(
            house_step_exposure_rgb(h, rgb.as_ptr(), 12, -0.1),
            ERR_INDEX
        );

        assert_eq!(house_set_resolution_bounds(h, 0.5, 0.85), OK);
        assert!((house_render_scale(h) - 0.85).abs() < 1e-12);
        let lowered = house_step_resolution(h, 30.0, 30.0, -1.0);
        assert!((0.5..0.85).contains(&lowered), "lowered={lowered}");
        assert!((house_render_scale(h) - lowered).abs() < 1e-12);

        assert_eq!(house_set_render_scale(h, 0.67), OK);
        assert!((house_render_scale(h) - 0.67).abs() < 1e-12);

        assert_eq!(house_free(h), OK);
        assert!(house_render_scale(h).is_nan());
        assert!(house_step_resolution(h, 16.0, 16.0, -1.0).is_nan());
        assert_eq!(house_set_resolution_bounds(h, 0.5, 1.0), ERR_HANDLE);
        assert_eq!(house_set_render_scale(h, 0.75), ERR_HANDLE);
    }

    /// Exercises `HouseView::step_exposure_rgb` and resolution methods directly.
    #[test]
    fn house_view_step_exposure_rgb_and_resolution_methods_work_directly() {
        let mut view = HouseView::new();
        let before = view.scene.ev100;
        let bright = [8.0f32; 16 * 16 * 3];
        let after = view.step_exposure_rgb(&bright, 0.5);
        assert_eq!(after, view.scene.ev100);
        assert!(after != before);
        assert_eq!(view.step_exposure_rgb(&[], 0.5), after);

        let bounded = view.set_resolution_bounds(0.5, 0.85);
        assert!((bounded - 0.85).abs() < 1e-12);
        let lowered = view.step_resolution(30.0, Some(30.0), None);
        assert!((0.5..0.85).contains(&lowered));
        assert!((view.set_render_scale(0.7) - 0.7).abs() < 1e-12);
        assert!((view.render_scale() - 0.7).abs() < 1e-12);
    }
}
