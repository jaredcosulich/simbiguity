//! Oblique-incidence and Brewster-angle acceptance tests for free-standing
//! soap-film Airy interference via `simbiguity_films::film_reflectance_nm`.

use simbiguity_films::{film_reflectance_nm, SOAP_FILM_IOR};

const LAMBDA_NM: f64 = 550.0;

/// Refracted cosine inside a dielectric film of refractive index `n` for an
/// external air incidence cosine `cos_theta_0` (Snell's law).
fn refracted_cos(n: f64, cos_theta_0: f64) -> f64 {
    let sin2_0 = 1.0 - cos_theta_0 * cos_theta_0;
    let sin2_1 = sin2_0 / (n * n);
    (1.0 - sin2_1).sqrt()
}

/// First-order constructive-interference thickness `λ / (4 n cos θ_t)` (nm)
/// for a free-standing film of index `n` at refracted internal cosine `cos_t`.
fn quarter_wave_thickness_nm(lambda_nm: f64, n: f64, cos_t: f64) -> f64 {
    lambda_nm / (4.0 * n * cos_t)
}

/// Exact Airy bright-band reflectance `4 r² / (1 + r²)²` for a single
/// polarisation with Fresnel amplitude reflection coefficient `r`.
fn airy_peak_reflectance(r: f64) -> f64 {
    let r2 = r * r;
    4.0 * r2 / ((1.0 + r2) * (1.0 + r2))
}

/// External and refracted internal angle cosines `(cos θ_B, cos θ_t)` at
/// Brewster's angle `θ_B = atan(n)` where `θ_t = π/2 − θ_B`.
fn brewster_angles(n: f64) -> (f64, f64) {
    let inv_norm = 1.0 / (1.0 + n * n).sqrt();
    (inv_norm, n * inv_norm)
}

/// Exact unpolarised Airy bright-band reflectance at Brewster's angle
/// (`R_p = 0`), equal to half the s-polarised Airy maximum with
/// `|r_s| = (n² − 1)/(n² + 1)`.
fn brewster_bright_band_reflectance(n: f64) -> f64 {
    let rs = (n * n - 1.0) / (n * n + 1.0);
    0.5 * airy_peak_reflectance(rs)
}

/// Golden-section maximiser over `[lo, hi]`.
fn golden_section_max<F: Fn(f64) -> f64>(f: F, mut lo: f64, mut hi: f64, iters: usize) -> f64 {
    let inv_phi = 0.5 * (5.0_f64.sqrt() - 1.0);
    let mut x1 = hi - inv_phi * (hi - lo);
    let mut x2 = lo + inv_phi * (hi - lo);
    let mut f1 = f(x1);
    let mut f2 = f(x2);
    for _ in 0..iters {
        if f1 < f2 {
            lo = x1;
            x1 = x2;
            f1 = f2;
            x2 = lo + inv_phi * (hi - lo);
            f2 = f(x2);
        } else {
            hi = x2;
            x2 = x1;
            f2 = f1;
            x1 = hi - inv_phi * (hi - lo);
            f1 = f(x1);
        }
    }
    0.5 * (lo + hi)
}

/// At 45° incidence, the first-order bright band thickens to
/// `d = λ / (4 n cos θ_t) = 122.064 nm` (±0.05 nm) for n = 1.33, λ = 550 nm.
#[test]
fn bright_band_thickens_by_one_over_cos_theta_t_at_45_degrees() {
    let cos_0 = core::f64::consts::FRAC_1_SQRT_2;
    let cos_t = refracted_cos(SOAP_FILM_IOR, cos_0);
    let expected = quarter_wave_thickness_nm(LAMBDA_NM, SOAP_FILM_IOR, cos_t);
    assert!(
        (expected - 122.064).abs() < 0.001,
        "analytic 45° bright-band thickness expected ≈ 122.064 nm, got {expected:.6}"
    );

    let peak_d = golden_section_max(
        |d| film_reflectance_nm(LAMBDA_NM, SOAP_FILM_IOR, d, cos_0),
        80.0,
        180.0,
        80,
    );
    assert!(
        (peak_d - expected).abs() <= 0.05 && (peak_d - 122.064).abs() <= 0.05,
        "expected 45° bright-band thickness 122.064 nm ± 0.05 nm (analytic {expected:.6}), got {peak_d:.6}"
    );
}

/// At 45° incidence and `d = λ / (4 n cos θ_t)`, unpolarised Airy reflectance
/// equals `½ (R_s + R_p) = 0.0999142` (±1e-6).
#[test]
fn bright_band_reflectance_at_45_degrees_matches_airy() {
    let n = SOAP_FILM_IOR;
    let cos_0 = core::f64::consts::FRAC_1_SQRT_2;
    let cos_t = refracted_cos(n, cos_0);
    let d_peak = quarter_wave_thickness_nm(LAMBDA_NM, n, cos_t);

    let rs = (cos_0 - n * cos_t) / (cos_0 + n * cos_t);
    let rp = (n * cos_0 - cos_t) / (n * cos_0 + cos_t);
    let expected = 0.5 * (airy_peak_reflectance(rs) + airy_peak_reflectance(rp));
    assert!(
        (expected - 0.099_914_2).abs() < 1e-6,
        "analytic 45° bright-band reflectance expected ≈ 0.0999142, got {expected:.9}"
    );

    let measured = film_reflectance_nm(LAMBDA_NM, n, d_peak, cos_0);
    assert!(
        (measured - expected).abs() <= 1e-6 && (measured - 0.099_914_2).abs() <= 1e-6,
        "expected 45° bright-band reflectance 0.0999142 ± 1e-6 (analytic {expected:.9}), got {measured:.9}"
    );
}

/// At Brewster's angle `θ_B = atan(n)` both interfaces sit at Brewster so
/// `R_p = 0`; the first-order bright band reflects exactly half its s-light:
/// `½ · 4 r_s² / (1 + r_s²)² = 0.132933` (±1e-6) with `|r_s| = (n² − 1)/(n² + 1)`.
#[test]
fn brewster_film_reflects_only_half_its_s_light() {
    let n = SOAP_FILM_IOR;
    let (cos_b, cos_t) = brewster_angles(n);
    let d_peak = quarter_wave_thickness_nm(LAMBDA_NM, n, cos_t);
    let expected = brewster_bright_band_reflectance(n);
    assert!(
        (expected - 0.132_933).abs() < 1e-6,
        "analytic Brewster bright-band reflectance expected ≈ 0.132933, got {expected:.9}"
    );

    let measured = film_reflectance_nm(LAMBDA_NM, n, d_peak, cos_b);
    assert!(
        (measured - expected).abs() <= 1e-6 && (measured - 0.132_933).abs() <= 1e-6,
        "expected Brewster reflectance 0.132933 ± 1e-6 (analytic {expected:.9}), got {measured:.9}"
    );
}

/// At Brewster's angle `θ_B = atan(n)`, the first-order bright-band maximiser
/// sits at `d = λ / (4 n cos θ_t) = 129.346 nm` (±0.05 nm), with `cos θ_t = sin θ_B`.
#[test]
fn brewster_bright_band_sits_at_the_refracted_quarter_wave() {
    let n = SOAP_FILM_IOR;
    let (cos_b, cos_t) = brewster_angles(n);
    let expected = quarter_wave_thickness_nm(LAMBDA_NM, n, cos_t);
    assert!(
        (expected - 129.346).abs() < 0.001,
        "analytic Brewster bright-band thickness expected ≈ 129.346 nm, got {expected:.6}"
    );

    let peak_d = golden_section_max(
        |d| film_reflectance_nm(LAMBDA_NM, n, d, cos_b),
        80.0,
        180.0,
        80,
    );
    assert!(
        (peak_d - expected).abs() <= 0.05 && (peak_d - 129.346).abs() <= 0.05,
        "expected Brewster bright-band thickness 129.346 nm ± 0.05 nm (analytic {expected:.6}), got {peak_d:.6}"
    );
}

/// At Brewster's angle, the third-order odd quarter-wave film
/// `d = 3 λ / (4 n cos θ_t) = 388.038 nm` matches the exact first-order
/// brightness `0.132933` (±1e-6).
#[test]
fn brewster_band_is_the_same_brightness_for_every_odd_order() {
    let n = SOAP_FILM_IOR;
    let (cos_b, cos_t) = brewster_angles(n);
    let d_first = quarter_wave_thickness_nm(LAMBDA_NM, n, cos_t);
    let d_third = 3.0 * d_first;
    let expected = brewster_bright_band_reflectance(n);

    let r_first = film_reflectance_nm(LAMBDA_NM, n, d_first, cos_b);
    let r_third = film_reflectance_nm(LAMBDA_NM, n, d_third, cos_b);
    assert!(
        (r_third - expected).abs() <= 1e-6
            && (r_third - 0.132_933).abs() <= 1e-6
            && (r_third - r_first).abs() <= 1e-12,
        "expected third-order Brewster reflectance 0.132933 ± 1e-6 (first={r_first:.9}, analytic={expected:.9}), got {r_third:.9}"
    );
}

/// At Brewster's angle, a full-wave optical-path film
/// `d = 2 λ / (4 n cos θ_t) = 258.692 nm` reflects zero (`≤ 1e-9`).
#[test]
fn full_wave_film_is_dark_at_brewster() {
    let n = SOAP_FILM_IOR;
    let (cos_b, cos_t) = brewster_angles(n);
    let d_full = 2.0 * quarter_wave_thickness_nm(LAMBDA_NM, n, cos_t);

    let r_full = film_reflectance_nm(LAMBDA_NM, n, d_full, cos_b);
    assert!(
        (0.0..=1e-9).contains(&r_full),
        "expected full-wave Brewster reflectance ≤ 1e-9, got {r_full:.3e}"
    );
}
