//! Scene-wide surface weather state (`SurfaceWeather`) and GPU uniform packing.

use simbiguity_math::float::{clamp_f64, exp};

use crate::rain::wetness as rain_wetness;

use super::{MaterialWeather, FILM_DRY_TAU_S, PORE_DRY_TAU_S, PUDDLE_DRY_TAU_S};

/// Scene-wide surface weather forcing fed from the weather, moisture, and snow
/// simulations. All zeros by default ([`SurfaceWeather::NONE`]) so existing
/// scenes render bit-identically.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceWeather {
    /// Active rainfall rate in mm/h (`0.0` when dry or after rain stops).
    pub rain_rate_mm_h: f64,
    /// Seconds elapsed since rain last fell (`0.0` while raining).
    pub time_since_rain_s: f64,
    /// Capillary moisture soak fraction (`0..=1`) from `simbiguity-moisture`.
    pub soak: f64,
    /// Standing water fill level (`0..=1`) for hollows on horizontal surfaces.
    pub puddle_level: f64,
    /// Settled snow blanket coverage (`0..=1`) from `simbiguity-snow`.
    pub snow_accumulation: f64,
    /// Broadband snow albedo (`0.50..=0.95`; fresh ~`0.88`, aged ~`0.65`).
    pub snow_albedo: f64,
    /// Sparse ice-crystal specular sparkle strength (`0..=1`).
    pub snow_glint: f64,
    /// Ambient surface dust and crevice grime accumulation (`0..=1`).
    pub dust: f64,
    /// Horizontal wind velocity `(vx, vz)` in m/s (slants glass rain streaks).
    pub wind_xz: [f64; 2],
    /// Deterministic animation clock (seconds) for puddle ripples and glass drops.
    pub time_s: f64,
    /// Raindrops and streaks on the camera lens (`0..=1`, `0.0` = clean lens).
    pub lens_rain: f64,
}

#[inline(never)]
fn finite_nonneg(x: f64) -> f64 {
    if x.is_finite() {
        x.max(0.0)
    } else {
        0.0
    }
}

#[inline(never)]
fn finite_unit(x: f64) -> f64 {
    if x.is_finite() {
        SurfaceWeather::clamp_unit(x)
    } else {
        0.0
    }
}

impl SurfaceWeather {
    /// Dry, clean, unweathered defaults (zero GPU overhead when unused).
    pub const NONE: SurfaceWeather = SurfaceWeather {
        rain_rate_mm_h: 0.0,
        time_since_rain_s: 0.0,
        soak: 0.0,
        puddle_level: 0.0,
        snow_accumulation: 0.0,
        snow_albedo: 0.86,
        snow_glint: 0.55,
        dust: 0.0,
        wind_xz: [0.0, 0.0],
        time_s: 0.0,
        lens_rain: 0.0,
    };

    /// Derives scene surface-weather state directly from simulation outputs:
    ///
    /// - `rain_rate_mm_h` and `time_since_rain_s` from `simbiguity-weather`;
    /// - `moisture_soak` (`0..=1`, mean pore saturation) from `simbiguity-moisture`;
    /// - `snow_depth_m` (metres) and `snow_albedo` from `simbiguity-snow`;
    /// - `wind_xz` (m/s) and deterministic clock `time_s` (seconds).
    #[allow(clippy::too_many_arguments)]
    pub fn from_simulations(
        rain_rate_mm_h: f64,
        time_since_rain_s: f64,
        moisture_soak: f64,
        snow_depth_m: f64,
        snow_albedo: f64,
        dust: f64,
        wind_xz: [f64; 2],
        time_s: f64,
    ) -> SurfaceWeather {
        let rate = finite_nonneg(rain_rate_mm_h);
        let t_dry = if rate <= 0.0 {
            finite_nonneg(time_since_rain_s)
        } else {
            0.0
        };
        let soak_in = finite_unit(moisture_soak);
        let live_wet = rain_wetness(rate);
        let decayed_pore = soak_in * exp(-t_dry / PORE_DRY_TAU_S);
        let soak = clamp_f64(live_wet.max(decayed_pore), 0.0, 1.0);

        let rain_fill = clamp_f64(1.0 - exp(-rate / 4.5), 0.0, 1.0);
        let residual_puddle = if rate > 0.0 {
            rain_fill.max(soak * 0.85)
        } else {
            (soak_in * 0.88) * exp(-t_dry / PUDDLE_DRY_TAU_S)
        };

        let depth = finite_nonneg(snow_depth_m);
        let snow_accumulation = if depth > 0.0 {
            clamp_f64(1.0 - exp(-depth / 0.025), 0.0, 1.0)
        } else {
            0.0
        };
        let albedo = if snow_albedo.is_finite() {
            clamp_f64(snow_albedo, 0.50, 0.95)
        } else {
            0.86
        };
        let wx = if wind_xz[0].is_finite() {
            wind_xz[0]
        } else {
            0.0
        };
        let wz = if wind_xz[1].is_finite() {
            wind_xz[1]
        } else {
            0.0
        };
        SurfaceWeather {
            rain_rate_mm_h: rate,
            time_since_rain_s: t_dry,
            soak,
            puddle_level: clamp_f64(residual_puddle, 0.0, 1.0),
            snow_accumulation,
            snow_albedo: albedo,
            snow_glint: if snow_accumulation > 0.0 { 0.65 } else { 0.0 },
            dust: finite_unit(dust),
            wind_xz: [wx, wz],
            time_s: finite_nonneg(time_s),
            lens_rain: 0.0,
        }
    }

    /// Sets the camera-lens rain intensity (`0..=1`).
    pub fn with_lens_rain(mut self, strength: f64) -> SurfaceWeather {
        self.lens_rain = finite_unit(strength);
        self
    }

    /// Sets the standing puddle fill level (`0..=1`).
    pub fn with_puddle_level(mut self, level: f64) -> SurfaceWeather {
        self.puddle_level = finite_unit(level);
        self
    }

    /// Sets the dust and crevice grime accumulation (`0..=1`).
    pub fn with_dust(mut self, dust: f64) -> SurfaceWeather {
        self.dust = finite_unit(dust);
        self
    }

    /// `true` when any surface weather channel (rain, soak, puddles, snow,
    /// dust, or camera-lens rain) is non-zero.
    pub fn is_active(&self) -> bool {
        self.rain_rate_mm_h > 0.0
            || self.soak > 0.0
            || self.puddle_level > 0.0
            || self.snow_accumulation > 0.0
            || self.dust > 0.0
            || self.lens_rain > 0.0
    }

    /// `true` when camera-lens rain drops should run in the composite pass.
    pub fn has_lens_rain(&self) -> bool {
        self.lens_rain > 0.0
    }

    #[inline(never)]
    pub(super) fn clamp_unit(x: f64) -> f64 {
        clamp_f64(x, 0.0, 1.0)
    }

    #[inline(never)]
    pub(super) fn clamp_range(x: f64, lo: f64, hi: f64) -> f64 {
        clamp_f64(x, lo, hi)
    }

    /// Normalised active rain intensity (`0..=1`) driving puddle ripples and
    /// active glass drops. Strictly `0.0` once rain has stopped.
    pub fn active_rain_strength(&self) -> f64 {
        if self.rain_rate_mm_h > 0.0 && self.rain_rate_mm_h.is_finite() {
            Self::clamp_unit(1.0 - exp(-self.rain_rate_mm_h / 6.0))
        } else {
            0.0
        }
    }

    /// Effective wetness (`0..=1`) for a surface carrying `mat`, accounting for
    /// rain rate, exposure, capillary soak, and faster surface drying on sealed
    /// non-porous materials than on porous masonry/soil.
    pub fn effective_wetness(&self, mat: &MaterialWeather) -> f64 {
        let exp_f = Self::clamp_unit(f64::from(mat.exposure));
        if exp_f <= 0.0 {
            return 0.0;
        }
        let live = rain_wetness(self.rain_rate_mm_h);
        let p = Self::clamp_unit(f64::from(mat.porosity));
        let t_dry = if self.rain_rate_mm_h > 0.0 {
            0.0
        } else {
            self.time_since_rain_s.max(0.0)
        };
        // Sealed surfaces shed their surface film quickly (~20 min); porous
        // substrates hold capillary soak much longer (~1.5 h).
        let tau = FILM_DRY_TAU_S + (PORE_DRY_TAU_S - FILM_DRY_TAU_S) * p;
        let residual = Self::clamp_unit(self.soak) * exp(-t_dry / tau);
        Self::clamp_unit(live.max(residual) * exp_f)
    }

    /// Packs `(u_weatherSurface, u_weatherSnow, u_weatherAnim)` for a PBR draw.
    #[inline(never)]
    pub fn material_uniforms(
        &self,
        mat: &MaterialWeather,
        has_height_map: bool,
        packed_surface: bool,
    ) -> ([f32; 4], [f32; 4], [f32; 4]) {
        if !mat.is_active() {
            return ([0.0; 4], [0.0; 4], [0.0; 4]);
        }
        let exposure = Self::clamp_unit(f64::from(mat.exposure));
        let porosity = Self::clamp_unit(f64::from(mat.porosity));
        let wet = self.effective_wetness(mat);
        let puddle =
            Self::clamp_unit(self.puddle_level * f64::from(mat.puddle_capacity) * exposure);
        let dust = Self::clamp_unit(self.dust * f64::from(mat.dust_retention));
        let snow_cov = Self::clamp_unit(self.snow_accumulation * exposure);
        let rain_str = self.active_rain_strength();
        let wind_slant = Self::clamp_range(self.wind_xz[0] / 12.0, -1.0, 1.0);
        let flags = u32::from(has_height_map)
            | (u32::from(packed_surface) << 1)
            | (u32::from(mat.full_puddle_sheet) << 2);

        (
            [wet as f32, porosity as f32, puddle as f32, dust as f32],
            [
                snow_cov as f32,
                Self::clamp_range(self.snow_albedo, 0.50, 0.95) as f32,
                Self::clamp_unit(self.snow_glint) as f32,
                exposure as f32,
            ],
            [
                rain_str as f32,
                self.time_s as f32,
                wind_slant as f32,
                flags as f32,
            ],
        )
    }

    /// Packs `u_glassRain` (`[intensity, time_s, wind_slant, scale]`) for a
    /// transmissive window or glass pane in `transmission.frag`.
    #[inline(never)]
    pub fn glass_rain_uniform(&self, mat: &MaterialWeather) -> [f32; 4] {
        let g = Self::clamp_unit(f64::from(mat.glass_rain));
        if g <= 0.0 {
            return [0.0; 4];
        }
        let exp_f = Self::clamp_unit(f64::from(mat.exposure));
        let rain = self.active_rain_strength();
        let intensity = Self::clamp_unit(g * exp_f * rain.max(self.soak * 0.65));
        if intensity <= 0.0 {
            return [0.0; 4];
        }
        let slant = Self::clamp_range((self.wind_xz[0] + self.wind_xz[1]) / 14.0, -0.65, 0.65);
        [intensity as f32, self.time_s as f32, slant as f32, 1.0]
    }

    /// Packs `u_glassRain` (`[lens_intensity, time_s, wind_slant, 1.0]`) for
    /// camera-lens raindrops in `composite.frag`.
    pub fn lens_rain_uniform(&self) -> [f32; 4] {
        let strength = Self::clamp_unit(self.lens_rain);
        if strength <= 0.0 {
            return [0.0; 4];
        }
        let slant = Self::clamp_range(self.wind_xz[0] / 14.0, -0.5, 0.5);
        [strength as f32, self.time_s as f32, slant as f32, 1.0]
    }
}

impl Default for SurfaceWeather {
    fn default() -> SurfaceWeather {
        SurfaceWeather::NONE
    }
}
