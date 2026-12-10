//! Readout projection for the Granular Materials 3D demo.

use core::f64::consts::PI;

use simbiguity_math::Vec3;
use simbiguity_physics::granular::GrainSet;
use simbiguity_physics::World;

use super::{GranularMaterialKind, GranularPreset};

/// Numeric readouts exported to the demo UI panel.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GranularReadouts {
    /// Elapsed simulation time, seconds.
    pub time_s: f64,
    /// Active preset index (`0..=4`).
    pub preset_index: f64,
    /// Active material index (`0..=4`).
    pub material_index: f64,
    /// Total simulated grain count (particles).
    pub grain_count: f64,
    /// Measured angle of repose of the primary pile, degrees.
    pub measured_repose_deg: f64,
    /// Catalog angle of repose for the selected material, degrees.
    pub catalog_repose_deg: f64,
    /// Current moisture level (`0..=1`).
    pub moisture: f64,
    /// Measured orifice mass discharge rate, grams per second (g/s).
    pub flow_rate_g_s: f64,
    /// Beverloo theoretical discharge rate for the active aperture, g/s.
    pub beverloo_rate_g_s: f64,
    /// Cumulative grains discharged through the hourglass neck.
    pub grains_passed: f64,
    /// Total sand volume displaced by footprints on the beach, litres.
    pub footprint_volume_l: f64,
    /// Relative volume conservation error on the beach height-field.
    pub volume_error: f64,
}

impl GranularReadouts {
    /// Reads readout slot `index` (`0..=11`) for the WASM C ABI.
    pub fn get(self, index: u32) -> f64 {
        match index {
            0 => self.time_s,
            1 => self.preset_index,
            2 => self.material_index,
            3 => self.grain_count,
            4 => self.measured_repose_deg,
            5 => self.catalog_repose_deg,
            6 => self.moisture,
            7 => self.flow_rate_g_s,
            8 => self.beverloo_rate_g_s,
            9 => self.grains_passed,
            10 => self.footprint_volume_l,
            11 => self.volume_error,
            _ => 0.0,
        }
    }
}

/// Projects current world state into [`GranularReadouts`].
pub(crate) fn collect_readouts(
    world: &World,
    preset: GranularPreset,
    material: GranularMaterialKind,
    moisture: f64,
    elapsed: f64,
    footprint_displaced_m3: f64,
    initial_field_volume: f64,
) -> GranularReadouts {
    let grain_count: usize = world.grain_sets.iter().map(GrainSet::len).sum();
    let measured_repose_deg = match preset {
        GranularPreset::Hourglass => world
            .grain_sets
            .first()
            .map_or(0.0, |gs| lower_cone_angle_deg(gs, 0.0, 0.0, 0.16)),
        GranularPreset::SandPile => world
            .grain_sets
            .first()
            .map_or(0.0, |gs| lower_cone_angle_deg(gs, 0.0, 0.0, 0.14)),
        GranularPreset::DampSand => world
            .grain_sets
            .get(1)
            .map_or(0.0, |gs| gs.measure_angle_of_repose(0.21, 0.0) * 180.0 / PI),
        GranularPreset::BallCrater => world
            .grain_sets
            .first()
            .map_or(0.0, |gs| gs.measure_angle_of_repose(0.0, 0.0) * 180.0 / PI),
        GranularPreset::BeachWalk => world.ground_fields.first().map_or(34.0, |gf| {
            (gf.talus_angle + gf.moisture * 0.32) * 180.0 / PI
        }),
    };

    let (flow_rate_g_s, beverloo_rate_g_s, grains_passed) = world
        .grain_sets
        .first()
        .and_then(|gs| {
            gs.flow_meter.as_ref().map(|fm| {
                let measured = fm.recent_mass_flow_rate(0.6) * 1000.0;
                let ref_rate = gs.beverloo_reference_rate(fm.orifice_diameter, 9.80665) * 1000.0;
                (measured, ref_rate, fm.grains_passed as f64)
            })
        })
        .unwrap_or((0.0, 0.0, 0.0));

    let volume_error = world.ground_fields.first().map_or(0.0, |gf| {
        if initial_field_volume > 0.0 {
            (gf.total_volume() - initial_field_volume).abs() / initial_field_volume
        } else {
            0.0
        }
    });

    GranularReadouts {
        time_s: elapsed,
        preset_index: preset.index() as f64,
        material_index: material.index() as f64,
        grain_count: grain_count as f64,
        measured_repose_deg,
        catalog_repose_deg: material.catalog_repose_deg(),
        moisture,
        flow_rate_g_s,
        beverloo_rate_g_s,
        grains_passed,
        footprint_volume_l: footprint_displaced_m3 * 1000.0,
        volume_error,
    }
}

/// Measures the cone angle of settled grains below `cut_y` centred at `(cx, cz)`.
pub(crate) fn lower_cone_angle_deg(gs: &GrainSet, cx: f64, cz: f64, cut_y: f64) -> f64 {
    let mut sub = GrainSet::new();
    for i in 0..gs.len() {
        if gs.positions[i].y < cut_y && gs.velocities[i].length_squared() < 0.09 {
            let _ = sub.add_grain(gs.positions[i], Vec3::ZERO, gs.radii[i]);
        }
    }
    sub.measure_angle_of_repose(cx, cz) * 180.0 / PI
}
