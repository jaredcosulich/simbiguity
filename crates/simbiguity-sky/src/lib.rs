//! # simbiguity-sky
//!
//! Where the sun is for any date, time and place, how bright and what colour
//! its light is once it has crossed the atmosphere, and the colour of the
//! clear sky around it.
//!
//! # Quickstart
//!
//! See `examples/sky_quickstart.rs` for the full equinox solar-noon example
//! (`cargo run -p simbiguity-sky --example sky_quickstart`).
//!
//! ```
//! use simbiguity_sky::sun::GEOMETRIC_HORIZON;
//! use simbiguity_sky::{day_times, solar_position, Place, UtcDateTime};
//!
//! let london = Place::new(51.5, -0.13).unwrap();
//! let noon = day_times(2025, 3, 20, &london, GEOMETRIC_HORIZON)
//!     .unwrap()
//!     .solar_noon();
//! let sun = solar_position(&UtcDateTime::new(2025, 3, 20, noon).unwrap(), &london).unwrap();
//! assert!((sun.elevation - (90.0 - london.latitude())).abs() < 0.5);
//! ```
//!
//! ## Where the sun is
//!
//! The Earth spins once a day about an axis tilted 23.44° from the plane of
//! its orbit. Three angles fall out of that:
//!
//! - **Declination** (δ) is how far north or south of the equator the sun
//!   is overhead. The tilt swings it from +23.44° at the June solstice to
//!   −23.44° at the December solstice, through 0° at the equinoxes. That
//!   swing is the seasons.
//! - **Hour angle** (H) is how far the Earth has turned since the sun was
//!   due south (or north), 15° per hour. It is 0 at solar noon.
//! - **The equation of time** is why solar noon is not 12:00 on the clock.
//!   The orbit is an ellipse and the axis is tilted, so the sun runs up to
//!   16 minutes fast or 14 minutes slow over the year.
//!
//! From latitude φ, declination and hour angle, spherical trigonometry
//! gives the sun's height above the horizon:
//! `sin(elevation) = sin φ · sin δ + cos φ · cos δ · cos H`.
//! [`sun::solar_position`] follows NOAA's solar calculator, which is
//! accurate to about 0.01° for the years that matter here.
//!
//! ## How bright and what colour
//!
//! Sunlight loses some of its light on the way down, and loses more the
//! longer its path through the air ([`atmosphere::air_mass`]). Air molecules
//! scatter blue far more than red (Rayleigh scattering, ∝ 1/λ⁴), so a low
//! sun is dimmer and redder ([`atmosphere::sunlight`]). That scattered blue
//! light is the sky.
//!
//! ## What colour the sky is
//!
//! [`preetham::PreethamSky`] is the Preetham, Shirley and Smits (1999)
//! analytic model: the clear sky's brightness and colour in any direction,
//! from the sun's position and one haze dial, the turbidity.
//!
//! ## The Moon and the stars
//!
//! [`moon::moon_position`] gives where the Moon is and how much of it is
//! lit (Meeus's truncated lunar theory); [`night::night_sky`] how much
//! light it sheds on the ground and how dark a moonless night is
//! (Krisciunas and Schaefer); [`stars::bright_stars`] the 518 stars a town
//! sky shows, with [`stars::color_temperature`] for their colours.
//!
//! Every function is pure and uses only the deterministic float functions
//! in `simbiguity-math`, so the same date, time and place give bit-identical
//! answers natively and in WASM.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod atmosphere;
pub mod coords;
pub mod error;
pub mod moon;
pub mod night;
pub mod preetham;
pub mod stars;
pub mod stars_compact;
pub mod sun;
pub mod tides;

pub use atmosphere::{air_mass, sunlight, Sunlight};
pub use error::SkyError;
pub use moon::{moon_position, moon_times, MoonPhase, MoonPosition, MoonTimes, PhaseName};
pub use night::{moonlight, night_sky, Moonlight, NightSky};
pub use preetham::{PreethamSky, SkyEnvironment};
pub use stars::{bright_stars, color_temperature, Star};
pub use sun::{day_times, solar_position, DayTimes, Place, SolarPosition, UtcDateTime};
pub use tides::{
    boston_station, constituent_period_hours, constituent_speed_deg_per_hour, equilibrium_tide,
    high_low_in_range, next_high_low, pensacola_station, predict, san_francisco_station,
    ConstituentId, EquilibriumTide, NextTides, PortTides, TidalConstituent, TideExtremum,
    TideExtremumKind,
};
