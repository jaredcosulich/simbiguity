//! Coupled `simbiguity-moisture` Richards soil slice + `simbiguity-plants`
//! ArchiSimple root architecture and Feddes water-uptake subsystem for
//! [`crate::GardenView`].

use std::vec;
use std::vec::Vec;

use simbiguity_math::{Vec2, Vec3};
use simbiguity_moisture::{AmbientAir, Sheet, SheetMaterial};
use simbiguity_plants::{PlantError, RootSystem, SoilGrid, SoilRetention, SpeciesKind};

use crate::roots_pack::{clamp_f64, flip_soil_rows, pack_root_system, plant_daily_demand};
pub use crate::roots_pack::{
    RootMode, RootReadouts, SOIL_CELL_M, SOIL_DEPTH_M, SOIL_HALF_W_M, SOIL_NX, SOIL_NY,
    SOIL_THICKNESS_M,
};

/// Coupled Richards soil sheet (`simbiguity-moisture`) + ArchiSimple root
/// system(s) (`simbiguity-plants`) backing the garden cut-away soil panel.
pub struct RootSubsystem {
    mode: RootMode,
    species_kind: SpeciesKind,
    seed: u64,
    retention: SoilRetention,
    sheet: Sheet,
    soil: SoilGrid,
    primary: RootSystem,
    neighbour: Option<RootSystem>,
    drought_level: f64,
    uptake_m3_day: f64,
    demand_m3_day: f64,
    wilting_fraction: f64,
    mean_potential_mpa: f64,
    /// Packed `SOIL_NX * SOIL_NY` top-to-bottom row-major wetness (`θ`) values for 2D heatmap.
    pub soil_moisture_f32: Vec<f32>,
    /// Packed `[x0, y0, x1, y1, r0, r1, order, flags]` floats per root segment.
    pub root_segments_f32: Vec<f32>,
}

fn new_soil_sheet(retention: SoilRetention) -> Result<Sheet, PlantError> {
    let mat = SheetMaterial::porous(
        retention.theta_saturated,
        0.00055,
        retention.theta_saturated,
        SOIL_THICKNESS_M,
    )
    .map_err(|_| PlantError::InvalidParameter("soil sheet material"))?;
    Ok(Sheet::new(SOIL_NX, SOIL_NY, SOIL_CELL_M, mat)
        .map_err(|_| PlantError::InvalidParameter("soil sheet dims"))?
        .with_evaporation(false))
}

impl RootSubsystem {
    /// Builds and warms up a coupled root-and-soil profile for `mode` and `species_kind`.
    pub fn new(
        mode: RootMode,
        species_kind: SpeciesKind,
        seed: u64,
    ) -> Result<RootSubsystem, PlantError> {
        let retention = SoilRetention::loam();
        let sheet = new_soil_sheet(retention)?;
        let soil_origin = Vec3::new(-SOIL_HALF_W_M, -SOIL_DEPTH_M, -SOIL_CELL_M * 0.5);
        let soil = SoilGrid::uniform_wet(soil_origin, SOIL_CELL_M, SOIL_NX, SOIL_NY, 1, 0.34)?;
        let primary = RootSystem::new(species_kind.species(), seed)?;

        let mut sub = RootSubsystem {
            mode,
            species_kind,
            seed,
            retention,
            sheet,
            soil,
            primary,
            neighbour: None,
            drought_level: 0.0,
            uptake_m3_day: 0.0,
            demand_m3_day: 0.0,
            wilting_fraction: 0.0,
            mean_potential_mpa: -0.015,
            soil_moisture_f32: vec![0.0; SOIL_NX * SOIL_NY],
            root_segments_f32: Vec::new(),
        };
        sub.reset(mode, species_kind)?;
        Ok(sub)
    }

    /// Resets the root system(s) and Richards soil profile to `mode` for `species_kind`.
    pub fn reset(&mut self, mode: RootMode, species_kind: SpeciesKind) -> Result<(), PlantError> {
        self.mode = mode;
        self.species_kind = species_kind;
        let sp = species_kind.species();
        self.sheet = new_soil_sheet(self.retention)?;

        match mode {
            RootMode::Taproot => {
                self.drought_level = 0.0;
                let _ = self.sheet.wet_uniform(0.78);
                self.primary = RootSystem::new_at(sp, Vec3::ZERO, self.seed)?;
                self.neighbour = None;
                self.sync_soil_from_sheet()?;
                self.primary.grow(30.0, &self.soil)?;
                self.evaluate_uptake_only();
            }
            RootMode::Hydrotropism => {
                self.drought_level = 0.18;
                let _ = self.sheet.wet_uniform(0.39);
                self.pour_right_pocket();
                self.sheet.step_seconds(1_800.0);
                self.primary = RootSystem::new_at(sp, Vec3::ZERO, self.seed)?;
                self.neighbour = None;
                self.sync_soil_from_sheet()?;
                for cycle in 0..13 {
                    self.step_coupled_days(5.0, false)?;
                    if cycle % 3 == 1 {
                        self.pour_right_pocket();
                        self.sheet.step_seconds(900.0);
                        self.sync_soil_from_sheet()?;
                    }
                }
                self.evaluate_uptake_only();
            }
            RootMode::Drought => {
                self.drought_level = 0.0;
                let _ = self.sheet.wet_uniform(0.76);
                self.primary = RootSystem::new_at(sp, Vec3::ZERO, self.seed)?;
                self.neighbour = None;
                self.sync_soil_from_sheet()?;
                self.primary.grow(55.0, &self.soil)?;
                self.set_drought(0.95)?;
                return Ok(());
            }
            RootMode::Competition => {
                self.drought_level = 0.0;
                let _ = self.sheet.wet_uniform(0.76);
                self.primary = RootSystem::new_at(sp, Vec3::new(-0.34, 0.0, 0.0), self.seed)?;
                self.neighbour = Some(RootSystem::new_at(
                    sp,
                    Vec3::new(0.34, 0.0, 0.0),
                    self.seed.wrapping_add(7919),
                )?);
                self.sync_soil_from_sheet()?;
                self.primary.grow(40.0, &self.soil)?;
                if let Some(nb) = &mut self.neighbour {
                    nb.grow(40.0, &self.soil)?;
                }
                for _ in 0..12 {
                    self.step_coupled_days(2.5, true)?;
                }
                self.evaluate_uptake_only();
            }
        }
        self.pack_buffers();
        Ok(())
    }

    fn pour_right_pocket(&mut self) {
        let w_m = (SOIL_NX as f64) * SOIL_CELL_M;
        let d_m = (SOIL_NY as f64) * SOIL_CELL_M;
        let pts = [
            Vec2::new(w_m * 0.60, d_m * 0.18),
            Vec2::new(w_m * 0.68, d_m * 0.36),
            Vec2::new(w_m * 0.74, d_m * 0.58),
            Vec2::new(w_m * 0.78, d_m * 0.76),
        ];
        for p in pts {
            let _ = self.sheet.drip_solute(p, 0.065, 0.0, 0.38);
        }
    }

    /// Advances coupled Richards soil diffusion + root growth + Feddes water
    /// uptake by `dt_days` days.
    pub fn step_days(&mut self, dt_days: f64) -> Result<(), PlantError> {
        if !(dt_days.is_finite() && (0.0..=60.0).contains(&dt_days)) {
            return Err(PlantError::InvalidParameter(
                "dt_days must be finite and in 0..=60",
            ));
        }
        if dt_days <= 0.0 {
            return Ok(());
        }
        self.step_coupled_days(dt_days, true)?;
        self.pack_buffers();
        Ok(())
    }

    fn step_coupled_days(&mut self, dt_days: f64, apply_sink: bool) -> Result<(), PlantError> {
        if self.drought_level > 0.35 {
            let rh = clamp_f64(0.65 - 0.55 * self.drought_level, 0.12, 0.65);
            let air = AmbientAir {
                temp_c: 24.0 + 10.0 * self.drought_level,
                relative_humidity: rh,
                mass_transfer_coeff: 0.004,
            };
            let _ = self.sheet.set_air(air);
            self.sheet.set_evaporation(true);
        } else {
            self.sheet.set_evaporation(false);
        }

        self.sheet.step_seconds(dt_days * 360.0);
        self.sync_soil_from_sheet()?;

        self.primary.grow(dt_days, &self.soil)?;
        if let Some(nb) = &mut self.neighbour {
            nb.grow(dt_days, &self.soil)?;
        }

        let demand_a = plant_daily_demand(&self.primary) * dt_days;
        let sink_a = self.primary.uptake(&self.soil, demand_a);
        let taken_a: f64 = sink_a.iter().sum();
        self.primary.record_uptake(taken_a, demand_a);

        let mut combined_soil_sink = sink_a;
        let mut total_taken = taken_a;
        let mut total_demand = demand_a;

        if let Some(nb) = &mut self.neighbour {
            let demand_b = plant_daily_demand(nb) * dt_days;
            let mut soil_after_a = self.soil.clone();
            let _ = soil_after_a.apply_uptake(&combined_soil_sink);
            let sink_b = nb.uptake(&soil_after_a, demand_b);
            let taken_b: f64 = sink_b.iter().sum();
            nb.record_uptake(taken_b, demand_b);
            for (acc, &v) in combined_soil_sink.iter_mut().zip(sink_b.iter()) {
                *acc += v;
            }
            total_taken += taken_b;
            total_demand += demand_b;
        }

        if apply_sink {
            let comp_boost = if self.neighbour.is_some() { 1.8 } else { 1.0 };
            let vol_ratio = (SOIL_THICKNESS_M / SOIL_CELL_M) * comp_boost;
            let sheet_sink = flip_soil_rows(&combined_soil_sink, vol_ratio);
            let _ = self.sheet.apply_sink(&sheet_sink);
            self.sync_soil_from_sheet()?;
        }

        self.demand_m3_day = total_demand / dt_days.max(1.0e-9);
        self.uptake_m3_day = total_taken / dt_days.max(1.0e-9);
        self.wilting_fraction = if total_demand > 1.0e-15 {
            clamp_f64(1.0 - total_taken / total_demand, 0.0, 1.0)
        } else {
            0.0
        };
        self.mean_potential_mpa = self.primary.mean_root_zone_potential(&self.soil);
        Ok(())
    }

    fn evaluate_uptake_only(&mut self) {
        let demand_a = plant_daily_demand(&self.primary);
        let sink_a = self.primary.uptake(&self.soil, demand_a);
        let taken_a: f64 = sink_a.iter().sum();
        self.primary.record_uptake(taken_a, demand_a);

        let mut total_taken = taken_a;
        let mut total_demand = demand_a;
        if let Some(nb) = &mut self.neighbour {
            let demand_b = plant_daily_demand(nb);
            let sink_b = nb.uptake(&self.soil, demand_b);
            let taken_b: f64 = sink_b.iter().sum();
            nb.record_uptake(taken_b, demand_b);
            total_taken += taken_b;
            total_demand += demand_b;
        }
        self.demand_m3_day = total_demand;
        self.uptake_m3_day = total_taken;
        self.wilting_fraction = if total_demand > 1.0e-15 {
            clamp_f64(1.0 - total_taken / total_demand, 0.0, 1.0)
        } else {
            0.0
        };
        self.mean_potential_mpa = self.primary.mean_root_zone_potential(&self.soil);
    }

    /// Pours water from the watering can at normalized `(x_frac, depth_frac) ∈ [0, 1]²`.
    pub fn water_soil(
        &mut self,
        x_frac: f64,
        depth_frac: f64,
        amount: f64,
    ) -> Result<(), PlantError> {
        if !(x_frac.is_finite() && depth_frac.is_finite() && amount.is_finite() && amount >= 0.0) {
            return Err(PlantError::InvalidParameter(
                "watering coordinates and amount must be finite and non-negative",
            ));
        }
        let w_m = (SOIL_NX as f64) * SOIL_CELL_M;
        let d_m = (SOIL_NY as f64) * SOIL_CELL_M;
        let px = clamp_f64(x_frac, 0.02, 0.98) * w_m;
        let py = clamp_f64(depth_frac, 0.04, 0.96) * d_m;
        let vol = clamp_f64(amount, 0.05, 3.0) * 0.055;
        let _ = self.sheet.drip_solute(Vec2::new(px, py), vol, 0.0, 0.34);
        self.sheet.step_seconds(600.0);
        self.sync_soil_from_sheet()?;
        let mean_sat = self.sheet.mean_moisture() / self.retention.theta_saturated;
        self.drought_level = clamp_f64(1.0 - (mean_sat - 0.30) / 0.48, 0.0, 1.0);
        self.evaluate_uptake_only();
        self.pack_buffers();
        Ok(())
    }

    /// Sets drought severity (`0.0` = well-watered field capacity, `1.0` = parched
    /// below the `−1.5 MPa` permanent wilting point), updating soil moisture,
    /// Feddes uptake, and canopy wilting immediately.
    pub fn set_drought(&mut self, drought: f64) -> Result<(), PlantError> {
        if !(drought.is_finite() && (0.0..=1.0).contains(&drought)) {
            return Err(PlantError::InvalidParameter(
                "drought must be finite and in 0..=1",
            ));
        }
        self.drought_level = drought;
        let target_theta = 0.35 - 0.205 * drought;
        let target_frac = clamp_f64(target_theta / self.retention.theta_saturated, 0.25, 0.85);
        let _ = self.sheet.wet_uniform(target_frac);
        if drought > 0.1 {
            let mut sink = vec![0.0; SOIL_NX * SOIL_NY];
            let cell_vol = SOIL_CELL_M * SOIL_CELL_M * SOIL_THICKNESS_M;
            for row in 0..SOIL_NY {
                let surface_bias = 1.0 - (row as f64) / (SOIL_NY as f64);
                let extra_dry = 0.012 * drought * surface_bias * surface_bias;
                for col in 0..SOIL_NX {
                    sink[row * SOIL_NX + col] = extra_dry * cell_vol;
                }
            }
            let _ = self.sheet.apply_sink(&sink);
        }
        self.sync_soil_from_sheet()?;
        self.evaluate_uptake_only();
        self.pack_buffers();
        Ok(())
    }

    /// Canopy wilting fraction `∈ [0, 1]` driving 3D leaf droop and drought yellowing.
    pub fn wilting_fraction(&self) -> f64 {
        self.wilting_fraction
    }

    /// Current root-and-soil readouts for the garden sidebar JSON.
    pub fn readouts(&self) -> RootReadouts {
        let mut total_len = self.primary.total_length();
        let mut max_depth = self.primary.max_depth();
        let mut seg_count = self.primary.segments().len();
        let mut tips = self.primary.active_tip_count();
        if let Some(nb) = &self.neighbour {
            total_len += nb.total_length();
            max_depth = max_depth.max(nb.max_depth());
            seg_count += nb.segments().len();
            tips += nb.active_tip_count();
        }
        let centroid_shift_cm = (self.primary.root_centroid().x - self.primary.origin().x) * 100.0;
        let uptake_frac = if self.demand_m3_day > 1.0e-15 {
            clamp_f64(self.uptake_m3_day / self.demand_m3_day, 0.0, 1.0)
        } else {
            1.0
        };
        RootReadouts {
            mode_slug: self.mode.slug(),
            age_days: self.primary.age_days(),
            total_length_m: total_len,
            taproot_length_m: self.primary.taproot_length(),
            max_depth_m: max_depth,
            centroid_shift_cm,
            mean_potential_mpa: self.mean_potential_mpa,
            uptake_l_day: self.uptake_m3_day * 1000.0,
            demand_l_day: self.demand_m3_day * 1000.0,
            uptake_fraction: uptake_frac,
            wilting_fraction: self.wilting_fraction,
            drought_level: self.drought_level,
            competing_plants: if self.neighbour.is_some() { 2 } else { 1 },
            segment_count: seg_count,
            active_tips: tips,
        }
    }

    fn sync_soil_from_sheet(&mut self) -> Result<(), PlantError> {
        let flipped = flip_soil_rows(self.sheet.moisture_grid(), 1.0);
        self.soil.set_water_content_slice(&flipped)
    }

    fn pack_buffers(&mut self) {
        let grid = self.sheet.moisture_grid();
        self.soil_moisture_f32.clear();
        self.soil_moisture_f32.reserve(grid.len());
        for &theta in grid {
            self.soil_moisture_f32.push(theta as f32);
        }
        self.root_segments_f32.clear();
        pack_root_system(&self.primary, 0, &mut self.root_segments_f32);
        if let Some(nb) = &self.neighbour {
            pack_root_system(nb, 1, &mut self.root_segments_f32);
        }
    }
}
