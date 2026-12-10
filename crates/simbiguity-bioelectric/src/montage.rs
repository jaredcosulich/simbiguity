//! Standard scalp electrode layouts on a spherical head.
//!
//! ## Coordinate convention
//! - `+Y` is superior (vertex, Cz).
//! - `+Z` is anterior (nasion / nose).
//! - `+X` is right ear (T4 / A2); `-X` is left ear (T3 / A1).
//!
//! ## Cited 10–20 layout
//! Spherical coordinates follow Jasper (1958) and Oostenveld & Praamstra
//! (2001), *The five percent electrode system for high-resolution EEG and ERP
//! measurements*, Clin. Neurophysiol. 112(4):713–719.

use alloc::vec::Vec;
use core::f64::consts::PI;
use simbiguity_math::{float, Vec3};

use crate::error::BioelectricError;

/// A named scalp electrode at a 3D position (in metres) on the head sphere.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Electrode {
    /// Standard international 10–20 label (e.g. `"Cz"`, `"Fp1"`, `"O2"`).
    pub name: &'static str,
    /// 3D coordinates on the head surface (m).
    pub position: Vec3,
}

/// Spherical angles `(name, polar_deg_from_cz, azimuth_deg_clockwise_from_nose)`
/// for the 19 standard international 10–20 scalp sites.
const MONTAGE_10_20_ANGLES: [(&str, f64, f64); 19] = [
    ("Fp1", 90.0, -18.0),
    ("Fp2", 90.0, 18.0),
    ("F7", 90.0, -54.0),
    ("F3", 60.0, -39.0),
    ("Fz", 45.0, 0.0),
    ("F4", 60.0, 39.0),
    ("F8", 90.0, 54.0),
    ("T3", 90.0, -90.0),
    ("C3", 45.0, -90.0),
    ("Cz", 0.0, 0.0),
    ("C4", 45.0, 90.0),
    ("T4", 90.0, 90.0),
    ("T5", 90.0, -126.0),
    ("P3", 60.0, -141.0),
    ("Pz", 45.0, 180.0),
    ("P4", 60.0, 141.0),
    ("T6", 90.0, 126.0),
    ("O1", 90.0, -162.0),
    ("O2", 90.0, 162.0),
];

/// Converts `(radius, polar_deg, azimuth_deg)` to a 3D point on the sphere.
fn spherical_point(radius: f64, polar_deg: f64, azimuth_deg: f64) -> Vec3 {
    let theta = polar_deg * (PI / 180.0);
    let az = azimuth_deg * (PI / 180.0);
    let (sin_t, cos_t) = float::sin_cos(theta);
    let (sin_a, cos_a) = float::sin_cos(az);
    Vec3::new(
        radius * sin_t * sin_a,
        radius * cos_t,
        radius * sin_t * cos_a,
    )
}

fn validate_radius(radius: f64) -> Result<(), BioelectricError> {
    if !radius.is_finite() {
        return Err(BioelectricError::NonFiniteInput);
    }
    if radius <= 0.0 {
        return Err(BioelectricError::InvalidShellRadii);
    }
    Ok(())
}

/// Returns the 19 standard international 10–20 scalp electrodes on a sphere of
/// given `radius` (in metres).
pub fn montage_10_20(radius: f64) -> Result<Vec<Electrode>, BioelectricError> {
    validate_radius(radius)?;
    Ok(MONTAGE_10_20_ANGLES
        .iter()
        .map(|&(name, polar, az)| Electrode {
            name,
            position: spherical_point(radius, polar, az),
        })
        .collect())
}

/// Returns the 19 international 10–20 scalp electrodes plus left/right ear
/// reference sites `A1` (index 19) and `A2` (index 20) on a sphere of `radius` (m).
pub fn montage_10_20_with_ears(radius: f64) -> Result<Vec<Electrode>, BioelectricError> {
    let mut electrodes = montage_10_20(radius)?;
    electrodes.push(Electrode {
        name: "A1",
        position: spherical_point(radius, 105.0, -90.0),
    });
    electrodes.push(Electrode {
        name: "A2",
        position: spherical_point(radius, 105.0, 90.0),
    });
    Ok(electrodes)
}

/// Returns `count` quasi-uniform sensor positions on a spherical cap down to
/// `max_polar_radians` (e.g. `110°` for an EEG cap, or `π` for a full sphere)
/// using a golden-angle Fibonacci spiral.
pub fn fibonacci_cap(
    radius: f64,
    count: usize,
    max_polar_radians: f64,
) -> Result<Vec<Vec3>, BioelectricError> {
    validate_radius(radius)?;
    if !max_polar_radians.is_finite() || max_polar_radians <= 0.0 || max_polar_radians > PI {
        return Err(BioelectricError::InvalidParameter {
            value: max_polar_radians,
        });
    }
    let mut out = Vec::with_capacity(count);
    if count == 0 {
        return Ok(out);
    }
    let cos_min = float::cos(max_polar_radians);
    let golden_angle = PI * (3.0 - float::sqrt(5.0));
    for i in 0..count {
        let frac = (i as f64 + 0.5) / count as f64;
        let cos_theta = 1.0 - frac * (1.0 - cos_min);
        let sin_theta = float::sqrt((1.0 - cos_theta * cos_theta).max(0.0));
        let az = i as f64 * golden_angle;
        let (sin_a, cos_a) = float::sin_cos(az);
        out.push(Vec3::new(
            radius * sin_theta * sin_a,
            radius * cos_theta,
            radius * sin_theta * cos_a,
        ));
    }
    Ok(out)
}

/// Returns a 32-electrode scalp montage covering the upper head cap (`0°..110°`
/// from Cz) on a sphere of given `radius` (m).
pub fn montage_32(radius: f64) -> Result<Vec<Vec3>, BioelectricError> {
    fibonacci_cap(radius, 32, 110.0 * (PI / 180.0))
}
