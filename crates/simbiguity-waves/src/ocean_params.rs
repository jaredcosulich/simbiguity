//! Parameters and snapshot state for a spectral [`Ocean`](crate::Ocean) patch.

use crate::error::{non_negative, positive, WaveError};
use crate::spectrum::SpectrumKind;

/// Parameters that define one periodic spectral ocean patch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OceanParams {
    /// Wind speed at 10 m height, m/s.
    pub wind_speed: f64,
    /// Direction the wind blows *toward*, radians (`0` = `+x`, `π/2` = `+z`).
    pub wind_dir: f64,
    /// Fetch (open water distance wind has blown over), metres.
    pub fetch: f64,
    /// Water depth, metres.
    pub depth: f64,
    /// Side length of the periodic square patch, metres.
    pub patch_size: f64,
    /// Grid samples along each axis (power of two, `≥ 4`).
    pub resolution: usize,
    /// Deterministic RNG seed for initial complex Gaussian wave amplitudes.
    pub seed: u64,
    /// Horizontal choppiness scale `λ` (`0` = pure heightfield, `~1.0` = sharp crests).
    pub choppiness: f64,
    /// Jacobian folding threshold below which whitecap foam appears.
    pub foam_threshold: f64,
    /// Isotropic directional swell blend `0..=1`.
    pub swell: f64,
    /// Frequency spectrum family (JONSWAP or Pierson–Moskowitz).
    pub spectrum: SpectrumKind,
    /// Lower wavenumber cutoff `k_min` (rad/m) for cascade bandpass splitting.
    pub k_min: f64,
    /// Upper wavenumber cutoff `k_max` (rad/m) for cascade bandpass splitting.
    pub k_max: f64,
}

impl OceanParams {
    /// Sensible open-ocean defaults for `wind_speed` (m/s), `depth` (m),
    /// `patch_size` (m), `resolution` (power of two) and `seed`.
    pub fn open_sea(
        wind_speed: f64,
        depth: f64,
        patch_size: f64,
        resolution: usize,
        seed: u64,
    ) -> OceanParams {
        OceanParams {
            wind_speed,
            wind_dir: 0.35,
            fetch: 250_000.0,
            depth,
            patch_size,
            resolution,
            seed,
            choppiness: 1.15,
            foam_threshold: 0.62,
            swell: 0.12,
            spectrum: SpectrumKind::Jonswap,
            k_min: 0.0,
            k_max: f64::INFINITY,
        }
    }

    pub(crate) fn validate(self) -> Result<OceanParams, WaveError> {
        positive(self.wind_speed, "wind_speed")?;
        if !self.wind_dir.is_finite() {
            return Err(WaveError::InvalidParameter("wind_dir"));
        }
        if !(self.fetch > 0.0 && !self.fetch.is_nan()) {
            return Err(WaveError::InvalidParameter("fetch"));
        }
        if !(self.depth > 0.0 && !self.depth.is_nan()) {
            return Err(WaveError::InvalidParameter("depth"));
        }
        positive(self.patch_size, "patch_size")?;
        if self.resolution < 4 || !self.resolution.is_power_of_two() {
            return Err(WaveError::InvalidParameter("resolution"));
        }
        non_negative(self.choppiness, "choppiness")?;
        non_negative(self.foam_threshold, "foam_threshold")?;
        if !(self.swell.is_finite() && (0.0..=1.0).contains(&self.swell)) {
            return Err(WaveError::InvalidParameter("swell"));
        }
        if !(self.k_min.is_finite() && self.k_min >= 0.0) {
            return Err(WaveError::InvalidParameter("k_min"));
        }
        if self.k_max.is_nan() || self.k_max < self.k_min {
            return Err(WaveError::InvalidParameter("k_max"));
        }
        Ok(self)
    }
}

/// Snapshot of an [`Ocean`](crate::Ocean)'s time and configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OceanSnapshot {
    /// Simulation parameters.
    pub params: OceanParams,
    /// Current evaluation time in seconds.
    pub time: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `OceanParams::open_sea` validates cleanly while non-power-of-two
    /// grids, non-positive wind, out-of-range swell and inverted bands fail.
    #[test]
    fn open_sea_defaults_validate_and_bad_params_are_refused() {
        let ok = OceanParams::open_sea(10.0, 80.0, 200.0, 64, 1);
        assert!(ok.validate().is_ok());

        let mut bad_res = ok;
        bad_res.resolution = 48;
        assert_eq!(
            bad_res.validate(),
            Err(WaveError::InvalidParameter("resolution"))
        );

        let mut bad_wind = ok;
        bad_wind.wind_speed = 0.0;
        assert_eq!(
            bad_wind.validate(),
            Err(WaveError::InvalidParameter("wind_speed"))
        );

        let mut bad_swell = ok;
        bad_swell.swell = 1.5;
        assert_eq!(
            bad_swell.validate(),
            Err(WaveError::InvalidParameter("swell"))
        );

        let mut bad_band = ok;
        bad_band.k_min = 2.0;
        bad_band.k_max = 1.0;
        assert_eq!(
            bad_band.validate(),
            Err(WaveError::InvalidParameter("k_max"))
        );
    }
}
