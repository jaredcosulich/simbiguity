//! C-ABI session handle table for the **Lenses and mirrors** interactive demo:
//! a magnifying glass, spectacles for near- or far-sighted eyes, and an
//! anamorphic cylindrical mirror.
//!
//! Every optical distance, magnification, prescription, blur circle, ray
//! segment and "what the eye sees" RGBA frame is computed in Rust from
//! [`simbiguity_optics::lens`] and [`simbiguity_optics::mirror`]; the browser
//! page only strokes the returned segments and blits the RGBA buffer.

mod aberration;
mod anamorphic;
mod anamorphic_art;
mod anamorphic_cone;
mod anamorphic_eval;
mod eval;
mod raindrop;
mod raindrop_sky;
mod render;
mod spectacles;

use alloc::vec::Vec;

use crate::{clear_err, fail_i32, optics_err_msg, OUT_F64, OUT_RGBA};
use anamorphic_eval::eval_anamorphic;
use eval::eval_magnifier;
use raindrop::eval_raindrop;
use spectacles::eval_spectacles;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum BenchKind {
    Magnifier = 0,
    Spectacles = 1,
    Anamorphic = 2,
    Raindrop = 3,
}

pub(crate) struct LensesSession {
    bench: BenchKind,
    focal_length: f64,
    object_distance: f64,
    aperture: f64,
    edge_rays: bool,
    lens_form: u32,
    spectacles_distance: bool,
    eye_point: f64,
    worn: bool,
    cyl_radius: f64,
    cyl_height: f64,
    eye_height: f64,
    eye_distance: f64,
    anamorphic_cone: bool,
    cone_half_angle: f64,
    raindrop_reflections: u32,
}

impl Default for LensesSession {
    fn default() -> Self {
        Self {
            bench: BenchKind::Magnifier,
            focal_length: 0.05,
            object_distance: 0.04,
            aperture: 0.03,
            edge_rays: false,
            lens_form: 0,
            spectacles_distance: false,
            eye_point: 1.0,
            worn: false,
            cyl_radius: 0.04,
            cyl_height: 0.12,
            eye_height: 0.36,
            eye_distance: 0.44,
            anamorphic_cone: false,
            cone_half_angle: core::f64::consts::FRAC_PI_6,
            raindrop_reflections: 1,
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

/// Selects the active bench (`0 = magnifier`, `1 = spectacles`,
/// `2 = anamorphic`, `3 = raindrop`).
#[no_mangle]
pub unsafe extern "C" fn optics_lenses_set_bench(handle: u32, bench: u32) -> i32 {
    clear_err();
    let kind = match bench {
        0 => BenchKind::Magnifier,
        1 => BenchKind::Spectacles,
        2 => BenchKind::Anamorphic,
        3 => BenchKind::Raindrop,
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

/// Configures the exact edge-ray spherical-aberration view on the lens bench
/// (`edge_rays`: `0 = off`, `1 = on`; `lens_form`: `0 = flat-first`,
/// `1 = curved-first`, `2 = best-form`).
#[no_mangle]
pub unsafe extern "C" fn optics_lenses_set_aberration(
    handle: u32,
    edge_rays: u32,
    lens_form: u32,
) -> i32 {
    clear_err();
    if lens_form > 2 {
        return fail_i32(-2, "invalid lens form");
    }
    let Some(s) = session_mut(handle) else {
        return -1;
    };
    s.edge_rays = edge_rays != 0;
    s.lens_form = lens_form;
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

/// Configures the anamorphic mirror shape (`mirror_kind`: `0 = cylinder`,
/// `1 = cone`; `cone_half_angle` in radians, `0.25..=0.68`).
#[no_mangle]
pub unsafe extern "C" fn optics_lenses_set_anamorphic_mirror(
    handle: u32,
    mirror_kind: u32,
    cone_half_angle: f64,
) -> i32 {
    clear_err();
    if mirror_kind > 1 || !cone_half_angle.is_finite() || !(0.25..=0.68).contains(&cone_half_angle)
    {
        return fail_i32(-2, "invalid anamorphic mirror parameters");
    }
    let Some(s) = session_mut(handle) else {
        return -1;
    };
    s.anamorphic_cone = mirror_kind == 1;
    s.cone_half_angle = cone_half_angle;
    0
}

/// Configures Descartes' rainbow raindrop bench (`internal_reflections`:
/// `1 = primary bow`, `2 = secondary bow`).
#[no_mangle]
pub unsafe extern "C" fn optics_lenses_set_raindrop(handle: u32, internal_reflections: u32) -> i32 {
    clear_err();
    if !(1..=2).contains(&internal_reflections) {
        return fail_i32(-2, "invalid internal reflections");
    }
    let Some(s) = session_mut(handle) else {
        return -1;
    };
    s.raindrop_reflections = internal_reflections;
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
        BenchKind::Raindrop => eval_raindrop(s, &mut OUT_F64, &mut OUT_RGBA),
    };
    match res {
        Ok(()) => 0,
        Err(e) => fail_i32(-2, optics_err_msg(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::anamorphic::anamorphic_round_trip_max_px_error;
    use super::anamorphic_art::{
        sample_anamorphic_artwork, sample_table_bilinear, ANAMORPHIC_SIZE,
    };
    use super::anamorphic_cone::{
        build_cone_radial_lut, compute_cone_table_bounds, cone_anamorphic_round_trip_max_px_error,
        cone_base_radius, cone_radial_table_r, cone_surface_point, invert_cone_table_point,
    };
    use super::render::{VIEW_H, VIEW_W};
    use super::*;
    use crate::{optics_out_len, optics_out_ptr, optics_rgba_len, optics_rgba_ptr, ABI_TEST_LOCK};
    use simbiguity_math::Vec3;
    use simbiguity_optics::{ConeMirror, CylinderMirror};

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

    /// Verifies exact edge-ray spherical-aberration mode across flat-first,
    /// curved-first, and best-form singlets: 5 marginal rays (15 kind-10 segments),
    /// exact LSA ordering, Seidel coefficients, and ABI error codes.
    #[test]
    fn lenses_bench_edge_rays_spherical_aberration_forms_and_errors() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            assert_eq!(optics_lenses_set_aberration(99999, 1, 0), -1);

            let h = optics_lenses_new();
            assert_eq!(optics_lenses_set_aberration(h, 1, 3), -2);
            assert_eq!(optics_lenses_set_bench(h, 0), 0);
            assert_eq!(optics_lenses_set_magnifier(h, 0.1, 0.04, 0.03), 0);

            let eval_form = |form: u32| -> (f64, f64) {
                assert_eq!(optics_lenses_set_aberration(h, 1, form), 0);
                assert_eq!(optics_lenses_eval(h), 0);
                let out = out_f64();
                let seg_count = out[22] as usize;
                let marker_count = out[23] as usize;
                let mut kind10 = 0usize;
                for i in 0..seg_count {
                    if out[24 + i * 6 + 4] as u32 == 10 {
                        kind10 += 1;
                    }
                }
                assert_eq!(kind10, 15, "5 rays x 3 segments for form {form}");
                let mut seidel_coeff = None;
                let mut found_form = None;
                let m_off = 24 + seg_count * 6;
                for i in 0..marker_count {
                    let kind = out[m_off + i * 4 + 2] as u32;
                    let val = out[m_off + i * 4 + 3];
                    if kind == 8 {
                        seidel_coeff = Some(val);
                    } else if kind == 2 {
                        found_form = Some(val as u32);
                    }
                }
                let coeff = seidel_coeff.expect("expected marginal marker kind 8");
                assert_eq!(found_form, Some(form));
                assert!((out[12] - 0.01).abs() <= 1e-12, "h_max = {}", out[12]);
                (out[13], coeff)
            };

            let (flat_lsa, flat_seidel) = eval_form(0);
            let (curved_lsa, curved_seidel) = eval_form(1);
            let (best_lsa, best_seidel) = eval_form(2);

            // At f = 100 mm, h = 10 mm: flat-first ~4.582 mm, curved-first ~1.171 mm, best-form ~1.065 mm
            assert!(
                (flat_lsa - 0.004582017).abs() <= 1e-6,
                "flat lsa={flat_lsa}"
            );
            assert!(
                (curved_lsa - 0.001170902).abs() <= 1e-6,
                "curved lsa={curved_lsa}"
            );
            assert!(
                (best_lsa - 0.001064822).abs() <= 1e-6,
                "best lsa={best_lsa}"
            );
            assert!(best_lsa < curved_lsa && curved_lsa < flat_lsa);
            assert!((flat_seidel - 45.0).abs() <= 1e-9);
            assert!((curved_seidel - 35.0 / 3.0).abs() <= 1e-9);
            assert!((best_seidel - 75.0 / 7.0).abs() <= 1e-9);

            // Disabling edge rays restores paraxial mode with zero kind-10 segments.
            assert_eq!(optics_lenses_set_aberration(h, 0, 0), 0);
            assert_eq!(optics_lenses_eval(h), 0);
            let paraxial = out_f64();
            let seg_count = paraxial[22] as usize;
            let has_kind10 = (0..seg_count).any(|i| paraxial[24 + i * 6 + 4] as u32 == 10);
            assert!(
                !has_kind10,
                "paraxial mode should not emit kind-10 edge rays"
            );
            assert_eq!(optics_lenses_free(h), 0);
        }
    }

    /// Verifies the Descartes' rainbow raindrop bench across primary (`k = 1`)
    /// and secondary (`k = 2`) bows: header metrics, RGB ray segments, rainbow
    /// marker, sky strip RGBA buffer, and invalid handle/reflection errors.
    #[test]
    fn lenses_bench_raindrop_primary_secondary_and_errors() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            assert_eq!(optics_lenses_set_raindrop(99999, 1), -1);

            let h = optics_lenses_new();
            assert_eq!(optics_lenses_set_raindrop(h, 0), -2);
            assert_eq!(optics_lenses_set_raindrop(h, 3), -2);

            assert_eq!(optics_lenses_set_bench(h, 3), 0);
            assert_eq!(optics_lenses_set_raindrop(h, 1), 0);
            assert_eq!(optics_lenses_eval(h), 0);
            let p1 = out_f64();
            assert_eq!(p1[0], 3.0);
            assert!((p1[1] - 42.3698).abs() <= 0.01, "primary R = {}", p1[1]);
            assert!((p1[2] - 41.7882).abs() <= 0.01, "primary G = {}", p1[2]);
            assert!((p1[3] - 41.0710).abs() <= 0.01, "primary B = {}", p1[3]);
            assert!((p1[5] - 51.4136).abs() <= 0.01, "secondary G = {}", p1[5]);
            assert!((p1[7] - 9.6255).abs() <= 0.02, "Alexander band = {}", p1[7]);
            assert!((p1[12] - 42.0297).abs() <= 0.01, "textbook = {}", p1[12]);
            assert_eq!(p1[13], 1.0);
            assert_eq!(p1[21], 1.0);
            assert_eq!(optics_rgba_len(), VIEW_W * VIEW_H * 4);
            let seg_count = p1[22] as usize;
            let has_kind = |k: u32| (0..seg_count).any(|i| p1[24 + i * 6 + 4] as u32 == k);
            assert!(has_kind(11) && has_kind(12) && has_kind(13) && has_kind(14));

            assert_eq!(optics_lenses_set_raindrop(h, 2), 0);
            assert_eq!(optics_lenses_eval(h), 0);
            let p2 = out_f64();
            assert_eq!(p2[13], 2.0);
            assert!(
                p2[22] > p1[22],
                "secondary bow adds one internal chord per RGB ray"
            );

            assert_eq!(optics_lenses_free(h), 0);
        }
    }

    /// Verifies the magnifier focus-zone bounds (u_near and u_accomm in out[13]/out[14]),
    /// near-point sharp +6x focus, too-close defocus blur at u = 2 cm, and kind-15/kind-10
    /// focus-zone geometry.
    #[test]
    fn lenses_bench_magnifier_focus_zone_and_too_close_blur() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let h = optics_lenses_new();
            assert_eq!(optics_lenses_set_bench(h, 0), 0);

            // At u = 2 cm (too close for f = 5 cm), virtual image is closer than 16 cm -> blurred.
            assert_eq!(optics_lenses_set_magnifier(h, 0.05, 0.02, 0.03), 0);
            assert_eq!(optics_lenses_eval(h), 0);
            let close = out_f64();
            let expected_u_near = 1.0 / 24.0;
            let expected_u_accomm = 1.0 / (1.0 / 0.05 + 1.0 / 0.16);
            assert!(
                (close[13] - expected_u_near).abs() <= 1e-12,
                "u_near = {}",
                close[13]
            );
            assert!(
                (close[14] - expected_u_accomm).abs() <= 1e-12,
                "u_accomm = {}",
                close[14]
            );
            assert!(
                close[9] > 0.0,
                "u = 2 cm should be blurred, got {}",
                close[9]
            );
            assert_eq!(close[5], 0.0, "virtual image");

            let seg_count = close[22] as usize;
            let marker_count = close[23] as usize;
            let focus_seg = (0..seg_count).find(|&i| close[24 + i * 6 + 4] as u32 == 15);
            let seg_idx = focus_seg.expect("expected kind-15 focus-zone segment");
            assert!((close[24 + seg_idx * 6] + 0.05).abs() <= 1e-12);
            assert!((close[24 + seg_idx * 6 + 2] + expected_u_near).abs() <= 1e-12);

            let m_off = 24 + seg_count * 6;
            let focus_marker = (0..marker_count).find(|&i| close[m_off + i * 4 + 2] as u32 == 10);
            let m_idx = focus_marker.expect("expected kind-10 focus-zone marker");
            assert!((close[m_off + m_idx * 4 + 3] - expected_u_near).abs() <= 1e-12);

            // At u = u_near (1/24 m ~= 4.167 cm), virtual image sits at -25 cm: sharp and +6x.
            assert_eq!(
                optics_lenses_set_magnifier(h, 0.05, expected_u_near, 0.03),
                0
            );
            assert_eq!(optics_lenses_eval(h), 0);
            let sharp = out_f64();
            assert_eq!(sharp[9], 0.0, "sharp at near-point focus");
            assert!((sharp[4] - 6.0).abs() <= 1e-9, "m = {}", sharp[4]);
            assert!((sharp[3] + 0.25).abs() <= 1e-9, "v = {}", sharp[3]);

            assert_eq!(optics_lenses_free(h), 0);
        }
    }

    /// Verifies the conical anamorphic mirror bench, C-ABI mirror setter,
    /// invalid parameter/handle rejections, radial LUT inversion accuracy
    /// (`<= 1.0` px across half-angles), and bilinear table sampling.
    #[test]
    fn lenses_bench_anamorphic_cone_round_trip_and_errors() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            assert_eq!(optics_lenses_set_anamorphic_mirror(99999, 1, 0.5), -1);

            let h = optics_lenses_new();
            assert_eq!(optics_lenses_set_anamorphic_mirror(h, 2, 0.5), -2);
            assert_eq!(optics_lenses_set_anamorphic_mirror(h, 1, 0.1), -2);
            assert_eq!(optics_lenses_set_anamorphic_mirror(h, 1, 0.9), -2);
            assert_eq!(optics_lenses_set_anamorphic_mirror(h, 1, f64::NAN), -2);

            assert_eq!(optics_lenses_set_bench(h, 2), 0);
            assert_eq!(optics_lenses_set_anamorphic(h, 0.04, 0.12, 0.36, 0.44), 0);
            let angle_rad = 30.0_f64.to_radians();
            assert_eq!(optics_lenses_set_anamorphic_mirror(h, 1, angle_rad), 0);
            assert_eq!(optics_lenses_eval(h), 0);

            let out = out_f64();
            assert_eq!(out[0], 2.0, "anamorphic bench index");
            assert_eq!(out[11], 1.0, "cone mirror flag");
            assert!(
                (out[10] - 30.0).abs() <= 1e-9,
                "cone angle deg = {}",
                out[10]
            );
            assert!(
                out[1] > 0.06 && out[1] < 0.08,
                "cone base radius = {}",
                out[1]
            );
            assert!(out[2] > 0.0, "ring smear band width > 0");
            assert_eq!(
                out[21], 2.0,
                "two views: table ring smear + cone reflection"
            );
            assert_eq!(optics_rgba_len(), 2 * ANAMORPHIC_SIZE * ANAMORPHIC_SIZE * 4);
            assert!(
                out[22] >= 16.0,
                "cone diagram emits silhouette + rays + ring bands"
            );
            assert_eq!(out[23], 3.0, "cone diagram emits 3 markers");

            let rgba = core::slice::from_raw_parts(optics_rgba_ptr(), optics_rgba_len());
            let half = ANAMORPHIC_SIZE * ANAMORPHIC_SIZE * 4;
            assert_ne!(&rgba[..64], &rgba[half..half + 64]);

            // Switching back to cylinder clears the cone flag
            assert_eq!(optics_lenses_set_anamorphic_mirror(h, 0, angle_rad), 0);
            assert_eq!(optics_lenses_eval(h), 0);
            assert_eq!(out_f64()[11], 0.0);
            assert_eq!(optics_lenses_free(h), 0);
        }

        // Verify cone geometry helpers and round-trip error <= 1.0 px across UI angle range
        for deg in [22.0_f64, 30.0, 38.0] {
            let cone = ConeMirror::new(Vec3::new(0.0, 0.12, 0.0), deg.to_radians(), 0.12).unwrap();
            let eye = Vec3::new(0.0, 0.44, 0.0);
            let base_r = cone_base_radius(cone);
            assert!(base_r > 0.04);
            let surf = cone_surface_point(cone, 0.5, 0.0);
            assert!(surf.y > 0.0 && surf.y < 0.12);
            let lut = build_cone_radial_lut(cone, eye);
            assert!(
                lut[0] > lut[lut.len() - 1],
                "LUT must be strictly decreasing"
            );
            assert!(cone_radial_table_r(cone, eye, base_r * 0.5).is_some());
            let bounds = compute_cone_table_bounds(cone, lut[0]);
            assert!(bounds.span > 2.0 * lut[0]);
            assert!(invert_cone_table_point(cone, &lut, 0.0, 0.0).is_none());
            assert!(invert_cone_table_point(cone, &lut, lut[0] * 2.0, 0.0).is_none());
            let mid_r = 0.5 * (lut[0] + lut[lut.len() - 1]);
            assert!(invert_cone_table_point(cone, &lut, mid_r, 0.0).is_some());

            let max_err = cone_anamorphic_round_trip_max_px_error(cone, eye);
            assert!(
                max_err <= 1.0,
                "cone {deg} deg round-trip max pixel error {max_err} > 1.0"
            );
        }

        // Verify artwork border and bilinear sampler interpolation, clamping, and fallback
        assert_eq!(sample_anamorphic_artwork(0.0, 0.0), [36, 56, 92]);
        let buf: [u8; 16] = [
            0, 0, 0, 255, // (0,0)
            200, 0, 0, 255, // (1,0)
            0, 200, 0, 255, // (0,1)
            200, 200, 100, 255, // (1,1)
        ];
        assert_eq!(sample_table_bilinear(&buf, 2, 0.5, 0.5), [0, 0, 0]);
        assert_eq!(sample_table_bilinear(&buf, 2, 1.5, 1.5), [200, 200, 100]);
        assert_eq!(sample_table_bilinear(&buf, 2, 1.0, 1.0), [100, 100, 25]);
        assert_eq!(sample_table_bilinear(&buf, 2, -5.0, -5.0), [0, 0, 0]);
        assert_eq!(sample_table_bilinear(&[], 2, 1.0, 1.0), [56, 64, 77]);
    }
}
