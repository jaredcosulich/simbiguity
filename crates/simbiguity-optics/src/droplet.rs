//! Descartes' rainbow: exact meridional ray tracing through a spherical
//! raindrop.
//!
//! A sunlight ray entering a spherical drop of refractive index `n` at
//! normalised impact parameter `b / R = sin i` refracts to `sin r = sin i / n`,
//! bounces `k` times inside the drop, and refracts back into air. Its total
//! deviation is
//!
//! ```text
//! D_k(i) = k · 180° + 2 i − 2(k + 1) r
//! ```
//!
//! Rays crowd together at the minimum deviation `cos² i = (n² − 1) / (k(k + 2))`,
//! creating the bright primary rainbow (`k = 1`, red 42.37° outside blue 41.07°),
//! the fainter colour-reversed secondary bow (`k = 2`, red 50.37° inside blue
//! 52.71°), and Alexander's dark band between them.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::{float, Vec2};

use crate::error::OpticsError;
use crate::trace::{reflect_direction, refract_direction, trace_surface, ExactRay, Surface};

/// Complete meridional ray path through a unit raindrop centred at the origin.
#[derive(Debug, Clone, PartialEq)]
pub struct DropletRay {
    /// Hit points `(z, y)` on the unit sphere in order: entry, each internal
    /// reflection, and exit.
    pub vertices: Vec<Vec2>,
    /// Unit direction `(dz, dy)` of the ray leaving the droplet into air.
    pub exit_direction: Vec2,
    /// Total unwrapped clockwise deviation from the incoming `+z` direction,
    /// in degrees.
    pub deviation_deg: f64,
}

fn validate_refractive_index(n: f64) -> Result<(), OpticsError> {
    if n.is_finite() && n > 1.0 {
        Ok(())
    } else {
        Err(OpticsError::InvalidParameter("refractive index"))
    }
}

fn validate_impact(impact: f64) -> Result<(), OpticsError> {
    if !impact.is_finite() || impact < 0.0 {
        return Err(OpticsError::InvalidParameter("impact parameter"));
    }
    if impact >= 1.0 {
        return Err(OpticsError::RayMissed);
    }
    Ok(())
}

/// Advances a ray on the unit sphere (centred at the origin) along its inward
/// unit direction to the far crossing on the sphere.
fn step_inside_unit_sphere(origin: Vec2, direction: Vec2) -> Result<Vec2, OpticsError> {
    let b = origin.dot(direction);
    let disc = b * b - (origin.dot(origin) - 1.0);
    if disc < 0.0 {
        return Err(OpticsError::RayMissed);
    }
    let t = -b + float::sqrt(disc);
    if t <= 0.0 {
        return Err(OpticsError::RayMissed);
    }
    Ok(origin + direction * t)
}

/// Clockwise turning angle in `[0, π]` radians from unit direction `from` to
/// `to`. Normalises `-0.0` so an exact 180° reversal (`impact = 0`) yields `+π`.
fn clockwise_turn_rad(from: Vec2, to: Vec2) -> f64 {
    let raw_sin = -(from.x * to.y - from.y * to.x);
    let sin_t = if raw_sin == 0.0 { 0.0 } else { raw_sin };
    float::atan2(sin_t, from.dot(to))
}

/// Unit inward normal at point `pos` on the unit sphere centred at the origin.
fn inward_unit_normal(pos: Vec2) -> Result<Vec2, OpticsError> {
    (pos * -1.0)
        .normalize()
        .ok_or(OpticsError::InvalidParameter("surface normal"))
}

fn trace_droplet_core(
    impact: f64,
    n: f64,
    internal_reflections: u32,
    mut on_vertex: impl FnMut(Vec2),
) -> Result<(Vec2, f64), OpticsError> {
    validate_refractive_index(n)?;
    validate_impact(impact)?;

    let entry_surface = Surface {
        z: -1.0,
        radius: 1.0,
        n_before: 1.0,
        n_after: n,
    };
    let incoming = ExactRay {
        origin: Vec2::new(-2.0, impact),
        direction: Vec2::new(1.0, 0.0),
    };
    let entered = trace_surface(incoming, &entry_surface)?;
    let mut pos = entered.origin;
    let mut dir = entered.direction;
    let mut turn_rad = clockwise_turn_rad(incoming.direction, dir);
    on_vertex(pos);

    for _ in 0..internal_reflections {
        pos = step_inside_unit_sphere(pos, dir)?;
        let n_in = inward_unit_normal(pos)?;
        let next_dir = reflect_direction(dir, n_in)
            .normalize()
            .ok_or(OpticsError::InvalidParameter("ray direction"))?;
        turn_rad += clockwise_turn_rad(dir, next_dir);
        dir = next_dir;
        on_vertex(pos);
    }

    pos = step_inside_unit_sphere(pos, dir)?;
    let n_in = inward_unit_normal(pos)?;
    let exit_dir = refract_direction(dir, n_in, n)?;
    turn_rad += clockwise_turn_rad(dir, exit_dir);
    on_vertex(pos);

    Ok((exit_dir, turn_rad.to_degrees()))
}

/// Traces a parallel sunlight ray arriving along `+z` at normalised height
/// `impact` (`b / R ∈ [0, 1)`) through a unit spherical droplet of refractive
/// index `n > 1` with `internal_reflections` bounces, returning the total
/// unwrapped deviation in degrees.
///
/// Reuses [`trace_surface`] for entry and the shared vector Snell/reflection
/// helpers in [`mod@crate::trace`] for every internal chord and exit.
pub fn trace_droplet(impact: f64, n: f64, internal_reflections: u32) -> Result<f64, OpticsError> {
    let (_, dev_deg) = trace_droplet_core(impact, n, internal_reflections, |_| {})?;
    Ok(dev_deg)
}

/// Traces a meridional ray through a unit spherical droplet and returns its
/// full sequence of sphere hit points, exit unit direction, and total deviation
/// in degrees.
pub fn trace_droplet_ray(
    impact: f64,
    n: f64,
    internal_reflections: u32,
) -> Result<DropletRay, OpticsError> {
    let mut vertices = Vec::with_capacity(internal_reflections as usize + 2);
    let (exit_direction, deviation_deg) =
        trace_droplet_core(impact, n, internal_reflections, |p| vertices.push(p))?;
    Ok(DropletRay {
        vertices,
        exit_direction,
        deviation_deg,
    })
}

/// Closed-form Descartes deviation `D_k(b) = k·180° + 2i − 2(k + 1)r` in
/// degrees for impact parameter `impact = sin i ∈ [0, 1)`, refractive index
/// `n > 1`, and `internal_reflections = k`.
pub fn descartes_deviation(
    impact: f64,
    n: f64,
    internal_reflections: u32,
) -> Result<f64, OpticsError> {
    validate_refractive_index(n)?;
    validate_impact(impact)?;
    let i = float::asin(impact);
    let r = float::asin(impact / n);
    let k = internal_reflections as f64;
    Ok(k * 180.0 + (2.0 * i - 2.0 * (k + 1.0) * r).to_degrees())
}

/// Angle in degrees from the antisolar point (`0°` straight back toward the
/// sun, `180°` forward) corresponding to a total ray `deviation_deg`.
pub fn antisolar_angle_deg(deviation_deg: f64) -> f64 {
    let wrapped = deviation_deg - 360.0 * float::floor(deviation_deg / 360.0);
    float::abs(180.0 - wrapped)
}

/// Normalised impact parameter `b / R = sin i` at Descartes' minimum deviation
/// `cos² i = (n² − 1) / (k(k + 2))` for `internal_reflections = k ≥ 1`.
pub fn rainbow_impact(n: f64, internal_reflections: u32) -> Result<f64, OpticsError> {
    validate_refractive_index(n)?;
    if internal_reflections == 0 {
        return Err(OpticsError::InvalidParameter("internal reflections"));
    }
    let k = internal_reflections as f64;
    let cos2_i = (n * n - 1.0) / (k * (k + 2.0));
    if cos2_i >= 1.0 {
        return Err(OpticsError::InvalidParameter("refractive index"));
    }
    Ok(float::sqrt(1.0 - cos2_i))
}

/// Closed-form Descartes rainbow angle in degrees from the antisolar point
/// (`θ₁ = 180° − D₁,min` for the primary bow, `θ₂ = D₂,min − 180°` for the
/// secondary bow) for refractive index `n` and `internal_reflections = k ≥ 1`.
pub fn rainbow_angle(n: f64, internal_reflections: u32) -> Result<f64, OpticsError> {
    let impact = rainbow_impact(n, internal_reflections)?;
    let dev = descartes_deviation(impact, n, internal_reflections)?;
    Ok(antisolar_angle_deg(dev))
}

/// Validates `bin_deg` and returns the number of bins spanning `[0°, 180°]`.
fn histogram_bin_count(bin_deg: f64) -> Result<usize, OpticsError> {
    if !bin_deg.is_finite() || bin_deg <= 0.0 || bin_deg > 180.0 {
        return Err(OpticsError::InvalidParameter("bin width"));
    }
    let raw_bins = 180.0 / bin_deg;
    let fl = float::floor(raw_bins);
    Ok((if raw_bins - fl > 1e-12 {
        fl as usize + 1
    } else {
        fl as usize
    })
    .max(1))
}

/// Traces `rays` sunlight rays distributed uniformly in `b²` (uniform
/// illumination across the droplet's circular cross-section) through
/// [`trace_droplet`] and bins their antisolar exit angles over `[0°, 180°]`
/// into bins of width `bin_deg` degrees.
pub fn rainbow_histogram(
    n: f64,
    internal_reflections: u32,
    rays: usize,
    bin_deg: f64,
) -> Result<Vec<u32>, OpticsError> {
    validate_refractive_index(n)?;
    if rays == 0 {
        return Err(OpticsError::InvalidParameter("ray count"));
    }
    let bin_count = histogram_bin_count(bin_deg)?;
    let mut counts = vec![0u32; bin_count];
    let inv_rays = 1.0 / rays as f64;
    for j in 0..rays {
        let b2 = (j as f64 + 0.5) * inv_rays;
        let impact = float::sqrt(b2);
        let dev = trace_droplet(impact, n, internal_reflections)?;
        let theta = antisolar_angle_deg(dev);
        let bin = (float::floor(theta / bin_deg) as usize).min(bin_count - 1);
        if let Some(slot) = counts.get_mut(bin) {
            *slot += 1;
        }
    }
    Ok(counts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// An on-axis sunlight ray (`impact = 0`) hits the droplet straight on,
    /// bounces straight back with `D₁ = 180°` (antisolar angle `0°`), and
    /// returns forward after two internal reflections (`D₂ = 360°`).
    #[test]
    fn center_ray_bounces_straight_back_at_180_degrees() {
        let d1 = trace_droplet(0.0, 4.0 / 3.0, 1).unwrap();
        assert!(close(d1, 180.0, 1e-12), "d1={d1}");
        assert!(close(antisolar_angle_deg(d1), 0.0, 1e-12));

        let d2 = trace_droplet(0.0, 4.0 / 3.0, 2).unwrap();
        assert!(close(d2, 360.0, 1e-12), "d2={d2}");

        let ray = trace_droplet_ray(0.0, 4.0 / 3.0, 1).unwrap();
        assert_eq!(ray.vertices.len(), 3);
        assert!(close(ray.vertices[0].x, -1.0, 1e-12) && close(ray.vertices[0].y, 0.0, 1e-12));
        assert!(close(ray.vertices[1].x, 1.0, 1e-12) && close(ray.vertices[1].y, 0.0, 1e-12));
        assert!(close(ray.vertices[2].x, -1.0, 1e-12) && close(ray.vertices[2].y, 0.0, 1e-12));
        assert!(
            close(ray.exit_direction.x, -1.0, 1e-12) && close(ray.exit_direction.y, 0.0, 1e-12)
        );
    }

    /// Grazing or missing rays (`impact >= 1`) return `RayMissed`, while
    /// negative or non-finite impact parameters are refused as invalid.
    #[test]
    fn impact_at_or_above_one_and_invalid_impacts_are_refused() {
        assert_eq!(trace_droplet(1.0, 1.335, 1), Err(OpticsError::RayMissed));
        assert_eq!(trace_droplet(1.25, 1.335, 1), Err(OpticsError::RayMissed));
        assert_eq!(
            descartes_deviation(1.0, 1.335, 1),
            Err(OpticsError::RayMissed)
        );
        for bad in [-0.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(matches!(
                trace_droplet(bad, 1.335, 1),
                Err(OpticsError::InvalidParameter(_))
            ));
        }
    }

    /// A droplet must be denser than air (`n > 1` and finite); values at or
    /// below 1.0 or non-finite indices are refused across all entry points.
    #[test]
    fn refractive_index_at_or_below_one_is_refused() {
        for bad in [1.0, 0.9, 0.0, -1.33, f64::NAN, f64::INFINITY] {
            assert!(matches!(
                trace_droplet(0.5, bad, 1),
                Err(OpticsError::InvalidParameter(_))
            ));
            assert!(matches!(
                descartes_deviation(0.5, bad, 1),
                Err(OpticsError::InvalidParameter(_))
            ));
            assert!(matches!(
                rainbow_impact(bad, 1),
                Err(OpticsError::InvalidParameter(_))
            ));
            assert!(matches!(
                rainbow_histogram(bad, 1, 100, 1.0),
                Err(OpticsError::InvalidParameter(_))
            ));
        }
    }

    /// `trace_droplet_ray` records `k + 2` unit-circle vertices and a unit exit
    /// direction whose deviation agrees with `trace_droplet` for `k = 0, 1, 2`.
    #[test]
    fn trace_droplet_ray_records_unit_sphere_vertices_and_matches_scalar_trace() {
        for k in 0..=2 {
            let ray = trace_droplet_ray(0.75, 1.335, k).unwrap();
            let scalar = trace_droplet(0.75, 1.335, k).unwrap();
            assert_eq!(ray.vertices.len(), k as usize + 2);
            for v in &ray.vertices {
                assert!(close(v.dot(*v), 1.0, 1e-12), "off unit circle: {v:?}");
            }
            assert!(close(
                ray.exit_direction.dot(ray.exit_direction),
                1.0,
                1e-12
            ));
            assert!(close(ray.deviation_deg, scalar, 1e-12));
        }
    }

    /// Closed-form `rainbow_impact`, `rainbow_angle`, and `antisolar_angle_deg`
    /// match textbook values and reject `k = 0` or indices without a real caustic.
    #[test]
    fn closed_form_rainbow_helpers_compute_angles_and_validate_inputs() {
        assert!(matches!(
            rainbow_impact(1.335, 0),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            rainbow_impact(2.5, 1),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(close(rainbow_impact(1.335, 1).unwrap(), 0.859801, 1e-5));
        assert!(close(rainbow_angle(4.0 / 3.0, 1).unwrap(), 42.0297, 1e-4));
        assert!(close(rainbow_angle(1.335, 2).unwrap(), 51.4136, 1e-4));
        assert!(close(antisolar_angle_deg(138.0), 42.0, 1e-12));
        assert!(close(antisolar_angle_deg(231.0), 51.0, 1e-12));
        assert!(close(antisolar_angle_deg(540.0), 0.0, 1e-12));
    }

    /// `inward_unit_normal` points toward the origin from any sphere hit and
    /// refuses the degenerate origin; `step_inside_unit_sphere` refuses outward rays.
    #[test]
    fn inward_unit_normal_and_inside_chord_handle_valid_and_degenerate_cases() {
        let n_in = inward_unit_normal(Vec2::new(0.6, 0.8)).unwrap();
        assert!(close(n_in.x, -0.6, 1e-12) && close(n_in.y, -0.8, 1e-12));
        assert!(matches!(
            inward_unit_normal(Vec2::new(0.0, 0.0)),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert_eq!(
            step_inside_unit_sphere(Vec2::new(1.0, 0.0), Vec2::new(1.0, 0.0)),
            Err(OpticsError::RayMissed)
        );
        assert_eq!(
            step_inside_unit_sphere(Vec2::new(2.0, 2.0), Vec2::new(0.0, 1.0)),
            Err(OpticsError::RayMissed)
        );
    }

    /// `histogram_bin_count` and `rainbow_histogram` reject invalid counts or
    /// bin widths and conserve the total number of traced rays across all bins.
    #[test]
    fn rainbow_histogram_validates_parameters_and_conserves_rays() {
        assert_eq!(histogram_bin_count(0.25).unwrap(), 720);
        assert_eq!(histogram_bin_count(0.05).unwrap(), 3600);
        assert_eq!(histogram_bin_count(180.0).unwrap(), 1);
        for bad in [0.0, -1.0, 181.0, f64::NAN, f64::INFINITY] {
            assert!(matches!(
                histogram_bin_count(bad),
                Err(OpticsError::InvalidParameter(_))
            ));
        }
        assert!(matches!(
            rainbow_histogram(1.335, 1, 0, 0.5),
            Err(OpticsError::InvalidParameter(_))
        ));
        let hist = rainbow_histogram(1.335, 1, 1_000, 0.5).unwrap();
        assert_eq!(hist.len(), 360);
        assert_eq!(hist.iter().sum::<u32>(), 1_000);
    }
}
