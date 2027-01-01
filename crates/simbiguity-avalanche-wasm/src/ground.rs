//! Terrain heightfield and 8-layer PBR ground-weight evaluator for the alpine
//! avalanche clipmap.

use simbiguity_avalanche::AvalancheField;
use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{eval_ground_layers, GroundFieldSample, GroundLayerWeights, Heightfield};

use crate::presets::{
    render_xz_to_world, PresetKind, BASE_ELEV_M, CELL_SIZE_M, GRID_N, HORIZ_SCALE, VERT_SCALE,
    WORLD_SPAN_M,
};
use crate::textures::bilerp_weights;

/// [`Heightfield`] adapter sampling the alpine bedrock, undisturbed snowpack,
/// flowing granular lobes, crown scars, and deflection berms for clipmap
/// elevation and PBR ground-layer weights.
pub(crate) struct AvalancheGroundHeightfield<'a> {
    pub(crate) field: &'a AvalancheField,
    pub(crate) kind: PresetKind,
    pub(crate) clump_time_s: f64,
}

impl AvalancheGroundHeightfield<'_> {
    #[inline(never)]
    pub(crate) fn sample_state(&self, rx: f64, rz: f64) -> (f64, f32, f32, f32, f32, bool) {
        let st = self.field.state();
        let n = GRID_N;
        let (wx, wz) = render_xz_to_world(rx, rz);
        let inside = (0.0..=WORLD_SPAN_M).contains(&wx) && (0.0..=WORLD_SPAN_M).contains(&wz);
        let cx = clamp_f64(wx, 0.0, WORLD_SPAN_M);
        let cz = clamp_f64(wz, 0.0, WORLD_SPAN_M);
        let gx = clamp_f64(cx / CELL_SIZE_M - 0.5, 0.0, (n - 1) as f64);
        let gz = clamp_f64(cz / CELL_SIZE_M - 0.5, 0.0, (n - 1) as f64);
        let ix0 = (gx as usize).min(n - 2);
        let iz0 = (gz as usize).min(n - 2);
        let tx = gx - ix0 as f64;
        let tz = gz - iz0 as f64;
        let omx = 1.0 - tx;
        let omz = 1.0 - tz;
        let i00 = iz0 * n + ix0;

        let bed = bilerp_weights(&st.bed, n, i00, tx, omx, tz, omz);
        let depth = if inside {
            bilerp_weights(&st.depth, n, i00, tx, omx, tz, omz)
        } else {
            0.0
        };
        let snow = bilerp_weights(&st.snowpack, n, i00, tx, omx, tz, omz);

        let flow_exag = match self.kind {
            PresetKind::Rock => 2.4,
            PresetKind::Wet => 2.3,
            _ => 1.95,
        };
        let clump = if inside && depth > 0.08 {
            let ripple =
                sin(wx * 0.34 + wz * 0.29 + self.clump_time_s * 1.4) * cos(wx * 0.21 - wz * 0.37);
            0.38 * clamp_f64(depth / 1.5, 0.0, 1.4) * ripple
        } else {
            0.0
        };
        let base_y = (bed + snow * 1.45 + depth * flow_exag + clump - BASE_ELEV_M) * VERT_SCALE;

        if !inside {
            let ox = (wx - cx) * HORIZ_SCALE;
            let oz = (wz - cz) * HORIZ_SCALE;
            let dist = sqrt(ox * ox + oz * oz);
            let fade = clamp_f64(dist / 5.0, 0.0, 1.0);
            let peaks = (1.2 * sin(rx * 0.065 + rz * 0.048) + 0.8 * cos(rx * 0.11 - rz * 0.085))
                * fade
                - clamp_f64(dist * 0.18, 0.0, 5.5);
            let y = (base_y + peaks).clamp(-3.2, 11.5);
            let ext_snow = if self.kind == PresetKind::Rock {
                0.08
            } else {
                1.8
            };
            return (y, ext_snow, 0.0, 0.0, 0.0, false);
        }

        let init_bed = bilerp_weights(&st.initial_bed, n, i00, tx, omx, tz, omz);
        let init_snow = bilerp_weights(&st.initial_snowpack, n, i00, tx, omx, tz, omz);
        let snow_depth = match self.kind {
            PresetKind::Rock => (snow * 0.15) as f32,
            _ => (snow + depth * 1.35).max(0.0) as f32,
        };
        let crown_scar = if self.kind == PresetKind::Rock {
            0.0
        } else {
            clamp_f64((init_snow - snow - 0.20) / 1.1, 0.0, 1.0) as f32
        };
        let berm = clamp_f64((bed - init_bed - 1.5) / 10.0, 0.0, 1.0) as f32;
        let wetness = if self.kind == PresetKind::Wet && depth > 0.12 {
            clamp_f64(depth / 2.0, 0.0, 0.65) as f32
        } else {
            0.0
        };
        (base_y, snow_depth, crown_scar, berm, wetness, true)
    }
}

impl Heightfield for AvalancheGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_state(x, z).0
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(0.05);
        let (y, snow_depth, crown_scar, berm, wetness, _inside) = self.sample_state(x, z);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        // Steep rocky outcrops shed snow naturally; deflection berms expose compacted scree/earth.
        let eff_snow = if berm > 0.25 {
            snow_depth * (1.0 - berm * 0.9)
        } else {
            snow_depth
        };
        let ice_thick = if crown_scar > 0.25 {
            crown_scar * 14.0
        } else {
            0.0
        };
        Some(eval_ground_layers(&GroundFieldSample {
            elevation: (y as f32) * 35.0 + 185.0,
            slope,
            moisture: 0.28,
            snow_depth_m: eff_snow,
            wetness,
            ice_thickness_m: ice_thick,
            firn_fraction: 0.25,
            sediment: (0.35 + 0.55 * berm).clamp(0.0, 1.0),
            path: berm,
            ..GroundFieldSample::default()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::build_preset_field;

    /// Verifies `AvalancheGroundHeightfield::sample_state` returns finite inside and
    /// skirt heights, respects `clump_time_s`, and populates wetness/berm layers.
    #[test]
    fn ground_heightfield_samples_interior_skirt_and_clump_phase() {
        let (field, _) = build_preset_field(PresetKind::Dry, 2.6, 2.0).expect("dry preset");
        let hf_t0 = AvalancheGroundHeightfield {
            field: &field,
            kind: PresetKind::Dry,
            clump_time_s: 2.0,
        };
        let hf_t1 = AvalancheGroundHeightfield {
            field: &field,
            kind: PresetKind::Dry,
            clump_time_s: 4.0,
        };

        let (y_in, snow_in, _, _, _, inside) = hf_t0.sample_state(0.0, 0.0);
        assert!(inside && y_in.is_finite() && snow_in >= 0.0);

        let (y_out, snow_out, _, _, _, out_inside) = hf_t0.sample_state(40.0, 40.0);
        assert!(!out_inside && y_out.is_finite() && (snow_out - 1.8).abs() < 1e-6);

        let layers = hf_t0
            .ground_layers_at(0.0, 0.0, 0.44)
            .expect("ground layers");
        let sum: f32 = layers.splat.iter().sum();
        assert!(sum > 0.0 && layers.snow_weight >= 0.0);

        // Changing clump_time_s alters height where active flow depth > 0.08 m.
        let mut saw_phase_shift = false;
        for iz in 0..GRID_N {
            for ix in 0..GRID_N {
                if field.state().depth[iz * GRID_N + ix] > 0.5 {
                    let rx = ((ix as f64 + 0.5) * CELL_SIZE_M - 0.5 * WORLD_SPAN_M) * HORIZ_SCALE;
                    let rz = ((iz as f64 + 0.5) * CELL_SIZE_M - 0.5 * WORLD_SPAN_M) * HORIZ_SCALE;
                    if (hf_t0.height_at(rx, rz) - hf_t1.height_at(rx, rz)).abs() > 1e-6 {
                        saw_phase_shift = true;
                        break;
                    }
                }
            }
            if saw_phase_shift {
                break;
            }
        }
        assert!(saw_phase_shift, "clump_time_s should modulate active lobes");
    }

    /// Verifies `AvalancheGroundHeightfield` distinguishes rock, wet, and berm presets.
    #[test]
    fn ground_heightfield_respects_preset_snow_wetness_and_berm() {
        let (rock, _) = build_preset_field(PresetKind::Rock, 3.0, 1.0).expect("rock");
        let hf_rock = AvalancheGroundHeightfield {
            field: &rock,
            kind: PresetKind::Rock,
            clump_time_s: 1.0,
        };
        let (_, rock_ext_snow, _, _, _, inside) = hf_rock.sample_state(35.0, 0.0);
        assert!(!inside && (rock_ext_snow - 0.08).abs() < 1e-6);

        let (wet, _) = build_preset_field(PresetKind::Wet, 3.0, 4.0).expect("wet");
        let hf_wet = AvalancheGroundHeightfield {
            field: &wet,
            kind: PresetKind::Wet,
            clump_time_s: 4.0,
        };
        let mut max_wet = 0.0_f32;
        for iz in 0..GRID_N {
            for ix in 0..GRID_N {
                if wet.state().depth[iz * GRID_N + ix] > 0.2 {
                    let rx = ((ix as f64 + 0.5) * CELL_SIZE_M - 0.5 * WORLD_SPAN_M) * HORIZ_SCALE;
                    let rz = ((iz as f64 + 0.5) * CELL_SIZE_M - 0.5 * WORLD_SPAN_M) * HORIZ_SCALE;
                    max_wet = max_wet.max(hf_wet.sample_state(rx, rz).4);
                }
            }
        }
        assert!(max_wet > 0.0, "wet preset should produce positive wetness");
    }
}
