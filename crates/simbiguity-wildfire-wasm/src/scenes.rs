//! Interactive wildfire landscape presets coupling `simbiguity-wildfire`,
//! `simbiguity-terrain`, and `simbiguity-wind`.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::{clamp_f64, sqrt};
use simbiguity_math::{Vec2, Vec3};
use simbiguity_wildfire::{CellBurnState, TerrainGrid, Wildfire, WildfireError};
use simbiguity_wind::WindField;

pub use crate::presets::PresetKind;
use crate::presets::{
    build_terrain_and_fuels, downsample_for_wind, CELL_SIZE_M, GRID_H, GRID_W, WIND_CELL_M, WIND_H,
    WIND_LAYERS, WIND_W,
};

/// Midflame wind adjustment height above terrain surface (m).
const MIDFLAME_REF_HEIGHT_M: f64 = 2.0;

/// Active wildfire demo scene holding the coupled engines and flat JS buffers.
pub struct WildfireScene {
    /// Active preset kind.
    pub kind: PresetKind,
    /// Underlying Rothermel + MTT wildfire engine.
    pub fire: Wildfire,
    /// Coupled mass-consistent terrain wind field (`simbiguity-wind`).
    pub wind: WindField,
    /// Configured 10 m wind speed (m/s).
    pub wind_speed_m_s: f64,
    /// Configured meteorological wind direction (degrees from North).
    pub wind_from_deg: f64,
    /// Configured dead 1-hour fuel moisture fraction.
    pub dead_moisture: f64,
    /// Burn state packed as `u8` (`0=unburned, 1=burning, 2=burned`) for JS rendering.
    pub burn_u8: Vec<u8>,
    /// Fuel model codes packed as `u16` (`0=firebreak, 1=grass, 4=shrub, 10=timber`, ...).
    pub fuel_u16: Vec<u16>,
    /// Dead 1-hour moisture array for water-drop overlay rendering.
    pub moisture_f64: Vec<f64>,
    /// Flat summary readouts buffer (`12` values) read by JS.
    pub readouts: [f64; 12],
}

impl WildfireScene {
    /// Builds one of the six curated wildfire scenes with initial overrides.
    pub fn build(
        kind: PresetKind,
        wind_speed_m_s: f64,
        wind_from_deg: f64,
        dead_moisture: f64,
        fuel_override: u16,
    ) -> Result<Self, WildfireError> {
        let (heights, mut fuel_codes, turbulence_scale) = build_terrain_and_fuels(kind);
        if fuel_override > 0 && matches!(kind, PresetKind::FlatGrass | PresetKind::WindEllipse) {
            let _ = simbiguity_wildfire::FuelModel::by_code(fuel_override)?;
            fuel_codes.fill(fuel_override);
        }

        let grid = TerrainGrid::new(GRID_W, GRID_H, CELL_SIZE_M, heights.clone())?;
        let mut fire = Wildfire::new(grid, &fuel_codes, 0xF1AE_2026)?;
        let moisture = clamp_f64(dead_moisture, 0.01, 0.60);
        fire.set_dead_moisture(moisture)?;

        let (w_heights, w_z0) = downsample_for_wind(&heights, &fuel_codes);
        let mut wind = WindField::with_layers(
            WIND_W,
            WIND_H,
            WIND_LAYERS,
            180.0,
            &w_heights,
            WIND_CELL_M,
            &w_z0,
            None,
            0x00D1_5701,
        )
        .map_err(|_| WildfireError::InvalidParameter {
            name: "wind_field",
            reason: "failed to construct coupled wind field",
        })?;
        let _ = wind.set_turbulence_scale(turbulence_scale);

        let clamped_wind = clamp_f64(wind_speed_m_s, 0.0, 25.0);
        if clamped_wind > 0.0 {
            let _ = wind.set_mean_wind(clamped_wind, wind_from_deg, 10.0);
        }

        let spotting = matches!(
            kind,
            PresetKind::Landscape | PresetKind::FirebreakHold | PresetKind::FirebreakBreach
        );
        fire.set_spotting_enabled(spotting);

        let mut scene = Self {
            kind,
            fire,
            wind,
            wind_speed_m_s: clamped_wind,
            wind_from_deg,
            dead_moisture: moisture,
            burn_u8: vec![0; GRID_W * GRID_H],
            fuel_u16: vec![0; GRID_W * GRID_H],
            moisture_f64: vec![moisture; GRID_W * GRID_H],
            readouts: [0.0; 12],
        };

        scene.couple_wind_into_fire()?;
        scene.apply_initial_ignition()?;
        scene.sync_buffers();
        Ok(scene)
    }

    fn apply_initial_ignition(&mut self) -> Result<(), WildfireError> {
        let w_m = GRID_W as f64 * CELL_SIZE_M;
        let h_m = GRID_H as f64 * CELL_SIZE_M;
        match self.kind {
            PresetKind::Landscape => {
                let _ = self.fire.ignite(w_m * 0.24, h_m * 0.56)?;
            }
            PresetKind::FlatGrass => {
                let _ = self.fire.ignite(w_m * 0.50, h_m * 0.50)?;
            }
            PresetKind::WindEllipse => {
                let _ = self.fire.ignite(w_m * 0.22, h_m * 0.50)?;
            }
            PresetKind::Hillside => {
                let _ = self.fire.ignite(w_m * 0.34, h_m * 0.50)?;
            }
            PresetKind::FirebreakHold | PresetKind::FirebreakBreach => {
                for i in 0..5 {
                    let frac = 0.36 + (i as f64) * 0.07;
                    let _ = self.fire.ignite(w_m * 0.24, h_m * frac)?;
                }
            }
        }
        Ok(())
    }

    /// Samples `simbiguity-wind` at midflame height across the landscape and
    /// feeds the horizontal wind vectors into `simbiguity-wildfire`.
    fn couple_wind_into_fire(&mut self) -> Result<(), WildfireError> {
        if self.wind_speed_m_s <= 1e-9 {
            return self.fire.set_wind(0.0, 0.0);
        }
        let wind = &self.wind;
        let heights = self.fire.heights().to_vec();
        let w = GRID_W;
        let h = GRID_H;
        let dx = CELL_SIZE_M;
        self.fire.set_wind_from_fn(|x_m, z_m| {
            let col = clamp_f64(x_m / dx, 0.0, (w - 1) as f64) as usize;
            let row = clamp_f64(z_m / dx, 0.0, (h - 1) as f64) as usize;
            let elev = heights[row * w + col];
            let v = wind.wind_at(Vec3::new(x_m, elev + MIDFLAME_REF_HEIGHT_M, z_m));
            Vec2::new(v.x, v.z)
        })
    }

    /// Advances the coupled wind and wildfire engines by `steps` steps of `dt` seconds.
    pub fn step(&mut self, steps: u32, dt: f64) -> Result<(), WildfireError> {
        if !dt.is_finite() || dt <= 0.0 {
            return Err(WildfireError::InvalidParameter {
                name: "dt",
                reason: "must be finite and > 0",
            });
        }
        let step_count = steps.min(6_000);
        for _ in 0..step_count {
            self.wind.step(Seconds(dt));
            self.fire.step(Seconds(dt));
        }
        self.sync_buffers();
        Ok(())
    }

    /// Updates wind speed (10 m reference, m/s) and direction (degrees from North).
    pub fn set_wind(&mut self, speed_m_s: f64, from_deg: f64) -> Result<(), WildfireError> {
        let speed = clamp_f64(speed_m_s, 0.0, 25.0);
        self.wind_speed_m_s = speed;
        self.wind_from_deg = from_deg;
        let _ = self.wind.set_mean_wind(speed, from_deg, 10.0);
        self.couple_wind_into_fire()?;
        self.sync_buffers();
        Ok(())
    }

    /// Updates uniform dead 1-hour fuel moisture fraction.
    pub fn set_moisture(&mut self, dead_1h: f64) -> Result<(), WildfireError> {
        let m = clamp_f64(dead_1h, 0.01, 0.60);
        self.dead_moisture = m;
        self.fire.set_dead_moisture(m)?;
        self.sync_buffers();
        Ok(())
    }

    /// Ignites at world coordinates `(x_m, z_m)`.
    pub fn ignite(&mut self, x_m: f64, z_m: f64) -> Result<(), WildfireError> {
        let _ = self.fire.ignite(x_m, z_m)?;
        self.sync_buffers();
        Ok(())
    }

    /// Cuts a mineral-earth firebreak segment between `(x0, z0)` and `(x1, z1)`.
    pub fn cut_firebreak(
        &mut self,
        x0_m: f64,
        z0_m: f64,
        x1_m: f64,
        z1_m: f64,
        half_width_m: f64,
    ) -> Result<(), WildfireError> {
        let _ = self
            .fire
            .cut_firebreak_line(x0_m, z0_m, x1_m, z1_m, half_width_m)?;
        self.sync_buffers();
        Ok(())
    }

    /// Drops water/retardant in a circle centred at `(x_m, z_m)`.
    pub fn drop_water(
        &mut self,
        x_m: f64,
        z_m: f64,
        radius_m: f64,
        moisture_boost: f64,
    ) -> Result<(), WildfireError> {
        let _ = self.fire.drop_water(x_m, z_m, radius_m, moisture_boost)?;
        self.sync_buffers();
        Ok(())
    }

    fn sync_buffers(&mut self) {
        for (dst, &st) in self.burn_u8.iter_mut().zip(self.fire.burn_states().iter()) {
            *dst = match st {
                CellBurnState::Unburned => 0,
                CellBurnState::Burning => 1,
                CellBurnState::Burned => 2,
            };
        }
        self.fuel_u16.copy_from_slice(self.fire.fuel_codes());
        for (dst, m) in self
            .moisture_f64
            .iter_mut()
            .zip(self.fire.moisture().iter())
        {
            *dst = m.dead_1h;
        }

        let st = self.fire.state();
        let lb = self.fire.measure_aspect_ratio();
        let mut mean_midflame = 0.0;
        let wx = self.fire.wind_x();
        let wz = self.fire.wind_z();
        if !wx.is_empty() {
            for i in 0..wx.len() {
                mean_midflame += sqrt(wx[i] * wx[i] + wz[i] * wz[i]);
            }
            mean_midflame /= wx.len() as f64;
        }

        self.readouts[0] = st.elapsed_s;
        self.readouts[1] = st.peak_spread_rate_m_s;
        self.readouts[2] = st.peak_intensity_kw_m;
        self.readouts[3] = st.peak_flame_length_m;
        self.readouts[4] = st.affected_area_m2 / 10_000.0;
        self.readouts[5] = st.burning_cells as f64;
        self.readouts[6] = st.burned_cells as f64;
        self.readouts[7] = lb;
        self.readouts[8] = self.wind_speed_m_s;
        self.readouts[9] = mean_midflame;
        self.readouts[10] = self.dead_moisture * 100.0;
        self.readouts[11] = st.spot_ignitions as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies all six coupled terrain+wind+wildfire presets build, step, and handle interventions.
    #[test]
    fn all_six_presets_build_step_and_accept_interventions() {
        for code in 0..=5 {
            let kind = PresetKind::from_code(code).expect("valid preset code");
            let mut scene = WildfireScene::build(kind, 6.0, 270.0, 0.06, 0).expect("build");
            scene.step(20, 1.0).expect("step");
            assert!(scene.readouts[0] >= 20.0);
            assert!(scene.readouts[5] + scene.readouts[6] >= 1.0);
        }
        assert!(PresetKind::from_code(99).is_none());

        let mut scene =
            WildfireScene::build(PresetKind::Landscape, 7.5, 270.0, 0.06, 0).expect("landscape");
        scene.set_wind(10.0, 180.0).expect("set_wind");
        scene.set_moisture(0.08).expect("set_moisture");
        scene.ignite(120.0, 140.0).expect("ignite");
        scene
            .cut_firebreak(180.0, 40.0, 180.0, 240.0, 6.0)
            .expect("cut_firebreak");
        scene
            .drop_water(140.0, 140.0, 12.0, 0.35)
            .expect("drop_water");
        scene.step(10, 1.0).expect("step after interventions");
        assert!(scene.step(1, -1.0).is_err());
    }
}
