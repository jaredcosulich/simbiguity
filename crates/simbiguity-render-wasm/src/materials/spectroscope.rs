//! Spectroscope wavelength-probe and Snell's-law deviation C ABI exports for
//! the materials bridge.

use crate::materials_scene::glass_min_deviation_deg;
use crate::status::{ERR_INDEX, OK};

use super::{with_dyn, with_f64_fn, with_f64_out};

/// Sets the monochrome probe wavelength in nanometres on materials view `h`
/// (`0` or non-positive restores white hero-wavelength sampling).
#[no_mangle]
pub extern "C" fn render_materials_set_probe_wavelength(h: u32, nm: f64) -> i32 {
    with_f64_fn(h, nm, |v, lam| {
        v.set_probe_wavelength(lam);
        OK
    })
}

/// Minimum deviation angle in degrees predicted by Snell's law for a 60°
/// equilateral prism with sodium d-line index `n_d`, Cauchy slope `b` (µm²),
/// and probe wavelength `nm`.
#[no_mangle]
pub extern "C" fn render_glass_min_deviation_deg(n_d: f64, b: f64, nm: f64) -> f64 {
    glass_min_deviation_deg(n_d, b, nm)
}

/// Measures the spectroscope slit deviation angle in degrees from the latest
/// GPU HDR readback (when supplied via [`render_materials_set_photo_readback`])
/// or directly from the CPU photo buffer; returns `NaN` when unavailable.
#[no_mangle]
pub extern "C" fn render_materials_measured_deviation_deg(h: u32) -> f64 {
    with_f64_out(h, f64::NAN, |v| v.measured_deviation_deg())
}

/// Updates view `h`'s measured spectroscope deviation angle from an interleaved
/// linear HDR RGB GPU readback slice (`width × height × 3` `f32` values).
#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn render_materials_set_photo_readback(
    h: u32,
    rgb_ptr: *const f32,
    width: u32,
    height: u32,
) -> i32 {
    let aligned = (rgb_ptr as usize) & 3 == 0;
    let len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(3));
    let Some(len) = len.filter(|&n| n > 0 && aligned && !rgb_ptr.is_null()) else {
        return crate::status::fail_str(ERR_INDEX, "invalid photo readback input");
    };
    let rgb = unsafe { core::slice::from_raw_parts(rgb_ptr, len) };
    with_dyn(h, &mut |v, _| {
        let _ = v.update_gpu_measured_deviation(rgb, width, height);
        OK
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::materials::{
        render_materials_free, render_materials_new, render_photo_begin, render_photo_scene,
        render_photo_step, PRESET_SPECTROSCOPE,
    };
    use crate::spectroscope::{BK7_CAUCHY_B, BK7_IOR_D, SF11_CAUCHY_B, SF11_IOR_D};
    use crate::status::ERR_HANDLE;

    /// `render_glass_min_deviation_deg` matches hand-computed Snell minimum deviation for BK7 and SF11.
    #[test]
    fn min_deviation_export_matches_snells_law() {
        let sf11_d = render_glass_min_deviation_deg(SF11_IOR_D, SF11_CAUCHY_B, 589.3);
        let sf11_f = render_glass_min_deviation_deg(SF11_IOR_D, SF11_CAUCHY_B, 486.13);
        let sf11_c = render_glass_min_deviation_deg(SF11_IOR_D, SF11_CAUCHY_B, 656.27);
        let bk7_d = render_glass_min_deviation_deg(BK7_IOR_D, BK7_CAUCHY_B, 589.3);
        assert!((sf11_d - 66.343).abs() < 0.002, "sf11_d={sf11_d}");
        assert!((sf11_f - 69.157).abs() < 0.002, "sf11_f={sf11_f}");
        assert!((sf11_c - 65.221).abs() < 0.002, "sf11_c={sf11_c}");
        assert!((bk7_d - 38.647).abs() < 0.002, "bk7_d={bk7_d}");
    }

    /// Spectroscope C ABI exports set probe wavelength, measure CPU photo deviation, accept GPU readback, and guard invalid inputs.
    #[test]
    fn spectroscope_ffi_exports_round_trip_and_guard_errors() {
        let h = render_materials_new(1.0, 1);
        assert!(h > 0);
        assert_eq!(render_photo_scene(h, PRESET_SPECTROSCOPE), OK);
        assert_eq!(render_materials_set_probe_wavelength(h, 589.3), OK);
        assert!(render_materials_measured_deviation_deg(h).is_nan());

        // CPU photo buffer measures close to SF11 d-line minimum deviation.
        assert_eq!(render_photo_begin(h, 64, 40), OK);
        for _ in 0..8 {
            assert!(render_photo_step(h, 50.0) >= 0);
        }
        let cpu_deg = render_materials_measured_deviation_deg(h);
        assert!(
            (cpu_deg - 66.343).abs() < 0.25,
            "CPU spectroscope measured {cpu_deg}°"
        );

        // Synthetic GPU readback with a centered vertical slit overrides the measured deviation.
        let (w, ht) = (32u32, 16u32);
        let mut rgb = vec![0.0f32; (w * ht * 3) as usize];
        for y in 0..ht {
            for x in [15u32, 16u32] {
                let off = ((y * w + x) * 3) as usize;
                rgb[off] = 1.0;
                rgb[off + 1] = 1.0;
                rgb[off + 2] = 1.0;
            }
        }
        assert_eq!(
            render_materials_set_photo_readback(h, rgb.as_ptr(), w, ht),
            OK
        );
        let gpu_deg = render_materials_measured_deviation_deg(h);
        assert!(
            (gpu_deg - 66.343).abs() < 0.1,
            "GPU centered readback measured {gpu_deg}°"
        );

        // Invalid readback inputs are rejected cleanly.
        assert_eq!(
            render_materials_set_photo_readback(h, core::ptr::null(), w, ht),
            ERR_INDEX
        );
        assert_eq!(
            render_materials_set_photo_readback(h, rgb.as_ptr(), 0, ht),
            ERR_INDEX
        );

        // Probe wavelength 0 resets back to white and clears cached readback.
        assert_eq!(render_materials_set_probe_wavelength(h, 0.0), OK);
        assert!(render_materials_measured_deviation_deg(h).is_nan());

        assert_eq!(render_materials_free(h), OK);
        assert_eq!(render_materials_set_probe_wavelength(h, 589.3), ERR_HANDLE);
        assert!(render_materials_measured_deviation_deg(h).is_nan());
        assert_eq!(
            render_materials_set_photo_readback(h, rgb.as_ptr(), w, ht),
            ERR_HANDLE
        );
    }
}
