//! The dials a day of weather is built from: the [`Climate`] the seeded
//! weather wanders around, the [`Keyframe`]s of scripted weather, and the
//! [`WeatherInput`]s other engines send in.

use crate::error::{in_range, WeatherError};

/// The kind of place and season: the dials the seeded weather wanders
/// around.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Climate {
    /// The temperature the air settles to with no sun under full cloud, °C.
    pub base_temperature_c: f64,
    /// How much a clear midday sun lifts the settling temperature, °C.
    pub sun_warming_c: f64,
    /// How much a clear sky lowers it by letting heat radiate to space, °C.
    pub clear_sky_cooling_c: f64,
    /// How cloudy it tends to be, `0..=1`.
    pub cloudiness: f64,
    /// Cloud cover above which rain can fall, `0..1`.
    pub rain_threshold: f64,
    /// The heaviest rain the cloud gives, mm/h.
    pub max_rain_mm_per_h: f64,
    /// The typical mean wind speed, m/s.
    pub windiness: f64,
    /// The compass bearing the wind usually blows from, degrees.
    pub prevailing_from_degrees: f64,
    /// The typical dew point, °C.
    pub dew_point_c: f64,
}

impl Climate {
    /// A mild, changeable spring day in a temperate maritime climate (think
    /// of southern England in May): about 9 °C at dawn and 18 °C in the
    /// afternoon on a clear day, south-westerly winds, showers when the
    /// cloud thickens.
    pub const TEMPERATE_SPRING: Climate = Climate {
        base_temperature_c: 12.0,
        sun_warming_c: 9.0,
        clear_sky_cooling_c: 4.0,
        cloudiness: 0.45,
        rain_threshold: 0.75,
        max_rain_mm_per_h: 8.0,
        windiness: 4.0,
        prevailing_from_degrees: 240.0,
        dew_point_c: 7.0,
    };

    /// Checks every dial is finite and in a sensible range.
    pub fn validate(&self) -> Result<Climate, WeatherError> {
        use WeatherError::InvalidParameter as P;
        in_range(
            self.base_temperature_c,
            -60.0,
            50.0,
            P("base_temperature_c"),
        )?;
        in_range(self.sun_warming_c, 0.0, 30.0, P("sun_warming_c"))?;
        in_range(
            self.clear_sky_cooling_c,
            0.0,
            30.0,
            P("clear_sky_cooling_c"),
        )?;
        in_range(self.cloudiness, 0.0, 1.0, P("cloudiness"))?;
        in_range(self.rain_threshold, 0.0, 0.99, P("rain_threshold"))?;
        in_range(self.max_rain_mm_per_h, 0.0, 200.0, P("max_rain_mm_per_h"))?;
        in_range(self.windiness, 0.0, 60.0, P("windiness"))?;
        in_range(
            self.prevailing_from_degrees,
            -360.0,
            720.0,
            P("prevailing_from_degrees"),
        )?;
        in_range(self.dew_point_c, -60.0, 35.0, P("dew_point_c"))?;
        Ok(*self)
    }
}

impl Default for Climate {
    fn default() -> Climate {
        Climate::TEMPERATE_SPRING
    }
}

/// One moment of scripted weather. Between keyframes the values are
/// interpolated in a straight line; before the first and after the last
/// they hold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keyframe {
    /// When, hours since midnight at the start of day 0 (so `21.0` is 9 pm
    /// on the first day and `33.0` is 9 am on the second).
    pub hour: f64,
    /// Cloud cover, `0..=1`.
    pub cloud_cover: f64,
    /// Rain rate, mm/h. It only falls if `cloud_cover` is above the
    /// climate's rain threshold.
    pub rain_mm_per_h: f64,
    /// Mean wind speed, m/s.
    pub wind_speed: f64,
    /// Compass bearing the wind blows from, degrees.
    pub wind_from_degrees: f64,
}

impl Keyframe {
    /// Checks every value is finite and in a sensible range.
    pub(crate) fn validate(&self) -> Result<(), WeatherError> {
        use WeatherError::InvalidParameter as P;
        in_range(self.hour, 0.0, 1e6, P("keyframe hour"))?;
        in_range(self.cloud_cover, 0.0, 1.0, P("keyframe cloud_cover"))?;
        in_range(self.rain_mm_per_h, 0.0, 200.0, P("keyframe rain_mm_per_h"))?;
        in_range(self.wind_speed, 0.0, 60.0, P("keyframe wind_speed"))?;
        in_range(
            self.wind_from_degrees,
            -360.0,
            720.0,
            P("keyframe wind_from_degrees"),
        )?;
        Ok(())
    }
}

/// Something from outside the weather that changes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WeatherInput {
    /// How high the sun is, as the sine of its elevation (`0` at the
    /// horizon, `1` overhead, negative below), from a sky model such as
    /// `simbiguity-sky`. `None` returns to the built-in equinox sun that
    /// rises at 6 and sets at 18.
    SunHeight(Option<f64>),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calm_noon() -> Keyframe {
        Keyframe {
            hour: 12.0,
            cloud_cover: 0.3,
            rain_mm_per_h: 0.0,
            wind_speed: 3.0,
            wind_from_degrees: 240.0,
        }
    }

    /// The built-in temperate spring passes its own checks, and it is what
    /// a `Climate::default()` gives.
    #[test]
    fn temperate_spring_is_a_valid_default() {
        assert_eq!(
            Climate::TEMPERATE_SPRING.validate(),
            Ok(Climate::TEMPERATE_SPRING)
        );
        assert_eq!(Climate::default(), Climate::TEMPERATE_SPRING);
    }

    /// Each dial is checked by name, so a mistake says which number was
    /// wrong: a cloudiness of 2 is not a fraction of the sky, and a rain
    /// threshold of 1 would mean it could never rain.
    #[test]
    fn a_bad_climate_dial_is_named() {
        let mut c = Climate::TEMPERATE_SPRING;
        c.cloudiness = 2.0;
        assert_eq!(
            c.validate(),
            Err(WeatherError::InvalidParameter("cloudiness"))
        );
        let mut c = Climate::TEMPERATE_SPRING;
        c.rain_threshold = 1.0;
        assert_eq!(
            c.validate(),
            Err(WeatherError::InvalidParameter("rain_threshold"))
        );
    }

    /// Not-a-number is never a valid dial, even where any value would do.
    #[test]
    fn a_climate_with_nan_is_refused() {
        let mut c = Climate::TEMPERATE_SPRING;
        c.dew_point_c = f64::NAN;
        assert_eq!(
            c.validate(),
            Err(WeatherError::InvalidParameter("dew_point_c"))
        );
    }

    /// A sensible keyframe passes; one asking for a negative rain rate or
    /// a cloud cover above the whole sky is refused by name.
    #[test]
    fn keyframes_are_checked_by_name() {
        assert_eq!(calm_noon().validate(), Ok(()));
        let mut k = calm_noon();
        k.rain_mm_per_h = -1.0;
        assert_eq!(
            k.validate(),
            Err(WeatherError::InvalidParameter("keyframe rain_mm_per_h"))
        );
        let mut k = calm_noon();
        k.cloud_cover = 1.5;
        assert_eq!(
            k.validate(),
            Err(WeatherError::InvalidParameter("keyframe cloud_cover"))
        );
    }

    /// A keyframe may lie days ahead (hour 33 is 9 am tomorrow), but not
    /// before the day starts.
    #[test]
    fn keyframes_may_be_on_later_days_but_not_before_the_first() {
        let mut k = calm_noon();
        k.hour = 33.0;
        assert_eq!(k.validate(), Ok(()));
        k.hour = -1.0;
        assert_eq!(
            k.validate(),
            Err(WeatherError::InvalidParameter("keyframe hour"))
        );
    }
}
