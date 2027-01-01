//! Layered volcanic terrain heightfield adapter mapping `LavaFlow` bed and
//! lava thickness into `simbiguity_render::Clipmap` ground layers.

use simbiguity_lava::LavaFlow;
use simbiguity_math::float::{clamp_f64, cos, sin, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{eval_ground_layers, GroundFieldSample, GroundLayerWeights, Heightfield};

use crate::presets::{CELL_SIZE_M, GRID_N, HORIZ_SCALE, VERT_SCALE};

/// `Heightfield` adapter combining the primary (and optional comparison)
/// lava flow thickness with a smooth volcanic flank continuation beyond the
/// 264 m simulation window.
pub(crate) struct LavaGroundHeightfield<'a> {
    pub(crate) primary: &'a LavaFlow,
    pub(crate) secondary: Option<&'a LavaFlow>,
}

impl LavaGroundHeightfield<'_> {
    fn sample_sim(&self, rx: f64, rz: f64) -> (f64, f64, bool) {
        let domain = (GRID_N as f64) * CELL_SIZE_M;
        let half = 0.5 * domain;
        let wx = rx / HORIZ_SCALE + half;
        let wz = rz / HORIZ_SCALE + half;
        let inside = (0.0..=domain).contains(&wx) && (0.0..=domain).contains(&wz);
        let cx = clamp_f64(wx, 0.0, domain);
        let cz = clamp_f64(wz, 0.0, domain);
        let bed = self.primary.bed_at(cx, cz);
        if inside {
            let h1 = self.primary.thickness_at(cx, cz);
            let h = if let Some(sec) = self.secondary {
                h1.max(sec.thickness_at(cx, cz))
            } else {
                h1
            };
            return ((bed + h * 1.65) * VERT_SCALE, h, true);
        }
        // Smooth volcanic flank continuation beyond the 264 m simulation window.
        let ox = (wx - cx) * HORIZ_SCALE;
        let oz = (wz - cz) * HORIZ_SCALE;
        let dist = sqrt(ox * ox + oz * oz);
        let flank_slope = -ox * 0.08;
        let ridges = (0.75 * sin(rx * 0.07 + rz * 0.05) + 0.45 * cos(rx * 0.13 - rz * 0.09))
            * clamp_f64(dist / 6.0, 0.0, 1.0);
        let y = (bed * VERT_SCALE + flank_slope + ridges).clamp(-2.8, 12.0);
        (y, 0.0, false)
    }
}

impl Heightfield for LavaGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_sim(x, z).0
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(0.05);
        let (y, h, inside) = self.sample_sim(x, z);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        let basalt_cover = if inside && h > 0.008 {
            0.98
        } else {
            (0.76 + 0.18 * slope).clamp(0.72, 0.94)
        };
        Some(eval_ground_layers(&GroundFieldSample {
            elevation: (y as f32) * 35.0 + 90.0,
            slope,
            moisture: 0.12,
            lava_thickness_m: h as f32,
            basalt_cover,
            sediment: 0.45,
            ..GroundFieldSample::default()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_flows, SceneKind};

    /// Verifies `LavaGroundHeightfield` returns finite heights and layered
    /// ground weights both inside the active flow window and on the surrounding
    /// volcanic flank continuation.
    #[test]
    fn lava_ground_heightfield_evaluates_inside_and_flank_continuation() {
        let (primary, secondary) =
            build_preset_flows(SceneKind::Compare).expect("compare preset flows");
        let hf = LavaGroundHeightfield {
            primary: &primary,
            secondary: secondary.as_ref(),
        };

        let h_in = hf.height_at(0.0, 0.0);
        let h_out = hf.height_at(40.0, -35.0);
        assert!(h_in.is_finite());
        assert!(h_out.is_finite() && (-2.8..=12.0).contains(&h_out));

        let gl_in = hf
            .ground_layers_at(0.0, 0.0, 0.48)
            .expect("ground layers inside");
        let gl_out = hf
            .ground_layers_at(40.0, -35.0, 1.92)
            .expect("ground layers outside");
        assert!(gl_in.splat.iter().all(|w| w.is_finite()));
        assert!(gl_out.splat.iter().all(|w| w.is_finite()));
    }
}
