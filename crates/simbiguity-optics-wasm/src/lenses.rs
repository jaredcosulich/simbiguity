//! C-ABI session handle table for the **Lenses and mirrors** interactive demo:
//! a magnifying glass, spectacles for near- or far-sighted eyes, and an
//! anamorphic cylindrical mirror.
//!
//! Every optical distance, magnification, prescription, blur circle, ray
//! segment and "what the eye sees" RGBA frame is computed in Rust from
//! [`simbiguity_optics::lens`] and [`simbiguity_optics::mirror`]; the browser
//! page only strokes the returned segments and blits the RGBA buffer.

mod anamorphic;
mod eval;
mod render;

use alloc::vec::Vec;

use crate::{clear_err, fail_i32, optics_err_msg, OUT_F64, OUT_RGBA};
use eval::{eval_anamorphic, eval_magnifier, eval_spectacles};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum BenchKind {
    Magnifier = 0,
    Spectacles = 1,
    Anamorphic = 2,
}

pub(crate) struct LensesSession {
    bench: BenchKind,
    focal_length: f64,
    object_distance: f64,
    aperture: f64,
    spectacles_distance: bool,
    eye_point: f64,
    worn: bool,
    cyl_radius: f64,
    cyl_height: f64,
    eye_height: f64,
    eye_distance: f64,
}

impl Default for LensesSession {
    fn default() -> Self {
        Self {
            bench: BenchKind::Magnifier,
            focal_length: 0.05,
            object_distance: 0.04,
            aperture: 0.03,
            spectacles_distance: false,
            eye_point: 1.0,
            worn: false,
            cyl_radius: 0.04,
            cyl_height: 0.12,
            eye_height: 0.36,
            eye_distance: 0.44,
        }
    }
}

static mut LENS_SESSIONS: Vec<Option<LensesSession>> = Vec::new();

#[inline(never)]
unsafe fn session_mut(handle: u32) -> Option<&'static mut LensesSession> {
    let idx = (handle as usize).wrapping_sub(1);
    match LENS_SESSIONS.get_mut(idx) {
        Some(Some(s)) => Some(s),
        _ => {
            fail_i32(-1, "no such lenses handle");
            None
        }
    }
}

/// Creates a new Lenses and Mirrors session handle (positive integer).
#[no_mangle]
pub unsafe extern "C" fn optics_lenses_new() -> u32 {
    clear_err();
    LENS_SESSIONS.push(Some(LensesSession::default()));
    LENS_SESSIONS.len() as u32
}

/// Releases a session handle created by [`optics_lenses_new`].
#[no_mangle]
pub unsafe extern "C" fn optics_lenses_free(handle: u32) -> i32 {
    clear_err();
    let idx = (handle as usize).wrapping_sub(1);
    match LENS_SESSIONS.get_mut(idx) {
        Some(slot @ Some(_)) => {
            *slot = None;
            0
        }
        _ => fail_i32(-1, "no such lenses handle"),
    }
}

/// Selects the active bench (`0 = magnifier`, `1 = spectacles`, `2 = anamorphic`).
#[no_mangle]
pub unsafe extern "C" fn optics_lenses_set_bench(handle: u32, bench: u32) -> i32 {
    clear_err();
    let kind = match bench {
        0 => BenchKind::Magnifier,
        1 => BenchKind::Spectacles,
        2 => BenchKind::Anamorphic,
        _ => return fail_i32(-2, "invalid bench"),
    };
    let Some(s) = session_mut(handle) else {
        return -1;
    };
    s.bench = kind;
    0
}

/// Configures the magnifying glass / thin-lens bench parameters in metres.
#[no_mangle]
pub unsafe extern "C" fn optics_lenses_set_magnifier(
    handle: u32,
    focal_length: f64,
    object_distance: f64,
    aperture: f64,
) -> i32 {
    clear_err();
    if !(focal_length.is_finite()
        && focal_length > 0.0
        && object_distance.is_finite()
        && object_distance > 0.0
        && aperture.is_finite()
        && aperture > 0.0)
    {
        return fail_i32(-2, "invalid magnifier parameters");
    }
    let Some(s) = session_mut(handle) else {
        return -1;
    };
    s.focal_length = focal_length;
    s.object_distance = object_distance;
    s.aperture = aperture;
    0
}

/// Configures the spectacles bench (`mode`: `0 = reading`, `1 = distance`;
/// `eye_point` in metres; `worn`: `0` or `1`).
#[no_mangle]
pub unsafe extern "C" fn optics_lenses_set_spectacles(
    handle: u32,
    mode: u32,
    eye_point: f64,
    worn: u32,
) -> i32 {
    clear_err();
    if mode > 1 || !eye_point.is_finite() || eye_point <= 0.0 {
        return fail_i32(-2, "invalid spectacles parameters");
    }
    let Some(s) = session_mut(handle) else {
        return -1;
    };
    s.spectacles_distance = mode == 1;
    s.eye_point = eye_point;
    s.worn = worn != 0;
    0
}

/// Configures the anamorphic cylinder bench parameters in metres.
#[no_mangle]
pub unsafe extern "C" fn optics_lenses_set_anamorphic(
    handle: u32,
    radius: f64,
    height: f64,
    eye_height: f64,
    eye_distance: f64,
) -> i32 {
    clear_err();
    if !(radius.is_finite()
        && radius > 0.0
        && height.is_finite()
        && height > 0.0
        && eye_height.is_finite()
        && eye_height > height * 0.5
        && eye_distance.is_finite()
        && eye_distance > radius * 1.5)
    {
        return fail_i32(-2, "invalid anamorphic parameters");
    }
    let Some(s) = session_mut(handle) else {
        return -1;
    };
    s.cyl_radius = radius;
    s.cyl_height = height;
    s.eye_height = eye_height;
    s.eye_distance = eye_distance;
    0
}

/// Evaluates the currently active optical bench, writing header metrics,
/// diagram segments and markers into `OUT_F64` and the "what the eye sees"
/// RGBA frame(s) into `OUT_RGBA`.
#[no_mangle]
pub unsafe extern "C" fn optics_lenses_eval(handle: u32) -> i32 {
    clear_err();
    let Some(s) = session_mut(handle) else {
        return -1;
    };
    let res = match s.bench {
        BenchKind::Magnifier => eval_magnifier(s, &mut OUT_F64, &mut OUT_RGBA),
        BenchKind::Spectacles => eval_spectacles(s, &mut OUT_F64, &mut OUT_RGBA),
        BenchKind::Anamorphic => eval_anamorphic(s, &mut OUT_F64, &mut OUT_RGBA),
    };
    match res {
        Ok(()) => 0,
        Err(e) => fail_i32(-2, optics_err_msg(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::anamorphic::{anamorphic_round_trip_max_px_error, ANAMORPHIC_SIZE};
    use super::render::{VIEW_H, VIEW_W};
    use super::*;
    use crate::{optics_out_len, optics_out_ptr, optics_rgba_len, optics_rgba_ptr, ABI_TEST_LOCK};
    use simbiguity_math::Vec3;
    use simbiguity_optics::CylinderMirror;

    unsafe fn out_f64() -> Vec<f64> {
        core::slice::from_raw_parts(optics_out_ptr(), optics_out_len()).to_vec()
    }

    /// Verifies a 5 cm magnifying glass yields 5.0× relaxed (6.0× near-point) angular
    /// magnification and a +5.0× virtual upright image at u = 4 cm, plus the full RGBA frame.
    #[test]
    fn lenses_bench_magnifier_5cm_relaxed() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let h = optics_lenses_new();
            assert!(h > 0);
            assert_eq!(optics_lenses_set_bench(h, 0), 0);
            assert_eq!(optics_lenses_set_magnifier(h, 0.05, 0.04, 0.03), 0);
            assert_eq!(optics_lenses_eval(h), 0);
            let out = out_f64();
            assert!((out[10] - 5.0).abs() <= 1e-9, "magRelaxed = {}", out[10]);
            assert!((out[11] - 6.0).abs() <= 1e-9, "magNear = {}", out[11]);
            assert!((out[3] + 0.20).abs() <= 1e-9, "virtual v = {}", out[3]);
            assert!((out[4] - 5.0).abs() <= 1e-9, "lateral m = {}", out[4]);
            assert_eq!(out[5], 0.0, "virtual image");
            assert_eq!(out[6], 0.0, "upright image");
            assert_eq!(optics_rgba_len(), VIEW_W * VIEW_H * 4);
            assert!(!optics_rgba_ptr().is_null());
            assert_eq!(optics_lenses_free(h), 0);
        }
    }

    /// Verifies a long-sighted eye with a 1.0 m near point prescribes +3.0 D reading
    /// glasses and clears the retinal blur circle once spectacles are worn.
    #[test]
    fn lenses_bench_reading_glasses_1m_near_point() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let h = optics_lenses_new();
            assert_eq!(optics_lenses_set_bench(h, 1), 0);
            assert_eq!(optics_lenses_set_spectacles(h, 0, 1.0, 0), 0);
            assert_eq!(optics_lenses_eval(h), 0);
            let bare = out_f64();
            assert!((bare[8] - 3.0).abs() <= 1e-9, "power = {}", bare[8]);
            assert!(bare[9] > 0.0, "bare eye should be blurred");
            assert_eq!(bare[13], 0.0);

            assert_eq!(optics_lenses_set_spectacles(h, 0, 1.0, 1), 0);
            assert_eq!(optics_lenses_eval(h), 0);
            let worn = out_f64();
            assert!((worn[8] - 3.0).abs() <= 1e-9, "power = {}", worn[8]);
            assert_eq!(worn[9], 0.0, "prescribed glasses sharpen focus");
            assert_eq!(worn[13], 1.0);
            assert_eq!(optics_rgba_len(), VIEW_W * VIEW_H * 4);
            assert_eq!(optics_lenses_free(h), 0);
        }
    }

    /// Verifies a 0.4 m converging lens forms a real, inverted image 0.5 m behind the
    /// lens for an object 2.0 m in front.
    #[test]
    fn lenses_bench_image_04_lens_2m_object() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let h = optics_lenses_new();
            assert_eq!(optics_lenses_set_bench(h, 0), 0);
            assert_eq!(optics_lenses_set_magnifier(h, 0.4, 2.0, 0.03), 0);
            assert_eq!(optics_lenses_eval(h), 0);
            let out = out_f64();
            assert!((out[3] - 0.5).abs() <= 1e-9, "image v = {}", out[3]);
            assert_eq!(out[5], 1.0, "real image");
            assert_eq!(out[6], 1.0, "inverted image");
            assert!((out[4] + 0.25).abs() <= 1e-9, "magnification = {}", out[4]);
            assert_eq!(optics_lenses_free(h), 0);
        }
    }

    /// Verifies the anamorphic cylindrical mirror emits both table-smear and restored
    /// reflection buffers and round-trips mirror coordinates within 1.0 pixel.
    #[test]
    fn lenses_bench_anamorphic_round_trip() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let h = optics_lenses_new();
            assert_eq!(optics_lenses_set_bench(h, 2), 0);
            assert_eq!(optics_lenses_set_anamorphic(h, 0.04, 0.12, 0.36, 0.44), 0);
            assert_eq!(optics_lenses_eval(h), 0);
            let out = out_f64();
            assert_eq!(out[0], 2.0);
            assert_eq!(out[21], 2.0, "two views: table smear + cylinder reflection");
            assert_eq!(optics_rgba_len(), 2 * ANAMORPHIC_SIZE * ANAMORPHIC_SIZE * 4);
            assert_eq!(optics_lenses_free(h), 0);
        }

        let cyl = CylinderMirror::new(Vec3::ZERO, 0.04, 0.12).unwrap();
        let eye = Vec3::new(0.0, 0.36, 0.44);
        let max_err = anamorphic_round_trip_max_px_error(cyl, eye);
        assert!(
            max_err <= 1.0,
            "anamorphic round-trip max pixel error {max_err} > 1.0"
        );
    }

    /// Verifies distance glasses (-2.0 D for 0.5 m far point), image-at-infinity at u = f,
    /// and clean error codes for invalid handles and out-of-range parameters.
    #[test]
    fn lenses_bench_distance_spectacles_focal_infinity_and_errors() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            assert_eq!(optics_lenses_free(99999), -1);
            assert_eq!(optics_lenses_eval(99999), -1);

            let h = optics_lenses_new();
            assert_eq!(optics_lenses_set_bench(h, 99), -2);
            assert_eq!(optics_lenses_set_magnifier(h, -0.05, 0.04, 0.03), -2);
            assert_eq!(optics_lenses_set_spectacles(h, 2, 1.0, 0), -2);
            assert_eq!(optics_lenses_set_spectacles(h, 0, -1.0, 0), -2);
            assert_eq!(optics_lenses_set_anamorphic(h, 0.04, 0.12, 0.05, 0.44), -2);

            // Object right at focal point produces image at infinity
            assert_eq!(optics_lenses_set_bench(h, 0), 0);
            assert_eq!(optics_lenses_set_magnifier(h, 0.05, 0.05, 0.03), 0);
            assert_eq!(optics_lenses_eval(h), 0);
            let inf = out_f64();
            assert_eq!(inf[7], 1.0, "at_infinity flag");

            // Distance glasses for 0.5 m far point = -2.0 D
            assert_eq!(optics_lenses_set_bench(h, 1), 0);
            assert_eq!(optics_lenses_set_spectacles(h, 1, 0.5, 0), 0);
            assert_eq!(optics_lenses_eval(h), 0);
            let dist_bare = out_f64();
            assert!((dist_bare[8] + 2.0).abs() <= 1e-9);
            assert!(dist_bare[9] > 0.0);

            assert_eq!(optics_lenses_set_spectacles(h, 1, 0.5, 1), 0);
            assert_eq!(optics_lenses_eval(h), 0);
            let dist_worn = out_f64();
            assert_eq!(dist_worn[9], 0.0);

            assert_eq!(optics_lenses_free(h), 0);
            assert_eq!(optics_lenses_free(h), -1);
        }
    }
}
