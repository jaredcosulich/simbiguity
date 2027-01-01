//! Spherical aberration: how much edge rays fall short of the paraxial focus,
//! third-order (Seidel) aberration theory, and the best-form singlet shape.
//!
//! Real spherical surfaces bend marginal rays more strongly than the paraxial
//! approximation predicts, so a collimated beam at height `h` crosses the axis
//! short of the paraxial back focus by the *longitudinal spherical aberration*
//! ([`longitudinal_spherical_aberration`]). For small apertures this approaches
//! the thin-lens third-order (Seidel) limit
//! ([`seidel_spherical_coefficient`]), whose minimum over the lens shape factor
//! gives the classical best-form singlet ([`best_form_radii`]).

use simbiguity_math::{float, Vec2};

use crate::error::{nonzero, positive, OpticsError};
use crate::ray_matrix::RayMatrix;
use crate::trace::{axis_crossing, trace, ExactRay, Surface};

/// Validates a sequence of optical surfaces and multiplies their paraxial
/// [`RayMatrix`] chain, returning `(system_matrix, last_surface_z)`.
fn paraxial_matrix_for_surfaces(surfaces: &[Surface]) -> Result<(RayMatrix, f64), OpticsError> {
    let mut matrix = RayMatrix::IDENTITY;
    let mut prev_z: Option<f64> = None;

    for surface in surfaces {
        if !surface.z.is_finite() {
            return Err(OpticsError::InvalidParameter("surface position"));
        }
        positive(surface.n_before, "refractive index")?;
        positive(surface.n_after, "refractive index")?;
        if !surface.radius.is_infinite() {
            nonzero(surface.radius, "surface radius")?;
        }
        if let Some(pz) = prev_z {
            let gap = surface.z - pz;
            if gap < 0.0 {
                return Err(OpticsError::InvalidParameter("surface order"));
            }
            matrix = RayMatrix::gap(gap).then_after(matrix);
        }
        matrix = RayMatrix::surface(surface.n_before, surface.n_after, surface.radius)
            .then_after(matrix);
        prev_z = Some(surface.z);
    }

    let last_z = prev_z.ok_or(OpticsError::ImageAtInfinity)?;
    Ok((matrix, last_z))
}

/// Longitudinal spherical aberration (metres) of an optical system for a
/// collimated ray arriving parallel to the axis at height `h` (metres):
/// the paraxial back focus from a [`RayMatrix`] built from `surfaces` minus
/// the exact axial crossing from [`trace`] and [`axis_crossing`].
///
/// Positive values mean the marginal ray crosses the axis closer to the lens
/// than the paraxial focus (undercorrected spherical aberration, as in a
/// converging spherical singlet).
pub fn longitudinal_spherical_aberration(surfaces: &[Surface], h: f64) -> Result<f64, OpticsError> {
    let h = nonzero(h, "ray height")?;
    let (matrix, last_z) = paraxial_matrix_for_surfaces(surfaces)?;
    let first = surfaces.first().ok_or(OpticsError::ImageAtInfinity)?;
    let paraxial_focus = last_z + matrix.back_focal_distance()?;

    let clearance = if first.radius.is_finite() {
        float::abs(first.radius)
    } else {
        0.0
    };
    let incoming = ExactRay {
        origin: Vec2::new(first.z - clearance - 1.0, h),
        direction: Vec2::new(1.0, 0.0),
    };
    let exiting = trace(incoming, surfaces)?;
    let marginal_focus = axis_crossing(exiting).ok_or(OpticsError::ImageAtInfinity)?;
    Ok(paraxial_focus - marginal_focus)
}

/// Third-order (Seidel) thin-lens longitudinal spherical aberration
/// coefficient `LSA / h²` (m⁻¹) for a lens of refractive index `n`, focal
/// length `focal_length` (metres), Coddington shape factor
/// `shape_q = (r₂ + r₁) / (r₂ − r₁)` and position factor `position_p`
/// (`−1` for an object at infinity):
///
/// ```text
/// LSA / h² = 1 / (8 f n (n − 1)) ·
///     [ (n + 2)/(n − 1) · q² + 4(n + 1) · p · q + (3n + 2)(n − 1) · p² + n³/(n − 1) ]
/// ```
///
/// Multiplying by `h²` (m²) gives the third-order longitudinal spherical
/// aberration in metres (Hecht, *Optics*, 5th ed., §6.3.1; Smith, *Modern
/// Optical Engineering*, 4th ed., ch. 6).
pub fn seidel_spherical_coefficient(
    n: f64,
    focal_length: f64,
    shape_q: f64,
    position_p: f64,
) -> f64 {
    let nm1 = n - 1.0;
    let bracket = ((n + 2.0) / nm1) * shape_q * shape_q
        + 4.0 * (n + 1.0) * position_p * shape_q
        + (3.0 * n + 2.0) * nm1 * position_p * position_p
        + (n * n * n) / nm1;
    bracket / (8.0 * focal_length * n * nm1)
}

/// Optimal Coddington shape factor `q_opt = 2(n² − 1) / (n + 2)` minimizing
/// third-order spherical aberration for a thin singlet imaging a distant
/// object (`p = −1`).
pub fn best_form_shape_q(n: f64) -> f64 {
    2.0 * (n * n - 1.0) / (n + 2.0)
}

/// Surface radii `(r₁, r₂)` (metres) of the thin-lens best-form singlet with
/// refractive index `n` and focal length `focal_length` (metres) for a
/// distant object (`p = −1`).
///
/// Uses [`best_form_shape_q`] together with the thin-lens maker's equation
/// `1/f = (n − 1)(1/r₁ − 1/r₂)`.
pub fn best_form_radii(n: f64, focal_length: f64) -> (f64, f64) {
    let q_opt = best_form_shape_q(n);
    let scale = 2.0 * (n - 1.0) * focal_length;
    let r1 = scale / (1.0 + q_opt);
    let r2 = if float::abs(q_opt - 1.0) < 1e-15 {
        f64::INFINITY
    } else {
        scale / (q_opt - 1.0)
    };
    (r1, r2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lens::lensmaker;

    const N: f64 = 1.5;
    const R: f64 = 0.05;
    const T: f64 = 0.005;
    const F: f64 = 0.1;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    fn flat_first_surfaces() -> [Surface; 2] {
        [
            Surface {
                z: 0.0,
                radius: f64::INFINITY,
                n_before: 1.0,
                n_after: N,
            },
            Surface {
                z: T,
                radius: -R,
                n_before: N,
                n_after: 1.0,
            },
        ]
    }

    fn curved_first_surfaces() -> [Surface; 2] {
        [
            Surface {
                z: 0.0,
                radius: R,
                n_before: 1.0,
                n_after: N,
            },
            Surface {
                z: T,
                radius: f64::INFINITY,
                n_before: N,
                n_after: 1.0,
            },
        ]
    }

    fn flat_first_closed_form_crossing(h: f64) -> f64 {
        let z_c = T - R;
        let theta1 = (h / R).asin();
        let theta2 = (N * h / R).asin();
        z_c + (R * R - h * h).sqrt() + h / (theta2 - theta1).tan()
    }

    fn curved_first_two_surface_crossing(h: f64) -> f64 {
        let z1 = R - (R * R - h * h).sqrt();
        let theta1 = (h / R).asin();
        let theta1_prime = (h / (N * R)).asin();
        let alpha = theta1 - theta1_prime;
        let y2 = h - (T - z1) * alpha.tan();
        let theta2_prime = (N * alpha.sin()).asin();
        T + y2 / theta2_prime.tan()
    }

    /// Pins the exact flat-first marginal ray crossing at h = 15 mm against the
    /// single-surface closed form (94.4362 mm within 1e-6 mm) so large-angle
    /// Snell refraction cannot drift undetected.
    #[test]
    fn flat_first_marginal_ray_crosses_at_closed_form_point() {
        let h = 0.015;
        let surfaces = flat_first_surfaces();
        let ray = ExactRay {
            origin: Vec2::new(-0.1, h),
            direction: Vec2::new(1.0, 0.0),
        };
        let crossing = axis_crossing(trace(ray, &surfaces).unwrap()).unwrap();
        let closed_form = flat_first_closed_form_crossing(h);

        assert!(
            close(closed_form * 1000.0, 94.4362, 1e-4),
            "closed form {closed_form}"
        );
        assert!(
            close(crossing, closed_form, 1e-9),
            "crossing {:.9} m vs closed form {:.9} m",
            crossing,
            closed_form
        );
    }

    /// Verifies flat-first longitudinal spherical aberration at h = 10 mm matches
    /// paraxial focus (105.0000 mm) minus the exact closed-form crossing (4.5820 mm
    /// within 1e-6 mm).
    #[test]
    fn flat_first_lsa_at_10_mm_matches_closed_form() {
        let h = 0.010;
        let lsa = longitudinal_spherical_aberration(&flat_first_surfaces(), h).unwrap();
        let paraxial_focus = T + R / (N - 1.0);
        let expected_lsa = paraxial_focus - flat_first_closed_form_crossing(h);

        assert!(close(paraxial_focus, 0.105, 1e-12));
        assert!(close(expected_lsa * 1000.0, 4.5820, 1e-4));
        assert!(
            close(lsa, expected_lsa, 1e-9),
            "lsa {:.9} m vs expected {:.9} m",
            lsa,
            expected_lsa
        );
    }

    /// Verifies curved-first longitudinal spherical aberration at h = 10 mm
    /// against an independent two-surface closed-form Snell reference (1.1709 mm
    /// within 1e-6 mm).
    #[test]
    fn curved_first_lsa_at_10_mm_matches_two_surface_reference() {
        let h = 0.010;
        let lsa = longitudinal_spherical_aberration(&curved_first_surfaces(), h).unwrap();
        let paraxial_focus = R / (N - 1.0) + T * (1.0 - 1.0 / N);
        let expected_lsa = paraxial_focus - curved_first_two_surface_crossing(h);

        assert!(close(expected_lsa * 1000.0, 1.1709, 1e-4));
        assert!(
            close(lsa, expected_lsa, 1e-9),
            "lsa {:.9} m vs expected {:.9} m",
            lsa,
            expected_lsa
        );
    }

    /// Checks that the small-aperture (h = 2 mm) flat-first LSA/h^2 matches the
    /// third-order Seidel thin-lens prediction of 45.000 m^-1 within 0.5%.
    #[test]
    fn flat_first_small_aperture_lsa_matches_seidel() {
        let h = 0.002;
        let lsa = longitudinal_spherical_aberration(&flat_first_surfaces(), h).unwrap();
        let measured_coeff = lsa / (h * h);
        let seidel = seidel_spherical_coefficient(N, F, -1.0, -1.0);

        assert!(close(seidel, 45.0, 1e-12), "seidel = {seidel}");
        let rel_err = (measured_coeff - seidel).abs() / seidel;
        assert!(
            rel_err <= 0.005,
            "measured {measured_coeff} vs seidel {seidel} (rel_err={rel_err})"
        );
    }

    /// Checks that the small-aperture (h = 2 mm) curved-first LSA/h^2 matches
    /// the third-order Seidel thin-lens prediction of 11.667 m^-1 within 1.5%.
    #[test]
    fn curved_first_small_aperture_lsa_matches_seidel() {
        let h = 0.002;
        let lsa = longitudinal_spherical_aberration(&curved_first_surfaces(), h).unwrap();
        let measured_coeff = lsa / (h * h);
        let seidel = seidel_spherical_coefficient(N, F, 1.0, -1.0);

        assert!(close(seidel, 35.0 / 3.0, 1e-12), "seidel = {seidel}");
        assert!(
            close(measured_coeff, 11.667, 11.667 * 0.015),
            "measured {measured_coeff} vs plan target 11.667 (seidel {seidel})"
        );
        let rel_err = (measured_coeff - seidel).abs() / seidel;
        assert!(
            rel_err <= 0.015,
            "measured {measured_coeff} vs seidel {seidel} (rel_err={rel_err})"
        );
    }

    /// Confirms flipping the plano-convex lens from flat-first to curved-first
    /// reduces small-aperture spherical aberration by the Seidel 27/7 (~3.857) ratio.
    #[test]
    fn turning_the_lens_round_cuts_aberration_by_seidel_ratio() {
        let h = 0.002;
        let flat_lsa = longitudinal_spherical_aberration(&flat_first_surfaces(), h).unwrap();
        let curved_lsa = longitudinal_spherical_aberration(&curved_first_surfaces(), h).unwrap();
        let ratio = flat_lsa / curved_lsa;
        let expected_ratio = seidel_spherical_coefficient(N, F, -1.0, -1.0)
            / seidel_spherical_coefficient(N, F, 1.0, -1.0);

        assert!(close(expected_ratio, 27.0 / 7.0, 1e-12));
        assert!(
            close(ratio, 3.857, 3.857 * 0.02),
            "ratio {ratio} vs plan target 3.857 (expected {expected_ratio})"
        );
        let rel_err = (ratio - expected_ratio).abs() / expected_ratio;
        assert!(
            rel_err <= 0.02,
            "ratio {ratio} vs expected {expected_ratio} (rel_err={rel_err})"
        );
    }

    /// Verifies the best-form singlet (r1 = 58.33 mm, r2 = -350 mm) matches the
    /// Seidel minimum of 10.714 m^-1 within 3% and beats the curved-first lens.
    #[test]
    fn best_form_singlet_has_least_aberration() {
        let h = 0.002;
        let (r1, r2) = best_form_radii(N, F);
        assert!(close(r1 * 1000.0, 58.333333, 1e-4), "r1 = {r1}");
        assert!(close(r2 * 1000.0, -350.0, 1e-4), "r2 = {r2}");

        let best_surfaces = [
            Surface {
                z: 0.0,
                radius: r1,
                n_before: 1.0,
                n_after: N,
            },
            Surface {
                z: T,
                radius: r2,
                n_before: N,
                n_after: 1.0,
            },
        ];
        let best_lsa = longitudinal_spherical_aberration(&best_surfaces, h).unwrap();
        let curved_lsa = longitudinal_spherical_aberration(&curved_first_surfaces(), h).unwrap();
        let measured_coeff = best_lsa / (h * h);
        let q_opt = best_form_shape_q(N);
        let seidel = seidel_spherical_coefficient(N, F, q_opt, -1.0);

        assert!(close(seidel, 75.0 / 7.0, 1e-12), "seidel = {seidel}");
        assert!(
            close(measured_coeff, 10.714, 10.714 * 0.03),
            "measured {measured_coeff} vs plan target 10.714 (seidel {seidel})"
        );
        let rel_err = (measured_coeff - seidel).abs() / seidel;
        assert!(
            rel_err <= 0.03,
            "measured {measured_coeff} vs seidel {seidel} (rel_err={rel_err})"
        );
        assert!(
            best_lsa < curved_lsa,
            "best-form LSA {best_lsa} must be smaller than curved-first {curved_lsa}"
        );
    }

    /// Checks Seidel coefficient invariants: symmetry under (q, p) -> (-q, -p),
    /// global minimum at q_opt = -2(n^2 - 1)p/(n + 2), and strict positivity for n > 1.
    #[test]
    fn seidel_coefficient_symmetry_minimum_and_positivity() {
        for &n in &[1.333, 1.5, 1.75, 2.0] {
            for &p in &[-1.0, -0.5, 0.0, 0.4, 1.0] {
                let q_opt = -2.0 * (n * n - 1.0) * p / (n + 2.0);
                let min_val = seidel_spherical_coefficient(n, F, q_opt, p);
                assert!(min_val > 0.0, "expected positive minimum for n={n}, p={p}");

                for &dq in &[-2.0, -0.5, -0.05, 0.05, 0.5, 2.0] {
                    let q = q_opt + dq;
                    let val = seidel_spherical_coefficient(n, F, q, p);
                    let mirrored = seidel_spherical_coefficient(n, F, -q, -p);
                    assert!(
                        close(val, mirrored, 1e-12),
                        "symmetry failed: {val} vs {mirrored}"
                    );
                    assert!(
                        val > min_val,
                        "expected minimum at q_opt={q_opt}: val({q})={val} <= {min_val}"
                    );
                }
            }
        }
    }

    /// Verifies best_form_shape_q and best_form_radii reproduce the requested focal
    /// length via lensmaker and return an infinite rear radius when q_opt = 1.
    #[test]
    fn best_form_radii_satisfies_lensmaker_and_plano_edge_case() {
        for &(n, f) in &[(1.5, 0.1), (1.6, 0.05), (1.333, 0.25)] {
            let (r1, r2) = best_form_radii(n, f);
            let q = (r2 + r1) / (r2 - r1);
            assert!(close(q, best_form_shape_q(n), 1e-12));
            let thin_f = lensmaker(n, r1, r2, 0.0).unwrap();
            assert!(close(thin_f, f, 1e-12), "lensmaker {thin_f} vs {f}");
        }

        // At n = (1 + sqrt(33)) / 4, q_opt == 1 so the best-form singlet is plano-convex.
        let n_plano = (1.0 + 33.0_f64.sqrt()) / 4.0;
        assert!(close(best_form_shape_q(n_plano), 1.0, 1e-14));
        let (r1, r2) = best_form_radii(n_plano, F);
        assert!(r2.is_infinite(), "expected flat rear face, got r2={r2}");
        assert!(close(r1, (n_plano - 1.0) * F, 1e-12));
    }

    /// Exercises error paths of longitudinal_spherical_aberration: zero/NaN height,
    /// empty system, invalid surface parameters, reversed surface order, and ray miss.
    #[test]
    fn longitudinal_spherical_aberration_rejects_invalid_inputs() {
        let lens = flat_first_surfaces();
        assert!(matches!(
            longitudinal_spherical_aberration(&lens, 0.0),
            Err(OpticsError::InvalidParameter("ray height"))
        ));
        assert!(matches!(
            longitudinal_spherical_aberration(&lens, f64::NAN),
            Err(OpticsError::InvalidParameter("ray height"))
        ));
        assert_eq!(
            longitudinal_spherical_aberration(&[], 0.01),
            Err(OpticsError::ImageAtInfinity)
        );
        assert!(matches!(
            longitudinal_spherical_aberration(
                &[Surface {
                    z: f64::NAN,
                    radius: 0.05,
                    n_before: 1.0,
                    n_after: 1.5,
                }],
                0.01
            ),
            Err(OpticsError::InvalidParameter("surface position"))
        ));
        assert!(matches!(
            longitudinal_spherical_aberration(
                &[Surface {
                    z: 0.0,
                    radius: 0.0,
                    n_before: 1.0,
                    n_after: 1.5,
                }],
                0.01
            ),
            Err(OpticsError::InvalidParameter("surface radius"))
        ));
        assert!(matches!(
            longitudinal_spherical_aberration(
                &[
                    Surface {
                        z: 0.01,
                        radius: f64::INFINITY,
                        n_before: 1.0,
                        n_after: 1.5,
                    },
                    Surface {
                        z: 0.0,
                        radius: -0.05,
                        n_before: 1.5,
                        n_after: 1.0,
                    },
                ],
                0.01
            ),
            Err(OpticsError::InvalidParameter("surface order"))
        ));
        // Ray height larger than the sphere radius misses the curved surface.
        assert_eq!(
            longitudinal_spherical_aberration(&lens, 0.06),
            Err(OpticsError::RayMissed)
        );
    }
}
