//! Terrain elevation and fuel-model builders for each interactive wildfire
//! demo preset, plus wind-grid downsampling.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_math::float::exp;
use simbiguity_terrain::{LandscapePreset, LandscapeSim};
use simbiguity_wind::SurfaceCover;

/// Grid dimensions shared across interactive demo presets (`96 × 72` at `4 m` = `384 × 288 m`).
pub(crate) const GRID_W: usize = 96;
pub(crate) const GRID_H: usize = 72;
pub(crate) const CELL_SIZE_M: f64 = 4.0;

/// Coarse wind solver dimensions (`24 × 18 × 8`) covering the exact same `384 × 288 m` domain.
pub(crate) const WIND_W: usize = 24;
pub(crate) const WIND_H: usize = 18;
pub(crate) const WIND_LAYERS: usize = 8;
pub(crate) const WIND_CELL_M: f64 = CELL_SIZE_M * (GRID_W as f64 / WIND_W as f64);

/// Selectable interactive wildfire demo presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    /// Mixed hillside from `simbiguity-terrain` (grass, chaparral, timber) with `simbiguity-wind`.
    Landscape = 0,
    /// Flat short grass (FM1) with no wind: grows as a circle (LB ≈ 1.0).
    FlatGrass = 1,
    /// Flat short grass (FM1) in steady wind: grows as a long Anderson ellipse.
    WindEllipse = 2,
    /// Steep ridge in still air: fire races uphill and slows on the far side.
    Hillside = 3,
    /// Grass plain with a cleared mineral-earth firebreak holding under light wind.
    FirebreakHold = 4,
    /// Same firebreak under strong wind: embers jump the line and start spot fires.
    FirebreakBreach = 5,
}

impl PresetKind {
    /// Converts a numeric FFI preset code (`0..=5`) into a [`PresetKind`].
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Landscape),
            1 => Some(Self::FlatGrass),
            2 => Some(Self::WindEllipse),
            3 => Some(Self::Hillside),
            4 => Some(Self::FirebreakHold),
            5 => Some(Self::FirebreakBreach),
            _ => None,
        }
    }
}

/// Builds the eroded plateau hillside from `simbiguity-terrain` with elevation-banded fuels.
fn build_landscape_terrain() -> (Vec<f64>, Vec<u16>, f64) {
    let n = GRID_W * GRID_H;
    let mut heights = vec![0.0; n];
    let mut fuels = vec![1u16; n];
    if let Ok(mut sim) = LandscapeSim::preset(LandscapePreset::Plateau, 48, 0x51A7_E042) {
        for _ in 0..16 {
            sim.step_years(25_000.0);
        }
        let hf = sim.state();
        let mut h_min = f64::INFINITY;
        let mut h_max = f64::NEG_INFINITY;
        for &v in &hf.heights {
            if v < h_min {
                h_min = v;
            }
            if v > h_max {
                h_max = v;
            }
        }
        let span = (h_max - h_min).max(1.0);
        let margin = 4usize.min(hf.width / 6);
        let inner_w = (hf.width - 2 * margin - 1).max(1) as f64;
        let inner_h = (hf.height - 2 * margin - 1).max(1) as f64;
        for row in 0..GRID_H {
            let v_norm = row as f64 / (GRID_H - 1) as f64;
            let sy = margin + (v_norm * inner_h) as usize;
            for col in 0..GRID_W {
                let u_norm = col as f64 / (GRID_W - 1) as f64;
                let sx = margin + (u_norm * inner_w) as usize;
                let raw = (hf.heights[sy * hf.width + sx] - h_min) / span;
                let tilt = 0.55 * u_norm + 0.15 * (1.0 - v_norm);
                let elev = 68.0 * (0.58 * raw + 0.42 * tilt);
                let idx = row * GRID_W + col;
                heights[idx] = elev;
                fuels[idx] = if elev < 26.0 {
                    1
                } else if elev < 44.0 {
                    4
                } else {
                    10
                };
            }
        }
    }
    (heights, fuels, 0.35)
}

/// Builds a smooth asymmetric North–South mountain ridge in uniform short grass.
fn build_hillside_terrain() -> (Vec<f64>, Vec<u16>, f64) {
    let n = GRID_W * GRID_H;
    let mut heights = vec![0.0; n];
    let fuels = vec![1u16; n];
    for row in 0..GRID_H {
        let v = row as f64 / (GRID_H - 1) as f64;
        let ridge_u = 0.58 + 0.04 * (v - 0.5);
        for col in 0..GRID_W {
            let u = col as f64 / (GRID_W - 1) as f64;
            let du = (u - ridge_u) / 0.24;
            heights[row * GRID_W + col] = 78.0 * exp(-du * du);
        }
    }
    (heights, fuels, 0.0)
}

/// Builds terrain elevation and fuel-model maps for each preset.
pub(crate) fn build_terrain_and_fuels(kind: PresetKind) -> (Vec<f64>, Vec<u16>, f64) {
    let n = GRID_W * GRID_H;
    match kind {
        PresetKind::Landscape => build_landscape_terrain(),
        PresetKind::FlatGrass | PresetKind::WindEllipse => (vec![0.0; n], vec![1u16; n], 0.0),
        PresetKind::Hillside => build_hillside_terrain(),
        PresetKind::FirebreakHold | PresetKind::FirebreakBreach => {
            let heights = vec![0.0; n];
            let mut fuels = vec![1u16; n];
            for row in 0..GRID_H {
                for col in 48..51 {
                    fuels[row * GRID_W + col] = 0;
                }
            }
            let turb = if kind == PresetKind::FirebreakBreach {
                0.25
            } else {
                0.0
            };
            (heights, fuels, turb)
        }
    }
}

/// Downsamples the fine `96 × 72` terrain and fuel map onto the `24 × 18` wind grid.
pub(crate) fn downsample_for_wind(heights: &[f64], fuels: &[u16]) -> (Vec<f64>, Vec<f64>) {
    let mut w_h = vec![0.0; WIND_W * WIND_H];
    let mut w_z0 = vec![SurfaceCover::ShortGrass.roughness_length_m(); WIND_W * WIND_H];
    for wr in 0..WIND_H {
        let r = ((wr * GRID_H) / WIND_H).min(GRID_H - 1);
        for wc in 0..WIND_W {
            let c = ((wc * GRID_W) / WIND_W).min(GRID_W - 1);
            let idx = r * GRID_W + c;
            let widx = wr * WIND_W + wc;
            w_h[widx] = heights[idx];
            w_z0[widx] = match fuels[idx] {
                0 => SurfaceCover::Snow.roughness_length_m().max(0.005),
                1..=3 => SurfaceCover::ShortGrass.roughness_length_m(),
                4..=7 => SurfaceCover::Shrubs.roughness_length_m(),
                _ => SurfaceCover::Forest.roughness_length_m(),
            };
        }
    }
    (w_h, w_z0)
}
