//! # Sky quickstart: equinox solar-noon elevation `90° − latitude`
//!
//! On the March equinox the Sun's declination is `δ ≈ 0°`, so at local solar
//! noon (`hour_angle = 0°`) spherical trigonometry reduces to
//! `elevation = 90° − |latitude|`:
//!
//! - London (`51.5° N`): `90° − 51.5° = 38.5°`
//! - Equator (`0.0° N`): `90° − 0.0° = 90.0°` (directly overhead; see the
//!   worked-example test `sun::tests::equinox_noon_on_the_equator_is_overhead`)
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-sky --example sky_quickstart
//! ```

use simbiguity_sky::sun::GEOMETRIC_HORIZON;
use simbiguity_sky::{day_times, solar_position, Place, SkyError, UtcDateTime};

struct Quickstart {
    london_elevation_deg: f64,
    london_declination_deg: f64,
    equator_elevation_deg: f64,
}

fn equinox_noon(place: &Place) -> Result<(f64, f64), SkyError> {
    let noon_utc = day_times(2025, 3, 20, place, GEOMETRIC_HORIZON)?.solar_noon();
    let when = UtcDateTime::new(2025, 3, 20, noon_utc)?;
    let pos = solar_position(&when, place)?;
    Ok((pos.elevation, pos.declination))
}

fn run() -> Result<Quickstart, SkyError> {
    let london = Place::new(51.5, -0.13)?;
    let equator = Place::new(0.0, 0.0)?;
    let (london_elevation_deg, london_declination_deg) = equinox_noon(&london)?;
    let (equator_elevation_deg, _) = equinox_noon(&equator)?;
    Ok(Quickstart {
        london_elevation_deg,
        london_declination_deg,
        equator_elevation_deg,
    })
}

fn main() -> Result<(), SkyError> {
    let q = run()?;
    println!("March equinox (2025-03-20) at local solar noon");
    println!(
        "  solar declination:     {:+.2}°  (textbook 0.00° at exact equinox)",
        q.london_declination_deg
    );
    println!(
        "  London (51.5° N):      {:.2}°  (textbook 90° - 51.5° = 38.50°)",
        q.london_elevation_deg
    );
    println!(
        "  Equator (0.0° N):      {:.2}°  (textbook 90° - 0.0°  = 90.00°)",
        q.equator_elevation_deg
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At local solar noon on the March equinox, declination is near zero and
    /// solar elevation equals 90 degrees minus latitude at both London and the
    /// equator.
    #[test]
    fn equinox_noon_elevation_is_ninety_minus_latitude() {
        let q = run().expect("equinox date and places are valid");
        assert!(
            q.london_declination_deg.abs() < 0.5,
            "declination = {}",
            q.london_declination_deg
        );
        assert!(
            (q.london_elevation_deg - (90.0 - 51.5)).abs() < 0.5,
            "London elevation = {}",
            q.london_elevation_deg
        );
        assert!(
            (q.equator_elevation_deg - 90.0).abs() < 0.5,
            "Equator elevation = {}",
            q.equator_elevation_deg
        );
    }
}
