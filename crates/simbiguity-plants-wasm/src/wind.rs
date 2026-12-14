//! Weather-driven wind gusts, grass oscillator grid, and storm-sapling helper
//! owned by [`crate::view::GardenView`].

use std::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{Quat, Vec2, Vec3};
use simbiguity_plants::{
    BranchModes, GrassBlade, GrassConfig, GrassField, Plant, PlantError, SpeciesKind, WindField,
    WoodProperties,
};
use simbiguity_render::{InstanceTransform, MeshId};
use simbiguity_weather::{Climate, WeatherSim};

use crate::meshes::{build_tree_wood_rig, WoodRig};
use crate::presets::SceneKind;

/// Side-by-side young sapling rendered alongside the old oak in `StormSapling`.
pub(crate) struct SaplingState {
    pub offset: Vec3,
    pub plant: Plant,
    pub sway: BranchModes,
    pub rig: WoodRig,
    pub wood_mesh: MeshId,
}

/// Weather gusts, travelling wind field, and 2D grass oscillator grid state.
pub(crate) struct WindSubsystem {
    pub wind_speed_m_s: f64,
    pub gust_speed_m_s: f64,
    pub wind_time_s: f64,
    weather: WeatherSim,
    pub wind_field: WindField,
    pub grass_field: GrassField,
    grass_blades: Vec<GrassBlade>,
    pub grass_bend_texels: Vec<u32>,
}

impl WindSubsystem {
    pub(crate) fn new(kind: SceneKind, seed: u64, wind_speed_m_s: f64) -> Result<Self, PlantError> {
        let weather = make_weather(seed, wind_speed_m_s)?;
        let mut wind_field = WindField::new(seed);
        let turb = if matches!(kind, SceneKind::MeadowGusts) {
            0.72
        } else {
            0.55
        };
        wind_field.set_turbulence(turb, 8.5);
        let grass_field = GrassField::new(grass_config_for(kind))?;
        Ok(Self {
            wind_speed_m_s,
            gust_speed_m_s: 0.0,
            wind_time_s: 0.0,
            weather,
            wind_field,
            grass_field,
            grass_blades: Vec::new(),
            grass_bend_texels: Vec::new(),
        })
    }

    pub(crate) fn set_wind_speed(
        &mut self,
        seed: u64,
        speed_m_s: f64,
        focal_sway: &mut BranchModes,
        sapling: Option<&mut SaplingState>,
    ) -> Result<bool, PlantError> {
        if !(speed_m_s.is_finite() && (0.0..=35.0).contains(&speed_m_s)) {
            return Err(PlantError::InvalidParameter(
                "wind speed must be finite and in 0..=35 m/s",
            ));
        }
        self.wind_speed_m_s = speed_m_s;
        self.weather = make_weather(seed, speed_m_s)?;
        if speed_m_s <= 1e-9 {
            self.gust_speed_m_s = 0.0;
            self.wind_time_s = 0.0;
            self.wind_field.set_wind(Vec2::ZERO, 0.0);
            self.wind_field.reset();
            focal_sway.reset();
            if let Some(sap) = sapling {
                sap.sway.reset();
            }
            self.grass_field.reset();
            Ok(true)
        } else {
            let dir = wind_direction();
            self.wind_field.set_wind(
                Vec2::new(dir.x * speed_m_s, dir.y * speed_m_s),
                self.weather.state().gust_speed,
            );
            Ok(false)
        }
    }

    pub(crate) fn step_slice(
        &mut self,
        dt: f64,
        focal_offset: Vec3,
        focal_sway: &mut BranchModes,
        sapling: Option<&mut SaplingState>,
    ) {
        self.wind_time_s += dt;
        self.weather.step(Seconds(dt));
        let weather_gust = self.weather.state().gust_speed;
        // Scale gust intensity cleanly with user-selected mean wind speed.
        let gust = if self.wind_speed_m_s > 0.0 {
            weather_gust.max(0.18 * self.wind_speed_m_s)
        } else {
            0.0
        };
        self.gust_speed_m_s = gust;

        let dir = wind_direction();
        self.wind_field.set_wind(
            Vec2::new(dir.x * self.wind_speed_m_s, dir.y * self.wind_speed_m_s),
            gust,
        );
        self.wind_field.step(dt);

        let wf = &self.wind_field;
        focal_sway.step(dt, |p| wf.wind_at(p + focal_offset));
        if let Some(sap) = sapling {
            let sap_off = sap.offset;
            sap.sway.step(dt, |p| wf.wind_at(p + sap_off));
        }
        self.grass_field.step(dt, wf);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn rebuild_grass_blades(
        &mut self,
        kind: SceneKind,
        seed: u64,
        day_of_year: f64,
        focal_offset: Vec3,
        focal_trunk_radius: f64,
        sapling: Option<&SaplingState>,
        competitors: &[(Vec3, Plant)],
    ) {
        let per_tile = match kind {
            SceneKind::MeadowGusts => 3,
            _ => 2,
        };
        let mut exclusions = Vec::new();
        exclusions.push((
            Vec2::new(focal_offset.x, focal_offset.z),
            (focal_trunk_radius * 2.2).max(0.45),
        ));
        if let Some(sap) = sapling {
            exclusions.push((Vec2::new(sap.offset.x, sap.offset.z), 0.30));
        }
        for (pos, comp) in competitors {
            exclusions.push((
                Vec2::new(pos.x, pos.z),
                (comp.trunk_radius() * 2.2).max(0.45),
            ));
        }
        self.grass_blades = self.grass_field.generate_blades(
            per_tile,
            seed,
            grass_blade_tint(day_of_year),
            &exclusions,
        );
    }

    pub(crate) fn collect_grass_instances(&self, kind: SceneKind) -> Vec<InstanceTransform> {
        let height_boost = if matches!(kind, SceneKind::MeadowGusts) {
            1.65
        } else {
            1.38
        };
        let mut out = Vec::with_capacity(self.grass_blades.len());
        for b in &self.grass_blades {
            out.push(InstanceTransform {
                translation: b.position,
                rotation: Quat::from_axis_angle(Vec3::Y, b.yaw),
                scale: b.height * height_boost,
                tint: [b.tint[0], b.tint[1], b.tint[2], 1.0],
            });
        }
        out
    }

    pub(crate) fn pack_bend_texels(&mut self) {
        self.grass_field
            .pack_bend_rgba8(&mut self.grass_bend_texels);
    }
}

pub(crate) fn build_storm_sapling(
    seed: u64,
    day_of_year: f64,
    temperature_c: f64,
    growth_light: Vec3,
) -> Result<SaplingState, PlantError> {
    let mut sap_sp = SpeciesKind::Birch.species();
    sap_sp.tip_radius_m = 0.0055;
    sap_sp.crown.mature_height_m = 7.2;
    sap_sp.crown.spread_ratio = 0.36;
    sap_sp.segment_length_m = 0.34;
    let mut sap = Plant::new(sap_sp, seed.wrapping_add(77))?;
    sap.grow_years(16, growth_light, &[])?;
    sap.set_season(day_of_year, temperature_c)?;
    // Young sapling uses unthickened juvenile wood cross-section (from_segments).
    let sap_wood = WoodProperties::new(7.5e9, 600.0, 0.09)?;
    let sap_sway = BranchModes::from_segments(sap.branches(), sap.leaves(), sap_wood)?;
    let (_, sap_rig) = build_tree_wood_rig(sap.branches());
    Ok(SaplingState {
        offset: Vec3::new(3.6, 0.0, 1.2),
        plant: sap,
        sway: sap_sway,
        rig: sap_rig,
        wood_mesh: MeshId(0),
    })
}

pub(crate) fn focal_offset_for(kind: SceneKind) -> Vec3 {
    match kind {
        SceneKind::StormSapling => Vec3::new(-3.4, 0.0, 0.0),
        SceneKind::MeadowGusts => Vec3::new(-3.2, 0.0, -5.8),
        SceneKind::SamaraDispersal => Vec3::new(-5.4, 0.0, 0.0),
        _ => Vec3::ZERO,
    }
}

fn grass_blade_tint(day_of_year: f64) -> [f32; 3] {
    if day_of_year > 265.0 && day_of_year < 335.0 {
        [0.36, 0.34, 0.13]
    } else if day_of_year >= 335.0 || day_of_year < 80.0 {
        [0.28, 0.27, 0.19]
    } else {
        [0.21, 0.46, 0.13]
    }
}

fn grass_config_for(kind: SceneKind) -> GrassConfig {
    match kind {
        SceneKind::MeadowGusts => GrassConfig {
            cols: 24,
            rows: 24,
            origin_xz: Vec2::new(-14.0, -10.0),
            span_xz: Vec2::new(28.0, 22.0),
            blade_frequency_hz: 2.3,
            damping_ratio: 0.32,
            drag_sensitivity: 0.018,
        },
        _ => GrassConfig {
            cols: 20,
            rows: 20,
            origin_xz: Vec2::new(-14.0, -14.0),
            span_xz: Vec2::new(28.0, 28.0),
            blade_frequency_hz: 2.3,
            damping_ratio: 0.34,
            drag_sensitivity: 0.015,
        },
    }
}

/// Prevailing meadow breeze direction: mostly +X with a slight +Z tilt so gusts
/// sweep cleanly across the camera view from left to right.
fn wind_direction() -> Vec2 {
    Vec2::new(0.965_925_826_289, 0.258_819_045_103)
}

fn make_weather(seed: u64, wind_speed_m_s: f64) -> Result<WeatherSim, PlantError> {
    let mut climate = Climate::TEMPERATE_SPRING;
    climate.windiness = wind_speed_m_s.clamp(0.0, 35.0);
    if wind_speed_m_s >= 18.0 {
        climate.cloudiness = 0.85;
    }
    WeatherSim::new(seed, climate, 14.0)
        .map_err(|_| PlantError::InvalidParameter("failed to initialize weather wind"))
}
