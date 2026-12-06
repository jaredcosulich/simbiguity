//! Numbers worked out *from* the weather: how much daylight gets through
//! the cloud, the dew point, how cold the wind makes it feel, and how fast
//! the raindrops fall.
//!
//! Each one is a published empirical formula or a table of measurements,
//! cited where it is defined, so a learner can check the numbers by hand.

use simbiguity_math::float::{exp, ln};

/// `x` raised to `p`, for `x > 0` (`0` for `x <= 0`).
pub(crate) fn powf(x: f64, p: f64) -> f64 {
    if x <= 0.0 {
        0.0
    } else {
        exp(p * ln(x))
    }
}

/// The fraction of clear-sky daylight (sun plus sky, on flat ground) that
/// still arrives under cloud cover `n`, where `n` is the fraction of the
/// sky covered, `0..=1` (meteorologists count it in eighths, *oktas*:
/// `n = oktas / 8`).
///
/// This is the Kasten–Czeplak formula, fitted to ten years of hourly
/// measurements at Hamburg:
///
/// `G / G_clear = 1 − 0.75 · n^3.4`
///
/// The high power means a few scattered clouds barely matter (half cover
/// still lets through 93%) and the light only collapses as the last gaps
/// close: a fully overcast sky lets through a quarter.
///
/// Kasten, F. & Czeplak, G. (1980), *Solar and terrestrial radiation
/// dependent on the amount and type of cloud*, Solar Energy 24, 177–189.
pub fn cloud_transmission(n: f64) -> f64 {
    let n = clamp01(n);
    1.0 - 0.75 * powf(n, 3.4)
}

/// Clear-sky daylight split under cloud cover `n`: the direct beam and the
/// diffuse (sky) light, in the same units as the inputs (lux or W/m²).
///
/// The total follows [`cloud_transmission`]. The beam gets through only
/// where the sky is clear, so on average it scales with `1 − n`. Whatever
/// of the total is not beam arrives as diffuse light scattered by the
/// cloud. That is why a broken-cloud sky is *brighter* all round than a
/// clear blue one, and why an overcast day casts no shadows.
pub fn split_daylight(clear_direct: f64, clear_diffuse: f64, n: f64) -> (f64, f64) {
    let n = clamp01(n);
    let direct = clear_direct.max(0.0) * (1.0 - n);
    let total = (clear_direct.max(0.0) + clear_diffuse.max(0.0)) * cloud_transmission(n);
    (direct, (total - direct).max(0.0))
}

/// Magnus coefficient `a` (dimensionless), Sonntag (1990), over water.
const MAGNUS_A: f64 = 17.62;
/// Magnus coefficient `b`, °C.
const MAGNUS_B: f64 = 243.12;
/// Saturation vapour pressure at 0 °C, hPa.
const MAGNUS_E0: f64 = 6.112;

/// The most water vapour air at `temperature_c` °C can hold, as a partial
/// pressure in hectopascals (hPa).
///
/// Uses the Magnus formula `e_s = 6.112 · exp(17.62·T / (243.12 + T))`
/// (coefficients from Sonntag, 1990; good to 0.1% from −45 °C to 60 °C).
/// It roughly doubles every 10 °C, which is why warm air can carry so much
/// more rain.
pub fn saturation_vapour_pressure(temperature_c: f64) -> f64 {
    MAGNUS_E0 * exp(MAGNUS_A * temperature_c / (MAGNUS_B + temperature_c))
}

/// The dew point, °C: the temperature the air would have to cool to for
/// its water vapour to start condensing (dew on the grass, mist on a cold
/// window). `relative_humidity` is a fraction, `0..=1`.
///
/// Inverting the Magnus formula gives
/// `γ = ln(RH) + a·T/(b + T)`, `T_d = b·γ / (a − γ)`.
/// At 20 °C and 50% humidity the dew point is 9.26 °C. A humidity of 0
/// has no dew point; it is treated as 0.1% to stay finite.
pub fn dew_point(temperature_c: f64, relative_humidity: f64) -> f64 {
    let rh = relative_humidity.clamp(0.001, 1.0);
    let gamma = ln(rh) + MAGNUS_A * temperature_c / (MAGNUS_B + temperature_c);
    MAGNUS_B * gamma / (MAGNUS_A - gamma)
}

/// The relative humidity (`0..=1`) of air at `temperature_c` whose dew
/// point is `dew_point_c`: how full the air is of the water it could hold,
/// `e_s(T_d) / e_s(T)`. A dew point above the temperature is capped at 1
/// (the extra would already have condensed).
pub fn relative_humidity(temperature_c: f64, dew_point_c: f64) -> f64 {
    clamp01(saturation_vapour_pressure(dew_point_c) / saturation_vapour_pressure(temperature_c))
}

/// How cold it feels, °C, at air temperature `temperature_c` in a wind of
/// `wind_speed` m/s measured 10 m up.
///
/// The 2001 North American wind chill index (Osczevski & Bluestein), with
/// the speed `V` in km/h:
///
/// `WCI = 13.12 + 0.6215·T − 11.37·V^0.16 + 0.3965·T·V^0.16`
///
/// It is the still-air temperature that would chill bare skin as fast. The
/// formula is only defined at or below 10 °C and above 4.8 km/h (1.3 m/s);
/// outside that it returns the air temperature unchanged.
pub fn wind_chill(temperature_c: f64, wind_speed: f64) -> f64 {
    let v = wind_speed * 3.6;
    if temperature_c > 10.0 || v < 4.8 {
        return temperature_c;
    }
    let v16 = powf(v, 0.16);
    13.12 + 0.6215 * temperature_c - 11.37 * v16 + 0.3965 * temperature_c * v16
}

/// Gunn and Kinzer's measured terminal speeds of raindrops in still air at
/// sea level: (diameter mm, speed m/s).
///
/// Gunn, R. & Kinzer, G. D. (1949), *The terminal velocity of fall for
/// water droplets in stagnant air*, Journal of Meteorology 6, 243–248.
pub const GUNN_KINZER: [(f64, f64); 30] = [
    (0.1, 0.27),
    (0.2, 0.72),
    (0.3, 1.17),
    (0.4, 1.62),
    (0.5, 2.06),
    (0.6, 2.47),
    (0.7, 2.87),
    (0.8, 3.27),
    (0.9, 3.67),
    (1.0, 4.03),
    (1.2, 4.64),
    (1.4, 5.17),
    (1.6, 5.65),
    (1.8, 6.09),
    (2.0, 6.49),
    (2.2, 6.90),
    (2.4, 7.27),
    (2.6, 7.57),
    (2.8, 7.82),
    (3.0, 8.06),
    (3.2, 8.26),
    (3.4, 8.44),
    (3.6, 8.60),
    (3.8, 8.72),
    (4.0, 8.83),
    (4.4, 8.98),
    (4.8, 9.07),
    (5.2, 9.12),
    (5.6, 9.16),
    (5.8, 9.17),
];

/// How fast a raindrop of `diameter_mm` falls once air drag balances its
/// weight, m/s, read off [`GUNN_KINZER`]'s measurements by straight-line
/// interpolation.
///
/// Small drops fall slowly (drizzle drifts), but the speed levels off near
/// 9 m/s: big drops flatten into a bun shape, which raises their drag, and
/// above about 6 mm they break up. A 2 mm drop falls at 6.49 m/s. Sizes
/// outside the table are held at its ends.
pub fn raindrop_fall_speed(diameter_mm: f64) -> f64 {
    let first = GUNN_KINZER[0];
    if diameter_mm.is_nan() || diameter_mm <= first.0 {
        return first.1;
    }
    for pair in GUNN_KINZER.windows(2) {
        let (d0, v0) = pair[0];
        let (d1, v1) = pair[1];
        if diameter_mm <= d1 {
            return v0 + (v1 - v0) * (diameter_mm - d0) / (d1 - d0);
        }
    }
    GUNN_KINZER[GUNN_KINZER.len() - 1].1
}

/// The median-volume raindrop diameter, mm, in rain falling at
/// `rain_mm_per_h`: half the water arrives in drops bigger than this.
///
/// Marshall and Palmer (1948) found that drop sizes follow an exponential
/// distribution whose slope is `Λ = 4.1 · R^−0.21` per mm. Its median
/// volume diameter is `D₀ = 3.67 / Λ ≈ 0.895 · R^0.21`: about 1 mm in
/// light rain and 2 mm in a downpour. Zero rain gives zero.
pub fn median_drop_diameter(rain_mm_per_h: f64) -> f64 {
    if rain_mm_per_h.is_nan() || rain_mm_per_h <= 0.0 {
        return 0.0;
    }
    3.67 / 4.1 * powf(rain_mm_per_h, 0.21)
}

/// `x` held to `0..=1` (NaN becomes 0).
pub(crate) fn clamp01(x: f64) -> f64 {
    if x.is_nan() {
        0.0
    } else {
        x.clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Kasten–Czeplak at full cover: 1 − 0.75 · 1^3.4 = 0.25. A completely
    /// overcast sky lets through a quarter of clear-sky daylight.
    #[test]
    fn overcast_sky_lets_through_a_quarter() {
        assert!((cloud_transmission(1.0) - 0.25).abs() <= 1e-6);
    }

    /// With no cloud (n = 0) nothing is taken away: the transmission is 1.
    #[test]
    fn clear_sky_is_not_dimmed() {
        assert!((cloud_transmission(0.0) - 1.0).abs() <= 1e-9);
    }

    /// The n^3.4 curve: half cover costs only 7% (1 − 0.75·0.5^3.4 = 0.9290)
    /// while three-quarters costs 28% (0.7180). Light falls fast only as the
    /// last gaps close.
    #[test]
    fn scattered_cloud_barely_dims_the_day() {
        assert!((cloud_transmission(0.5) - 0.928_95).abs() < 1e-4);
        assert!((cloud_transmission(0.75) - 0.718_0).abs() < 1e-3);
        assert!(cloud_transmission(0.25) > 0.99);
    }

    /// Under full cloud the beam is gone and all the light that remains is
    /// diffuse: 100 klx sun + 20 klx sky becomes 0 + 30 klx. Clear sky
    /// leaves the split untouched.
    #[test]
    fn overcast_light_is_all_diffuse() {
        let (d, s) = split_daylight(100_000.0, 20_000.0, 1.0);
        assert_eq!(d, 0.0);
        assert!((s - 30_000.0).abs() < 1e-6);
        assert_eq!(
            split_daylight(100_000.0, 20_000.0, 0.0),
            (100_000.0, 20_000.0)
        );
    }

    /// Magnus formula worked example: at 20 °C and 50% humidity,
    /// γ = ln 0.5 + 17.62·20/263.12 = 0.6462 and
    /// T_d = 243.12·0.6462/(17.62 − 0.6462) = 9.26 °C.
    #[test]
    fn dew_point_at_twenty_degrees_half_humidity() {
        assert!((dew_point(20.0, 0.5) - 9.26).abs() <= 0.05);
    }

    /// Saturated air (100% humidity) is already at its dew point, and the
    /// humidity worked back from that dew point is 100% again.
    #[test]
    fn saturated_air_is_at_its_dew_point() {
        assert!((dew_point(15.0, 1.0) - 15.0).abs() < 1e-9);
        let td = dew_point(25.0, 0.4);
        assert!((relative_humidity(25.0, td) - 0.4).abs() < 1e-9);
    }

    /// Saturation vapour pressure is 6.112 hPa at 0 °C and, by Magnus,
    /// 6.112·exp(17.62·20 / 263.12) = 23.33 hPa at 20 °C: within 0.3% of
    /// the steam tables' 23.39. Warm air holds far more water.
    #[test]
    fn warm_air_holds_more_water() {
        assert!((saturation_vapour_pressure(0.0) - 6.112).abs() < 1e-9);
        assert!((saturation_vapour_pressure(20.0) - 23.326).abs() < 0.01);
        assert!((saturation_vapour_pressure(20.0) - 23.39).abs() / 23.39 < 0.003);
    }

    /// Environment Canada's wind chill table: −10 °C in a 20 km/h wind
    /// (5.556 m/s) feels like −17.9 °C. Warm or still air is unchanged.
    #[test]
    fn wind_chill_matches_the_published_table() {
        assert!((wind_chill(-10.0, 20.0 / 3.6) - (-17.9)).abs() < 0.05);
        assert_eq!(wind_chill(15.0, 10.0), 15.0);
        assert_eq!(wind_chill(0.0, 1.0), 0.0);
    }

    /// Gunn and Kinzer measured a 2 mm raindrop falling at 6.49 m/s.
    #[test]
    fn two_millimetre_raindrop_falls_at() {
        assert!((raindrop_fall_speed(2.0) / 6.49 - 1.0).abs() <= 0.03);
    }

    /// Between measurements the speed is interpolated (1.1 mm sits halfway
    /// between 4.03 and 4.64 m/s), it never falls as drops grow, and it
    /// levels off at 9.17 m/s for the biggest drops.
    #[test]
    fn fall_speed_rises_then_levels_off() {
        assert!((raindrop_fall_speed(1.1) - 4.335).abs() < 1e-9);
        let mut last = 0.0;
        for i in 0..80 {
            let v = raindrop_fall_speed(f64::from(i) * 0.1);
            assert!(v >= last);
            last = v;
        }
        assert_eq!(raindrop_fall_speed(9.0), 9.17);
    }

    /// Marshall–Palmer: at 1 mm/h the median drop is 0.895 mm; at 25 mm/h,
    /// 0.895 · 25^0.21 = 1.76 mm. No rain, no drops.
    #[test]
    fn heavier_rain_has_bigger_drops() {
        assert!((median_drop_diameter(1.0) - 0.895).abs() < 1e-3);
        assert!((median_drop_diameter(25.0) - 1.762).abs() < 0.01);
        assert_eq!(median_drop_diameter(0.0), 0.0);
    }
}
