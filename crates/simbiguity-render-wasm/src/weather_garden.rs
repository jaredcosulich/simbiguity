//! Real-time coupled travelling wind field and garden grass oscillator grid
//! for [`crate::weather_coupling`].

use std::string::String;
use std::vec::Vec;

use simbiguity_math::float::sqrt;
use simbiguity_math::{Vec2, Vec3};
use simbiguity_plants::{GrassConfig, GrassField, WindField};
use simbiguity_weather::Gusts;

use crate::weather_coupling::{
    Stage, GARDEN_GRID_COLS, GARDEN_GRID_ROWS, GARDEN_ORIGIN_XZ, GARDEN_SPAN_XZ, WINDOW_SAMPLE_POS,
};

/// Real-time coupled wind and garden-grass state: one travelling [`WindField`]
/// (Taylor's frozen turbulence) drives both the `24 × 16` [`GrassField`] and
/// the window sample fed to the room's curtain.
#[derive(Debug, Clone)]
pub struct GardenWind {
    wind_field: WindField,
    grass_field: GrassField,
    gusts: Gusts,
}

impl GardenWind {
    /// Creates the travelling wind field, `24 × 16` garden grass oscillator
    /// grid (`x ∈ [3.4, 11.4] m`, `z ∈ [−4, 4] m`), and gust stream from `seed`.
    #[inline(never)]
    pub fn new(seed: u32) -> Result<Self, String> {
        let wind_field = WindField::new(u64::from(seed) ^ 0x571D_6A55);
        let grass_cfg = GrassConfig {
            cols: GARDEN_GRID_COLS,
            rows: GARDEN_GRID_ROWS,
            origin_xz: Vec2::new(GARDEN_ORIGIN_XZ[0], GARDEN_ORIGIN_XZ[1]),
            span_xz: Vec2::new(GARDEN_SPAN_XZ[0], GARDEN_SPAN_XZ[1]),
            blade_frequency_hz: 2.3,
            damping_ratio: 0.34,
            drag_sensitivity: 0.014,
        };
        let grass_field =
            GrassField::new(grass_cfg).map_err(|_| String::from("cannot create garden grass"))?;
        Ok(Self {
            wind_field,
            grass_field,
            gusts: Gusts::new(u64::from(seed)),
        })
    }

    /// Steps gusts, advects the travelling wind field, and steps the garden
    /// grass oscillators in the fixed order:
    /// [`Stage::GustsAdvance`] → [`Stage::WindFieldStep`] → [`Stage::GrassFieldStep`].
    pub fn tick(&mut self, dt: f64, mean_room_wind: Vec2, gustiness: f64) {
        self.tick_dyn(dt, mean_room_wind, gustiness, &mut |_| {});
    }

    /// Like [`Self::tick`], notifying `on_stage` as each stage runs.
    pub fn tick_with_probe(
        &mut self,
        dt: f64,
        mean_room_wind: Vec2,
        gustiness: f64,
        mut on_stage: impl FnMut(Stage),
    ) {
        self.tick_dyn(dt, mean_room_wind, gustiness, &mut on_stage);
    }

    #[inline(never)]
    pub(crate) fn tick_dyn(
        &mut self,
        dt: f64,
        mean_room_wind: Vec2,
        gustiness: f64,
        on_stage: &mut dyn FnMut(Stage),
    ) {
        if !(dt.is_finite() && dt > 0.0) {
            return;
        }
        on_stage(Stage::GustsAdvance);
        self.gusts.advance(dt);
        let factor = self.gusts.factor(gustiness);
        let base_speed =
            sqrt(mean_room_wind.x * mean_room_wind.x + mean_room_wind.y * mean_room_wind.y);
        let gust_boost = base_speed * (factor - 1.0).max(0.0);

        on_stage(Stage::WindFieldStep);
        self.wind_field.set_wind(mean_room_wind, gust_boost);
        self.wind_field.step(dt);

        on_stage(Stage::GrassFieldStep);
        let wf = &self.wind_field;
        self.grass_field.step_with(dt, |pos| wf.wind_at(pos));
    }

    /// Instantaneous outdoor wind velocity (m/s, room frame) at the window
    /// opening ([`WINDOW_SAMPLE_POS`]).
    pub fn wind_at_window(&self) -> Vec3 {
        self.wind_field.wind_at(WINDOW_SAMPLE_POS)
    }

    /// Instantaneous outdoor wind velocity (m/s, room frame) at world position `pos`.
    pub fn wind_at(&self, pos: Vec3) -> Vec3 {
        self.wind_field.wind_at(pos)
    }

    /// Packs the `24 × 16` grass bend tiles into RGBA8 words for `GrassLayer::bend_texels`.
    pub fn pack_bend(&self, out: &mut Vec<u32>) {
        self.grass_field.pack_bend_rgba8(out);
    }

    /// Underlying `24 × 16` [`GrassField`].
    pub fn grass_field(&self) -> &GrassField {
        &self.grass_field
    }

    /// Underlying travelling [`WindField`].
    pub fn wind_field(&self) -> &WindField {
        &self.wind_field
    }
}
