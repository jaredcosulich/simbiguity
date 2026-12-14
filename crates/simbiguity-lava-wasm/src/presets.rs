//! Volcanic flank terrain presets, eruption setups, and camera framing for
//! `simbiguity-lava-wasm`.

use std::vec;
use std::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_lava::{Boundary, LavaError, LavaFlow, LavaKind};
use simbiguity_math::float::{cos, exp, sin};
use simbiguity_math::Vec3;
use simbiguity_render::{LightSource, OrbitCamera, Scene};

use crate::geometry::hottest_glow_position;

/// Grid resolution along X and Z for the 3D volcanic flank showcase.
pub const GRID_N: usize = 48;

/// World cell spacing in metres (`48 × 5.5 m = 264 m` volcano flank).
pub const CELL_SIZE_M: f64 = 5.5;

/// Horizontal render-space scale (world metres -> render metres).
const HORIZ_SCALE: f64 = 1.0 / 16.5;

/// Vertical render-space scale (world metres -> render metres).
const VERT_SCALE: f64 = 0.085;

/// One of the three showcase scenarios in `site/demos/lava/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// Active basalt eruption channelling down a volcanic flank and building levées.
    Channel = 0,
    /// Post-eruption basalt lobe cooling from bright orange to dark rock and stalling.
    Stall = 1,
    /// Side-by-side runny basalt vs sticky andesite runout on twin parallel chutes.
    Compare = 2,
}

impl SceneKind {
    /// Decodes a numeric ABI scene code (`0..=2`).
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Channel),
            1 => Some(Self::Stall),
            2 => Some(Self::Compare),
            _ => None,
        }
    }

    /// URL slug for this scenario.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Channel => "channel",
            Self::Stall => "stall",
            Self::Compare => "compare",
        }
    }

    /// Default lava composition code (`0 = basalt`, `1 = andesite`).
    pub const fn default_lava_code(self) -> u32 {
        0
    }

    /// Default vent effusion rate (m³/s) for the primary vent.
    pub const fn default_effusion(self) -> f64 {
        match self {
            Self::Channel => 12.0,
            Self::Stall => 0.0,
            Self::Compare => 14.0,
        }
    }

    /// Default eruption temperature (K) for the primary vent.
    pub const fn default_temp(self) -> f64 {
        match self {
            Self::Channel => 1440.0,
            Self::Stall => 1365.0,
            Self::Compare => 1440.0,
        }
    }

    /// Primary vent cell `(ix, iz)`.
    pub const fn primary_vent(self) -> (usize, usize) {
        match self {
            Self::Channel | Self::Stall => (7, 24),
            Self::Compare => (7, 13),
        }
    }

    /// Secondary (andesite) vent cell `(ix, iz)` for `Compare`.
    pub const fn secondary_vent(self) -> (usize, usize) {
        (7, 35)
    }
}

/// Converts world-space `(x, y, z)` in metres into centred 3D render-space.
pub(crate) fn world_to_render(p: Vec3) -> Vec3 {
    let half = 0.5 * (GRID_N as f64) * CELL_SIZE_M;
    Vec3::new(
        (p.x - half) * HORIZ_SCALE,
        p.y * VERT_SCALE,
        (p.z - half) * HORIZ_SCALE,
    )
}

/// Builds a sloped volcanic flank bed with a subtle winding gully (for
/// `Channel`/`Stall`) or twin symmetric parallel chutes separated by a ridge
/// (for `Compare`).
pub(crate) fn build_volcano_bed(kind: SceneKind) -> Vec<f64> {
    let n = GRID_N;
    let mut bed = vec![0.0; n * n];
    let domain = (n as f64) * CELL_SIZE_M;

    for iz in 0..n {
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        for ix in 0..n {
            let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
            let u = wx / domain;
            // Base volcano flank slope (~5.5 deg average: steeper near crater, gentler apron).
            let base_slope = 23.0 * (1.0 - u) + 5.0 * (1.0 - u) * (1.0 - u);

            // Subtle volcanic terrain undulations.
            let rough = 0.45 * sin(wx * 0.048 + wz * 0.036) + 0.30 * cos(wx * 0.082 - wz * 0.068);

            let elev = match kind {
                SceneKind::Channel | SceneKind::Stall => {
                    // Gently curving natural valley gully down the flank.
                    let z_center = 0.5 * domain + 14.0 * sin((u - 0.12) * 3.8);
                    let dz = wz - z_center;
                    let gully = -2.4 * exp(-(dz * dz) / (2.0 * 24.0 * 24.0));
                    // Raised crater rim upslope behind the vent.
                    let dx_c = wx - 16.0;
                    let dz_c = wz - 0.5 * domain;
                    let rim = 3.8 * exp(-(dx_c * dx_c + dz_c * dz_c) / (2.0 * 22.0 * 22.0));
                    base_slope + gully + rim + rough
                }
                SceneKind::Compare => {
                    // Twin symmetric chutes at z = 71 m (basalt) and z = 193 m (andesite),
                    // separated by a central ridge along z = 132 m.
                    let dz_l = wz - 71.0;
                    let dz_r = wz - 193.0;
                    let dz_mid = wz - 132.0;
                    let chute_l = -2.2 * exp(-(dz_l * dz_l) / (2.0 * 22.0 * 22.0));
                    let chute_r = -2.2 * exp(-(dz_r * dz_r) / (2.0 * 22.0 * 22.0));
                    let divider = 5.5 * exp(-(dz_mid * dz_mid) / (2.0 * 11.0 * 11.0));
                    base_slope + chute_l + chute_r + divider + 0.35 * rough
                }
            };
            bed[iz * n + ix] = elev;
        }
    }
    bed
}

/// Builds and warm-steps the primary (and optional secondary) [`LavaFlow`]
/// instances for `kind`.
pub(crate) fn build_preset_flows(
    kind: SceneKind,
) -> Result<(LavaFlow, Option<LavaFlow>), LavaError> {
    let bed = build_volcano_bed(kind);
    let (vx, vz) = kind.primary_vent();

    match kind {
        SceneKind::Channel => {
            let mut flow = LavaFlow::new(GRID_N, GRID_N, &bed, CELL_SIZE_M, LavaKind::Basalt)?
                .with_boundary(Boundary::Closed);
            flow.set_vent(vx, vz, kind.default_effusion(), kind.default_temp())?;
            // Warm-step 210 s so the channel runs ~70% down the flank with cooled dark levées.
            for _ in 0..35 {
                flow.step(Seconds(6.0));
            }
            Ok((flow, None))
        }
        SceneKind::Stall => {
            let mut flow = LavaFlow::new(GRID_N, GRID_N, &bed, CELL_SIZE_M, LavaKind::Basalt)?
                .with_boundary(Boundary::Closed);
            // Pulse eruption for 90 s, then shut off vent and cool for 360 s until stalled.
            flow.set_vent(vx, vz, 14.0, 1365.0)?;
            for _ in 0..18 {
                flow.step(Seconds(5.0));
            }
            flow.clear_vents();
            for _ in 0..36 {
                flow.step(Seconds(10.0));
            }
            Ok((flow, None))
        }
        SceneKind::Compare => {
            let mut basalt = LavaFlow::new(GRID_N, GRID_N, &bed, CELL_SIZE_M, LavaKind::Basalt)?
                .with_boundary(Boundary::Closed);
            basalt.set_vent(vx, vz, kind.default_effusion(), 1440.0)?;

            let (vx2, vz2) = kind.secondary_vent();
            let mut andesite =
                LavaFlow::new(GRID_N, GRID_N, &bed, CELL_SIZE_M, LavaKind::Andesite)?
                    .with_boundary(Boundary::Closed);
            andesite.set_vent(vx2, vz2, kind.default_effusion(), 1273.0)?;

            // Step both identically for 180 s so basalt runs far down while andesite piles into a stubby lobe.
            for _ in 0..36 {
                basalt.step(Seconds(5.0));
                andesite.step(Seconds(5.0));
            }
            Ok((basalt, Some(andesite)))
        }
    }
}

/// Framing camera for each scenario preset.
pub(crate) fn preset_camera(kind: SceneKind) -> OrbitCamera {
    let (target, yaw, pitch, distance) = match kind {
        SceneKind::Channel => (Vec3::new(-0.8, 1.8, 0.0), 0.72, 0.56, 15.2),
        SceneKind::Stall => (Vec3::new(-0.6, 1.7, 0.0), 0.68, 0.54, 14.8),
        SceneKind::Compare => (Vec3::new(-1.0, 1.8, 0.0), 0.34, 0.66, 17.5),
    };
    OrbitCamera {
        target,
        distance,
        yaw,
        pitch,
        ..OrbitCamera::default()
    }
}

/// Applies volcanic twilight lighting and a dynamic warm point light near the
/// hottest incandescent lava core.
pub(crate) fn apply_volcanic_lighting(
    scene: &mut Scene,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
) {
    scene.lights.clear();
    // Volcanic twilight sky: dim enough that incandescent magma glows dramatically,
    // bright enough that dark basalt levées and terrain contours remain crisp.
    scene.ev100 = 11.8;
    scene.ambient_lux = 1_450.0;
    scene.clear = [0.16, 0.19, 0.25, 1.0];

    // Cool blue-grey twilight rim sun across the volcanic ridges.
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(-0.55, 0.48, 0.68).normalize().unwrap_or(Vec3::Y),
        color: [0.76, 0.84, 1.0],
        lux: 9_200.0,
    });
    // Subtle opposite fill so shadowed valley walls stay readable.
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(0.50, 0.40, -0.76).normalize().unwrap_or(Vec3::Y),
        color: [0.62, 0.68, 0.82],
        lux: 3_100.0,
    });
    // Warm incandescent point light lifted softly above the hottest magma core
    // (matte terrain roughness 0.98 prevents a plastic specular dot).
    let hot_pos = hottest_glow_position(primary, secondary) + Vec3::new(0.0, 1.4, 0.0);
    let max_t = primary.state().max_temperature();
    let glow_lm = if max_t > 900.0 {
        let f = ((max_t - 900.0) / 540.0).clamp(0.0, 1.0);
        85_000.0 * f * f
    } else {
        8_000.0
    };
    scene.lights.push(LightSource::Point {
        position: hot_pos,
        color: [1.0, 0.52, 0.16],
        lumens: glow_lm,
        range: 24.0,
    });
}
