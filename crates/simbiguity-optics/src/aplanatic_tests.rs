//! Acceptance tests for the aplanatic points of a refracting glass sphere.
//!
//! A point source at distance `R / n` behind the centre of a glass sphere of
//! radius `R` and refractive index `n` (exiting into air, `n_after = 1`)
//! refracts out of the far hemisphere so that every exiting ray back-extends
//! to the single virtual image at distance `n · R` behind the centre — with
//! zero spherical aberration at every launch angle — and obeys Abbe's sine
//! condition `sin u' = sin u / n` exactly.

use simbiguity_math::Vec2;

use crate::trace::{axis_crossing, trace_surface, ExactRay, Surface};

const R_MM: f64 = 10.0;
const R_M: f64 = R_MM * 1e-3;
const N_GLASS: f64 = 1.5;

fn exit_surface() -> Surface {
    Surface {
        z: R_M,
        radius: -R_M,
        n_before: N_GLASS,
        n_after: 1.0,
    }
}

fn trace_from(source_z_m: f64, angle_deg: f64) -> ExactRay {
    let u = angle_deg.to_radians();
    let ray = ExactRay {
        origin: Vec2::new(source_z_m, 0.0),
        direction: Vec2::new(u.cos(), u.sin()),
    };
    trace_surface(ray, &exit_surface())
        .unwrap_or_else(|err| panic!("ray at {angle_deg}° failed to trace: {err:?}"))
}

fn exit_ray(angle_deg: f64) -> ExactRay {
    trace_from(-R_M / N_GLASS, angle_deg)
}

fn crossing_mm(ray: ExactRay) -> f64 {
    axis_crossing(ray).expect("non-axial ray should cross the optical axis") * 1e3
}

fn assert_aplanatic_crossing(angle_deg: f64, expected_mm: f64, tol_mm: f64) {
    let z_mm = crossing_mm(exit_ray(angle_deg));
    let err_mm = (z_mm - expected_mm).abs();
    assert!(
        err_mm <= tol_mm,
        "at {angle_deg}°, virtual crossing z = {z_mm:.12} mm, expected {expected_mm:.6} mm \
         (error {err_mm:.3e} mm > {tol_mm:.1e} mm)"
    );
}

/// Verifies that a 5° near-axis ray launched from the internal aplanatic
/// point (-R/n, 0) back-extends to the virtual image at -n·R = -15.0 mm.
#[test]
fn aplanatic_rays_at_five_degrees_appear_from_n_times_r() {
    assert_aplanatic_crossing(5.0, -15.0, 1e-9);
}

/// Verifies that a 30° intermediate-angle ray from (-R/n, 0) still images
/// to -n·R = -15.0 mm with zero spherical aberration.
#[test]
fn aplanatic_rays_at_thirty_degrees_appear_from_n_times_r() {
    assert_aplanatic_crossing(30.0, -15.0, 1e-9);
}

/// Verifies that a 60° wide-angle ray from (-R/n, 0) images to -15.0 mm,
/// distinguishing exact aplanatic refraction from paraxial-only accuracy.
#[test]
fn aplanatic_rays_at_sixty_degrees_appear_from_n_times_r() {
    assert_aplanatic_crossing(60.0, -15.0, 1e-9);
}

/// Verifies that an 85° steep ray approaching the 41.81° critical angle
/// still exits cleanly and back-extends to -15.0 mm without spherical aberration.
#[test]
fn aplanatic_rays_at_eighty_five_degrees_appear_from_n_times_r() {
    assert_aplanatic_crossing(85.0, -15.0, 1e-9);
}

/// Verifies Abbe's sine condition sin u' / sin u = 1 / n across all four
/// launch angles (5°, 30°, 60°, 85°), confirming coma-free magnification.
#[test]
fn aplanatic_exit_slopes_obey_the_sine_condition() {
    let expected_ratio = 1.0 / N_GLASS;
    let tol = 1e-12;
    // Closed-form 1/n = 2/3 rounds to 0.666667 at 6 decimal places.
    assert!((expected_ratio - 0.666667).abs() <= 5e-7);
    for angle_deg in [5.0_f64, 30.0, 60.0, 85.0] {
        let sin_u = angle_deg.to_radians().sin();
        let sin_u_prime = exit_ray(angle_deg).direction.y;
        let ratio = sin_u_prime / sin_u;
        let err = (ratio - expected_ratio).abs();
        assert!(
            err <= tol,
            "at {angle_deg}°, sin u'/sin u = {ratio:.15}, expected {expected_ratio:.15} \
             (error {err:.3e} > {tol:.1e})"
        );
    }
}

/// Verifies that moving the source to the symmetric mirror point (+R/n, 0)
/// breaks aplanatism and introduces > 1 mm (~1.19 mm) of longitudinal spread
/// between 5° and 60° rays.
#[test]
fn mirror_point_is_not_aplanatic() {
    let z_5_mm = crossing_mm(trace_from(R_M / N_GLASS, 5.0));
    let z_60_mm = crossing_mm(trace_from(R_M / N_GLASS, 60.0));
    let spread_mm = (z_60_mm - z_5_mm).abs();
    assert!(
        spread_mm > 1.0 && (spread_mm - 1.19).abs() <= 0.05,
        "expected +R/n mirror source spread ~1.19 ± 0.05 mm (> 1 mm), got {spread_mm:.6} mm \
         (5° -> {z_5_mm:.6} mm, 60° -> {z_60_mm:.6} mm)"
    );
}
