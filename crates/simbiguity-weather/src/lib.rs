//! # simbiguity-weather
//!
//! The weather outside: how much of the sky is cloud, whether it is
//! raining and how hard, which way the wind blows and how it gusts, how
//! warm and how damp the air is, and how all of that changes through a day.
//!
//! # Quickstart
//!
//! See `examples/weather_quickstart.rs` for the full Magnus dew-point, Espy
//! cloud-base, and stepped `ClosedJar` saturation example
//! (`cargo run -p simbiguity-weather --example weather_quickstart`).
//!
//! ```
//! use simbiguity_weather::{dew_point, espy_lcl, lifting_condensation_level};
//!
//! assert!((dew_point(20.0, 0.5) - 9.26).abs() <= 0.05);
//! assert!((espy_lcl(25.0, 15.0) - 1250.0).abs() <= 1e-9);
//! assert!((lifting_condensation_level(25.0, 15.0) - 1250.0).abs() <= 60.0);
//! ```
//!
//! ## What the numbers mean
//!
//! - **Cloud cover** is the fraction of the sky hidden by cloud, `0..=1`
//!   (forecasters say *oktas*, eighths of the sky).
//! - **Rain rate** is how deep the water would stand after an hour if none
//!   drained away, mm/h. Drizzle is under 1, steady rain 2–8, a downpour 10+.
//! - **Wind** is a horizontal velocity in m/s; **gusts** are the short
//!   bursts above (and lulls below) its mean.
//! - **Temperature** is the air in the shade, °C; the **dew point** is the
//!   temperature at which its water vapour would condense; **relative
//!   humidity** is how close it is to that.
//!
//! ## How the weather changes
//!
//! [`evolve::WeatherSim`] runs a day from a seed. Each quantity drifts on
//! *smooth noise*: random values pinned every few hours with smooth curves
//! between, so the sky clouds over gradually instead of flickering. The
//! quantities are linked the way real weather is: rain only falls from a
//! well-clouded sky, the air warms as the sun climbs and lags it by a few
//! hours, cloud by day keeps it cool and cloud by night keeps it warm, and
//! rain brings gusts and damp. A game can instead *script* the weather
//! ("a storm at 9 pm") with [`climate::Keyframe`]s.
//!
//! ## What it is used for
//!
//! The weather engine depends on no other engine. It produces plain
//! numbers, and the code that composes engines hands them on: cloud dims
//! the sky's daylight ([`derived::cloud_transmission`]), the wind pushes
//! cloth and smoke, the temperature warms or chills a room, and the rain
//! rate wets the renderer's surfaces.
//!
//! Every function uses only the deterministic float functions in
//! `simbiguity-math` and every random draw comes from a seeded
//! `simbiguity_core::Rng`, so the same seed gives bit-identical weather
//! natively and in WASM.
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

pub mod climate;
pub mod derived;
pub mod error;
pub mod evolve;
pub mod moist;
pub mod noise;

pub use climate::{Climate, Keyframe, WeatherInput};
pub use derived::{
    cloud_transmission, dew_point, median_drop_diameter, raindrop_fall_speed, relative_humidity,
    saturation_vapour_pressure, split_daylight, wind_chill,
};
pub use error::WeatherError;
pub use evolve::WeatherSim;
pub use moist::{
    dry_lapse_rate, espy_lcl, fog_visibility_m, latent_heat_vapourisation,
    lifting_condensation_level, moist_lapse_rate, saturation_mixing_ratio, virtual_temperature_k,
    ClosedJar, ClosedJarConfig, ClosedJarInput, ClosedJarState, NightSurface, NightSurfaceConfig,
    NightSurfaceInput, NightSurfaceState, Parcel, ParcelPoint, ParcelResult, Sounding,
    SoundingLevel,
};
pub use noise::{Gusts, SmoothNoise};

use simbiguity_math::float::{atan2, sqrt};
use simbiguity_math::Vec2;

/// The weather at one moment: everything another engine or the renderer
/// reads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weather {
    /// Local solar time of day, hours, `0..24` (12 is when the sun is highest).
    pub hour: f64,
    /// Whole days since the simulation started.
    pub day: u32,
    /// Fraction of the sky covered by cloud, `0..=1`.
    pub cloud_cover: f64,
    /// Rain rate, mm/h (0 when dry).
    pub rain_mm_per_h: f64,
    /// Mean wind, m/s: `x` toward the east, `y` toward the north. This is
    /// the way the air *moves*, the opposite of the forecaster's "wind from".
    pub wind: Vec2,
    /// The wind speed right now, gusts and lulls included, m/s.
    pub gust_speed: f64,
    /// Air temperature in the shade, °C.
    pub temperature_c: f64,
    /// Dew point, °C (never above the temperature).
    pub dew_point_c: f64,
    /// Relative humidity, `0..=1`.
    pub relative_humidity: f64,
}

impl Weather {
    /// The mean wind speed, m/s.
    pub fn wind_speed(&self) -> f64 {
        sqrt(self.wind.x * self.wind.x + self.wind.y * self.wind.y)
    }

    /// The wind right now, gusts included: the mean wind's direction at
    /// [`Self::gust_speed`]. This is what pushes a curtain.
    pub fn wind_now(&self) -> Vec2 {
        let mean = self.wind_speed();
        if mean <= 0.0 {
            return Vec2::ZERO;
        }
        let k = self.gust_speed / mean;
        Vec2::new(self.wind.x * k, self.wind.y * k)
    }

    /// The compass bearing the wind blows *from*, degrees clockwise from
    /// north (a westerly is 270). This is how forecasts quote it.
    pub fn wind_from_degrees(&self) -> f64 {
        // The air moves along `wind`; it comes from the opposite way.
        let deg = atan2(-self.wind.x, -self.wind.y).to_degrees();
        if deg < 0.0 {
            deg + 360.0
        } else {
            deg
        }
    }

    /// The fraction of clear-sky daylight getting through the cloud
    /// ([`derived::cloud_transmission`]).
    pub fn daylight_factor(&self) -> f64 {
        cloud_transmission(self.cloud_cover)
    }

    /// How cold it feels in the mean wind ([`derived::wind_chill`]).
    pub fn feels_like_c(&self) -> f64 {
        wind_chill(self.temperature_c, self.wind_speed())
    }

    /// `true` when any rain is falling.
    pub fn is_raining(&self) -> bool {
        self.rain_mm_per_h > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(wind: Vec2) -> Weather {
        Weather {
            hour: 12.0,
            day: 0,
            cloud_cover: 1.0,
            rain_mm_per_h: 0.0,
            wind,
            gust_speed: 0.0,
            temperature_c: 5.0,
            dew_point_c: 2.0,
            relative_humidity: 0.8,
        }
    }

    /// Air moving toward the east comes *from* the west: bearing 270°. Air
    /// moving north comes from the south (180°), and so on round the compass.
    #[test]
    fn wind_direction_is_quoted_as_where_it_comes_from() {
        assert!((sample(Vec2::new(5.0, 0.0)).wind_from_degrees() - 270.0).abs() < 1e-9);
        assert!((sample(Vec2::new(0.0, 5.0)).wind_from_degrees() - 180.0).abs() < 1e-9);
        assert!((sample(Vec2::new(-5.0, 0.0)).wind_from_degrees() - 90.0).abs() < 1e-9);
        assert!(sample(Vec2::new(0.0, -5.0)).wind_from_degrees().abs() < 1e-9);
    }

    /// A 3-4-5 wind has mean speed 5; a gust to 10 m/s doubles it along the
    /// same direction. Still air has no gust direction at all.
    #[test]
    fn a_gust_keeps_the_wind_direction() {
        let mut w = sample(Vec2::new(3.0, 4.0));
        w.gust_speed = 10.0;
        assert!((w.wind_speed() - 5.0).abs() < 1e-12);
        assert_eq!(w.wind_now(), Vec2::new(6.0, 8.0));
        assert_eq!(sample(Vec2::ZERO).wind_now(), Vec2::ZERO);
    }

    /// An overcast sky passes a quarter of the daylight, and 5 °C in an
    /// 18 km/h breeze feels colder than 5 °C.
    #[test]
    fn derived_readings_come_from_the_state() {
        let w = sample(Vec2::new(5.0, 0.0));
        assert!((w.daylight_factor() - 0.25).abs() < 1e-12);
        assert!(w.feels_like_c() < 5.0);
        assert!(!w.is_raining());
    }
}
