//! How the weather changes through a day.
//!
//! ## Smooth noise
//!
//! Each quantity wanders on its own [`SmoothNoise`] (see [`crate::noise`])
//! on its own RNG stream, so they wander independently but all come from
//! one seed.
//!
//! ## The links between quantities
//!
//! - **Cloud** is the climate's `cloudiness` plus a slow (5 h) and a fast
//!   (75 min) noise.
//! - **Rain** falls only when the cloud cover is above the climate's
//!   `rain_threshold`, and harder the thicker the cloud: a thin sky can
//!   not rain.
//! - **Temperature** relaxes toward a *settling temperature* with a
//!   three-hour time constant: `dT/dt = (T_settle − T) / τ`. The settling
//!   temperature rises with the sun (scaled by how much light gets through
//!   the cloud), falls under a clear sky that radiates heat to space, and
//!   drops a little in rain. The lag is why the warmest time of day is mid
//!   afternoon, not noon.
//! - **Dew point** (how much water the air carries) wanders slowly and
//!   rises in rain; it can never exceed the temperature. The relative
//!   humidity follows from both, so it climbs overnight as the air cools.
//! - **Wind** has a slowly wandering mean speed and direction, stronger in
//!   rain, and [`Gusts`] on top: bursts and lulls a few seconds long.

use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{exp, sin, sin_cos};
use simbiguity_math::Vec2;

use crate::climate::{Climate, Keyframe, WeatherInput};
use crate::derived::{clamp01, cloud_transmission, relative_humidity};
use crate::error::{in_range, WeatherError};
use crate::noise::{Gusts, SmoothNoise};
use crate::Weather;

/// Seconds in an hour.
const HOUR: f64 = 3600.0;
/// Seconds in a day.
const DAY: f64 = 24.0 * HOUR;
/// How quickly the air temperature catches up with its settling
/// temperature: the time constant τ, seconds (three hours).
pub const TEMPERATURE_LAG_S: f64 = 3.0 * HOUR;

/// The wind velocity (direction of travel) for a wind of `speed` m/s
/// blowing *from* `from_degrees`.
fn wind_vector(speed: f64, from_degrees: f64) -> Vec2 {
    let (s, c) = sin_cos(from_degrees.to_radians());
    // "From the north" (0°) moves south: (0, −speed).
    Vec2::new(-speed * s, -speed * c)
}

/// The noise channels behind seeded weather, one RNG stream each.
#[derive(Debug, Clone, PartialEq)]
struct Noises {
    cloud_slow: SmoothNoise,
    cloud_fast: SmoothNoise,
    rain: SmoothNoise,
    wind_speed: SmoothNoise,
    wind_turn: SmoothNoise,
    dew: SmoothNoise,
}

impl Noises {
    fn new(seed: u64) -> Noises {
        Noises {
            cloud_slow: SmoothNoise::new(5.0 * HOUR, Rng::with_stream(seed, 1)),
            cloud_fast: SmoothNoise::new(1.25 * HOUR, Rng::with_stream(seed, 2)),
            rain: SmoothNoise::new(0.75 * HOUR, Rng::with_stream(seed, 3)),
            wind_speed: SmoothNoise::new(3.0 * HOUR, Rng::with_stream(seed, 4)),
            wind_turn: SmoothNoise::new(4.0 * HOUR, Rng::with_stream(seed, 5)),
            dew: SmoothNoise::new(6.0 * HOUR, Rng::with_stream(seed, 6)),
        }
    }

    fn advance(&mut self, dt: f64) {
        self.cloud_slow.advance(dt);
        self.cloud_fast.advance(dt);
        self.rain.advance(dt);
        self.wind_speed.advance(dt);
        self.wind_turn.advance(dt);
        self.dew.advance(dt);
    }
}

/// A day (or many) of weather, seeded or scripted. See the module docs for
/// how the quantities move and how they are linked.
#[derive(Debug, Clone, PartialEq)]
pub struct WeatherSim {
    climate: Climate,
    script: Option<Vec<Keyframe>>,
    start_hour: f64,
    elapsed: f64,
    noises: Noises,
    gusts: Gusts,
    sun_height: Option<f64>,
    state: Weather,
}

impl WeatherSim {
    /// Weather wandering from `seed` around `climate`, starting at
    /// `start_hour` (local solar time, `0..24`) on day 0.
    pub fn new(seed: u64, climate: Climate, start_hour: f64) -> Result<WeatherSim, WeatherError> {
        Self::build(seed, climate, start_hour, None)
    }

    /// Weather following `script` exactly (cloud, rain and wind), with the
    /// temperature, humidity and gusts still worked out from them. `seed`
    /// drives the gusts and the dew point's wander.
    pub fn scripted(
        seed: u64,
        climate: Climate,
        start_hour: f64,
        script: Vec<Keyframe>,
    ) -> Result<WeatherSim, WeatherError> {
        if script.is_empty() {
            return Err(WeatherError::EmptyScript);
        }
        for (i, k) in script.iter().enumerate() {
            k.validate()?;
            if i > 0 && k.hour < script[i - 1].hour {
                return Err(WeatherError::ScriptOutOfOrder(i));
            }
        }
        Self::build(seed, climate, start_hour, Some(script))
    }

    fn build(
        seed: u64,
        climate: Climate,
        start_hour: f64,
        script: Option<Vec<Keyframe>>,
    ) -> Result<WeatherSim, WeatherError> {
        let climate = climate.validate()?;
        in_range(
            start_hour,
            0.0,
            24.0,
            WeatherError::InvalidParameter("start_hour"),
        )?;
        let mut sim = WeatherSim {
            climate,
            script,
            start_hour,
            elapsed: 0.0,
            noises: Noises::new(seed),
            gusts: Gusts::new(seed),
            sun_height: None,
            state: Weather {
                hour: start_hour,
                day: 0,
                cloud_cover: 0.0,
                rain_mm_per_h: 0.0,
                wind: Vec2::ZERO,
                gust_speed: 0.0,
                temperature_c: climate.base_temperature_c,
                dew_point_c: climate.dew_point_c,
                relative_humidity: 0.0,
            },
        };
        // Start the air at the temperature it would have settled to.
        sim.update(None);
        Ok(sim)
    }

    /// The climate the weather wanders around.
    pub fn climate(&self) -> &Climate {
        &self.climate
    }

    /// Seconds since the simulation started.
    pub fn elapsed(&self) -> Seconds {
        Seconds(self.elapsed)
    }

    /// Hours since midnight at the start of day 0 (the clock keyframes use).
    pub fn hours_since_start_of_day_zero(&self) -> f64 {
        self.start_hour + self.elapsed / HOUR
    }

    /// The sun's height (sine of its elevation) the temperature is using:
    /// the last [`WeatherInput::SunHeight`], or the built-in equinox sun,
    /// `sin(π·(hour − 6)/12)` between 6 and 18 and below the horizon outside.
    pub fn sun_height(&self) -> f64 {
        match self.sun_height {
            Some(s) => s.clamp(-1.0, 1.0),
            None => sin(core::f64::consts::PI * (self.state.hour - 6.0) / 12.0),
        }
    }

    /// Steps forward until the clock reads `hours_since_start_of_day_zero
    /// == target`, in steps of `dt` (the last one shorter if needed).
    /// Does nothing if `target` is already past.
    pub fn run_until(&mut self, target_hours: f64, dt: f64) {
        let dt = dt.max(1e-3);
        loop {
            let left = (target_hours - self.hours_since_start_of_day_zero()) * HOUR;
            if left.is_nan() || left <= 1e-9 {
                break;
            }
            self.step(Seconds(if left < dt { left } else { dt }));
        }
    }

    /// Cloud, rain and mean wind (speed, from-bearing) at the current time.
    fn drivers(&self, hours: f64) -> (f64, f64, f64, f64) {
        let c = &self.climate;
        match &self.script {
            Some(keys) => scripted_drivers(keys, hours, c.rain_threshold),
            None => {
                let n = &self.noises;
                let cloud = clamp01(
                    c.cloudiness + 0.45 * n.cloud_slow.value() + 0.2 * n.cloud_fast.value(),
                );
                let rain = if cloud > c.rain_threshold {
                    let depth = (cloud - c.rain_threshold) / (1.0 - c.rain_threshold);
                    c.max_rain_mm_per_h * depth * (0.55 + 0.45 * n.rain.value())
                } else {
                    0.0
                };
                let storm = storminess(rain, c.max_rain_mm_per_h);
                let speed =
                    (c.windiness * (1.0 + 0.5 * n.wind_speed.value()) * (1.0 + storm)).max(0.0);
                let from = c.prevailing_from_degrees + 60.0 * n.wind_turn.value();
                (cloud, rain, speed, from)
            }
        }
    }

    /// Recomputes the state for the current time. `dt` is the time since
    /// the last update (`None` at the start: settle the temperature).
    fn update(&mut self, dt: Option<f64>) {
        let hours = self.hours_since_start_of_day_zero();
        let day = floor_div(hours, 24.0);
        self.state.day = day.max(0.0) as u32;
        self.state.hour = hours - day * 24.0;

        let (cloud, rain, speed, from) = self.drivers(hours);
        let c = self.climate;
        let storm = storminess(rain, c.max_rain_mm_per_h.max(1.0));
        let sun = self.sun_height().max(0.0);
        let settle = c.base_temperature_c + c.sun_warming_c * sun * cloud_transmission(cloud)
            - c.clear_sky_cooling_c * (1.0 - cloud)
            - 2.0 * storm;
        self.state.temperature_c = match dt {
            None => settle,
            Some(dt) => {
                let t = self.state.temperature_c;
                t + (settle - t) * (1.0 - exp(-dt / TEMPERATURE_LAG_S))
            }
        };
        let dew = c.dew_point_c + 2.0 * self.noises.dew.value() + 3.0 * storm;
        self.state.dew_point_c = dew.min(self.state.temperature_c);
        self.state.relative_humidity =
            relative_humidity(self.state.temperature_c, self.state.dew_point_c);

        self.state.cloud_cover = cloud;
        self.state.rain_mm_per_h = rain;
        self.state.wind = wind_vector(speed, from);
        self.state.gust_speed = speed * self.gusts.factor(0.3 + 0.3 * storm);
    }
}

/// How stormy the rain is, `0..=1`: its rate as a fraction of `max`.
fn storminess(rain: f64, max: f64) -> f64 {
    if max > 0.0 {
        clamp01(rain / max)
    } else {
        0.0
    }
}

/// `floor(x / d)` for positive `d`, as an `f64`.
fn floor_div(x: f64, d: f64) -> f64 {
    simbiguity_math::float::floor(x / d)
}

/// Cloud, rain, wind speed and from-bearing from a script at `hours`.
fn scripted_drivers(keys: &[Keyframe], hours: f64, rain_threshold: f64) -> (f64, f64, f64, f64) {
    let (a, b, t) = bracket(keys, hours);
    let lerp = |x: f64, y: f64| x + (y - x) * t;
    let cloud = lerp(a.cloud_cover, b.cloud_cover);
    let rain = if cloud > rain_threshold {
        lerp(a.rain_mm_per_h, b.rain_mm_per_h)
    } else {
        0.0
    };
    // Interpolate the wind as a vector, so a turn from 350° to 10° goes
    // through north rather than all the way round.
    let wa = wind_vector(a.wind_speed, a.wind_from_degrees);
    let wb = wind_vector(b.wind_speed, b.wind_from_degrees);
    let w = Vec2::new(lerp(wa.x, wb.x), lerp(wa.y, wb.y));
    let speed = simbiguity_math::float::sqrt(w.x * w.x + w.y * w.y);
    let from = if speed > 0.0 {
        simbiguity_math::float::atan2(-w.x, -w.y).to_degrees()
    } else {
        a.wind_from_degrees
    };
    (cloud, rain, speed, from)
}

/// The keyframes either side of `hours` and how far between them it is.
fn bracket(keys: &[Keyframe], hours: f64) -> (Keyframe, Keyframe, f64) {
    let first = keys[0];
    if hours <= first.hour {
        return (first, first, 0.0);
    }
    for pair in keys.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if hours <= b.hour {
            let span = b.hour - a.hour;
            let t = if span > 0.0 {
                (hours - a.hour) / span
            } else {
                1.0
            };
            return (a, b, t);
        }
    }
    let last = keys[keys.len() - 1];
    (last, last, 0.0)
}

impl Simulation for WeatherSim {
    type State = Weather;
    type Input = WeatherInput;

    fn step(&mut self, dt: Seconds) {
        let dt = if dt.0.is_finite() { dt.0.max(0.0) } else { 0.0 };
        self.elapsed += dt;
        self.noises.advance(dt);
        self.gusts.advance(dt);
        self.update(Some(dt));
    }

    fn apply(&mut self, input: WeatherInput) {
        match input {
            WeatherInput::SunHeight(s) => self.sun_height = s.filter(|v| v.is_finite()),
        }
    }

    fn state(&self) -> &Weather {
        &self.state
    }
}

impl Snapshot for WeatherSim {
    type Snapshot = WeatherSim;

    fn snapshot(&self) -> WeatherSim {
        self.clone()
    }

    fn restore(&mut self, snapshot: &WeatherSim) {
        *self = snapshot.clone();
    }
}

/// Seconds in a day, for callers stepping whole days.
pub const SECONDS_PER_DAY: f64 = DAY;

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn seeded(seed: u64) -> WeatherSim {
        WeatherSim::new(seed, Climate::TEMPERATE_SPRING, 0.0).unwrap()
    }

    /// Bit-for-bit fingerprint of a state, so two runs can be compared
    /// exactly rather than to a tolerance.
    fn bits(w: &Weather) -> [u64; 9] {
        [
            w.hour.to_bits(),
            u64::from(w.day),
            w.cloud_cover.to_bits(),
            w.rain_mm_per_h.to_bits(),
            w.wind.x.to_bits(),
            w.wind.y.to_bits(),
            w.gust_speed.to_bits(),
            w.temperature_c.to_bits(),
            w.relative_humidity.to_bits(),
        ]
    }

    /// Determinism: two runs of a whole day from the same seed, a minute at
    /// a time, agree in every bit at every step. Replays, undo and puzzle
    /// checks depend on this.
    #[test]
    fn weather_day_replay_is_bit_identical() {
        let (mut a, mut b) = (seeded(42), seeded(42));
        let mut differing = 0u32;
        for _ in 0..(24 * 60) {
            a.step(Seconds(60.0));
            b.step(Seconds(60.0));
            let (x, y) = (bits(a.state()), bits(b.state()));
            differing += x
                .iter()
                .zip(&y)
                .map(|(p, q)| (p ^ q).count_ones())
                .sum::<u32>();
        }
        assert_eq!(differing, 0);
    }

    /// Restoring a snapshot taken at noon and running the afternoon again
    /// gives exactly the same evening as the first time.
    #[test]
    fn snapshot_restore_replays_the_afternoon() {
        let mut w = seeded(7);
        w.run_until(12.0, 60.0);
        let noon = w.snapshot();
        w.run_until(20.0, 60.0);
        let first = bits(w.state());
        w.restore(&noon);
        w.run_until(20.0, 60.0);
        assert_eq!(bits(w.state()), first);
    }

    /// The seed really matters: worlds seeded 1 and 2 have different weather
    /// by 15:00. Same seed, same day; different seed, different day.
    #[test]
    fn different_seeds_give_different_days() {
        let (mut a, mut b) = (seeded(1), seeded(2));
        a.run_until(15.0, 60.0);
        b.run_until(15.0, 60.0);
        assert_ne!(bits(a.state()), bits(b.state()));
    }

    /// Rain needs cloud: across 200 seeded days, sampled every ten minutes,
    /// no rain ever falls while the cloud cover is at or below the rain
    /// threshold (0.75).
    #[test]
    fn no_rain_without_cloud() {
        let threshold = Climate::TEMPERATE_SPRING.rain_threshold;
        let mut rainy_samples = 0;
        for seed in 0..200 {
            let mut w = seeded(seed);
            for _ in 0..(24 * 6) {
                w.step(Seconds(600.0));
                let s = w.state();
                if s.cloud_cover <= threshold {
                    assert_eq!(s.rain_mm_per_h, 0.0, "seed {seed} at {}", s.hour);
                } else if s.rain_mm_per_h > 0.0 {
                    rainy_samples += 1;
                }
            }
        }
        // And the test is not vacuous: some of those days did rain.
        assert!(rainy_samples > 100);
    }

    fn storm_script() -> Vec<Keyframe> {
        vec![
            Keyframe {
                hour: 12.0,
                cloud_cover: 0.2,
                rain_mm_per_h: 0.0,
                wind_speed: 3.0,
                wind_from_degrees: 240.0,
            },
            Keyframe {
                hour: 19.0,
                cloud_cover: 0.6,
                rain_mm_per_h: 0.0,
                wind_speed: 6.0,
                wind_from_degrees: 250.0,
            },
            Keyframe {
                hour: 21.0,
                cloud_cover: 1.0,
                rain_mm_per_h: 12.0,
                wind_speed: 14.0,
                wind_from_degrees: 270.0,
            },
        ]
    }

    /// A scripted storm at 9 pm (12 mm/h of rain from a fully overcast sky,
    /// a 14 m/s westerly) is exactly that at 9 pm, after nine hours of
    /// one-second steps from noon. Before the cloud thickens past the rain
    /// threshold, it stays dry.
    #[test]
    fn scripted_storm_arrives_on_time() {
        let mut w =
            WeatherSim::scripted(3, Climate::TEMPERATE_SPRING, 12.0, storm_script()).unwrap();
        w.run_until(19.0, 1.0);
        assert_eq!(w.state().rain_mm_per_h, 0.0);
        w.run_until(21.0, 1.0);
        let s = w.state();
        assert!((s.hour - 21.0).abs() < 1e-9);
        assert!((s.rain_mm_per_h - 12.0).abs() < 1e-9);
        assert!((s.cloud_cover - 1.0).abs() < 1e-12);
        assert!((s.wind_speed() - 14.0).abs() < 1e-9);
        assert!((s.wind_from_degrees() - 270.0).abs() < 1e-6);
    }

    /// Scripts are checked: none at all, or keyframes out of time order,
    /// are refused with an error naming the problem.
    #[test]
    fn bad_scripts_are_refused() {
        let c = Climate::TEMPERATE_SPRING;
        assert_eq!(
            WeatherSim::scripted(0, c, 0.0, vec![]).unwrap_err(),
            WeatherError::EmptyScript
        );
        let mut keys = storm_script();
        keys.swap(0, 1);
        assert_eq!(
            WeatherSim::scripted(0, c, 0.0, keys).unwrap_err(),
            WeatherError::ScriptOutOfOrder(1)
        );
    }

    fn clear_day() -> WeatherSim {
        let key = Keyframe {
            hour: 0.0,
            cloud_cover: 0.0,
            rain_mm_per_h: 0.0,
            wind_speed: 2.0,
            wind_from_degrees: 240.0,
        };
        WeatherSim::scripted(5, Climate::TEMPERATE_SPRING, 0.0, vec![key]).unwrap()
    }

    /// The air lags the sun: on a clear day the sun is highest at noon but
    /// the warmest hour is mid afternoon, and dawn is the coldest time.
    #[test]
    fn the_warmest_hour_lags_the_sun() {
        let mut w = clear_day();
        // Spin up one full day so the start does not matter.
        w.run_until(24.0, 60.0);
        let (mut warmest, mut hot) = (0.0, f64::MIN);
        let (mut coldest, mut cold) = (0.0, f64::MAX);
        for _ in 0..(24 * 60) {
            w.step(Seconds(60.0));
            let s = w.state();
            if s.temperature_c > hot {
                (warmest, hot) = (s.hour, s.temperature_c);
            }
            if s.temperature_c < cold {
                (coldest, cold) = (s.hour, s.temperature_c);
            }
        }
        assert!((14.0..17.0).contains(&warmest), "warmest at {warmest}");
        assert!((5.0..8.0).contains(&coldest), "coldest at {coldest}");
        assert!(hot - cold > 5.0);
    }

    /// Cloud by day keeps it cool: the same afternoon under an overcast
    /// sky is cooler than under a clear one. Cloud by night keeps it warm.
    ///
    /// Worked from the settling temperature with the temperate-spring
    /// dials: a clear sky settles at `12 + 9·sun − 4`, a full overcast at
    /// `12 + 9·sun·0.25`. With the sun overhead (`sun = 1`) clear is warmer
    /// by `6.75 − 4 = 2.75 °C`, the most cloud can cool the day; at night
    /// (`sun = 0`) overcast is warmer by the full 4 °C of clear-sky cooling.
    #[test]
    fn cloud_cools_the_day_and_warms_the_night() {
        let overcast = |hour: f64| {
            let key = Keyframe {
                hour: 0.0,
                cloud_cover: 1.0,
                rain_mm_per_h: 0.0,
                wind_speed: 2.0,
                wind_from_degrees: 240.0,
            };
            let mut w = WeatherSim::scripted(5, Climate::TEMPERATE_SPRING, 0.0, vec![key]).unwrap();
            w.run_until(24.0 + hour, 60.0);
            w.state().temperature_c
        };
        let clear = |hour: f64| {
            let mut w = clear_day();
            w.run_until(24.0 + hour, 60.0);
            w.state().temperature_c
        };
        let day_gap = clear(15.0) - overcast(15.0);
        assert!(day_gap > 1.0 && day_gap <= 2.75, "afternoon gap {day_gap}");
        let night_gap = overcast(4.0) - clear(4.0);
        assert!(night_gap > 2.0 && night_gap <= 4.0, "night gap {night_gap}");
    }

    /// Humidity climbs overnight: the air carries about the same water,
    /// but cooler air is closer to full, so dawn is damper than afternoon.
    #[test]
    fn humidity_is_highest_at_dawn() {
        let mut w = clear_day();
        w.run_until(24.0 + 6.0, 60.0);
        let dawn = w.state().relative_humidity;
        w.run_until(24.0 + 15.0, 60.0);
        let afternoon = w.state().relative_humidity;
        assert!(dawn > afternoon + 0.1, "dawn {dawn}, afternoon {afternoon}");
    }

    /// A sky model can drive the temperature: with the sun held below the
    /// horizon all day, the afternoon never warms up.
    #[test]
    fn a_sky_model_can_set_the_sun() {
        let mut w = clear_day();
        w.apply(WeatherInput::SunHeight(Some(-0.2)));
        w.run_until(15.0, 60.0);
        let base = Climate::TEMPERATE_SPRING.base_temperature_c;
        assert!(w.state().temperature_c < base - 3.0);
        assert!((w.sun_height() + 0.2).abs() < 1e-12);
    }

    /// Nonsense dials are refused: a cloudiness of 2 is not a fraction of
    /// the sky, and the start hour must be on the clock.
    #[test]
    fn bad_climates_are_refused() {
        let mut c = Climate::TEMPERATE_SPRING;
        c.cloudiness = 2.0;
        assert_eq!(
            WeatherSim::new(0, c, 0.0).unwrap_err(),
            WeatherError::InvalidParameter("cloudiness")
        );
        assert_eq!(
            WeatherSim::new(0, Climate::default(), 25.0).unwrap_err(),
            WeatherError::InvalidParameter("start_hour")
        );
    }

    /// The sim keeps the climate it was given, so a caller can read the
    /// dials back (here a drier, windier climate than the default).
    #[test]
    fn the_sim_reports_its_climate() {
        let mut c = Climate::TEMPERATE_SPRING;
        c.windiness = 9.0;
        c.cloudiness = 0.2;
        let w = WeatherSim::new(1, c, 0.0).unwrap();
        assert_eq!(*w.climate(), c);
    }

    /// The keyframe clock counts hours from midnight of day 0: starting at
    /// 6 am and running two hours reads 8, and a day and a half later it
    /// reads 44 (8 pm on day 1), not 20.
    #[test]
    fn the_keyframe_clock_counts_from_the_first_midnight() {
        let mut w = WeatherSim::new(1, Climate::TEMPERATE_SPRING, 6.0).unwrap();
        assert_eq!(w.hours_since_start_of_day_zero(), 6.0);
        w.step(Seconds(2.0 * HOUR));
        assert!((w.hours_since_start_of_day_zero() - 8.0).abs() < 1e-9);
        w.step(Seconds(36.0 * HOUR));
        assert!((w.hours_since_start_of_day_zero() - 44.0).abs() < 1e-9);
        assert_eq!(w.state().day, 1);
    }
}
