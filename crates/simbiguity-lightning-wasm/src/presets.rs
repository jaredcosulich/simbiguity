//! Preset discharge builders for the four interactive lightning scenes.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Simulation};
use simbiguity_lightning::{Discharge, GridConfig, LightningError, LightningRod, Structure};
use simbiguity_math::{float, Vec3};

use crate::scenes::SceneKind;

/// Returns `true` when `struck_id` matches the scene's primary tall target (spire or rod).
pub(crate) fn is_primary_hit(kind: SceneKind, struck_id: f64) -> bool {
    match kind {
        SceneKind::Storm | SceneKind::Rod => (struck_id - 1.0).abs() < 0.5,
        SceneKind::Eta | SceneKind::Lichtenberg => false,
    }
}

/// Resolves which grounded structure (if any) was hit by `discharge`, matching
/// `simbiguity_lightning::strike_point_from_x` exactly.
pub(crate) fn match_struck_structure_id(
    kind: SceneKind,
    structures: &[Structure],
    discharge: &Discharge,
) -> f64 {
    if structures.is_empty() || !matches!(kind, SceneKind::Storm | SceneKind::Rod) {
        return -1.0;
    }
    let st = discharge.state();
    let cell_size = st.cell_size;
    let Some(point) = st.strike_point else {
        return -1.0;
    };
    let tol = cell_size * 1.01;
    for s in structures {
        if point.x >= s.x_min - tol
            && point.x <= s.x_max + tol
            && point.y <= s.top_y + tol
            && point.y > 0.5 * cell_size
        {
            return f64::from(s.id);
        }
    }
    -1.0
}

/// Builds the structures, air-terminal rods, initial (step-0) warm-started
/// `Discharge`, and per-scene step cap (`usize::MAX` for grow-until-contact).
///
/// Growing the returned discharge incrementally with `step_growth(n)` up to
/// `max_steps` (or contact) yields the exact bit-identical result as
/// [`build_discharge_for_scene`].
pub(crate) fn build_initial_discharge_for_scene(
    kind: SceneKind,
    eta: f64,
    seed: u64,
    rod_height: f64,
) -> Result<(Vec<Structure>, Vec<LightningRod>, Discharge, usize), LightningError> {
    match kind {
        SceneKind::Storm => build_storm_initial(eta, seed),
        SceneKind::Rod => build_rod_initial(eta, seed, rod_height),
        SceneKind::Eta => build_eta_initial(eta, seed),
        SceneKind::Lichtenberg => build_lichtenberg_initial(eta, seed),
    }
}

/// Builds the structures, air-terminal rods, fully grown discharge, and struck structure id for `kind`.
pub(crate) fn build_discharge_for_scene(
    kind: SceneKind,
    eta: f64,
    seed: u64,
    rod_height: f64,
) -> Result<(Vec<Structure>, Vec<LightningRod>, Discharge, f64), LightningError> {
    let (structures, rods, mut discharge, max_steps) =
        build_initial_discharge_for_scene(kind, eta, seed, rod_height)?;
    if max_steps == usize::MAX {
        let _ = discharge.grow_until_contact();
    } else {
        discharge.grow_steps(max_steps);
    }
    let struck_id = match_struck_structure_id(kind, &structures, &discharge);
    Ok((structures, rods, discharge, struck_id))
}

fn build_structured_discharge(
    width: usize,
    height: usize,
    cell_size: f64,
    launch_x: usize,
    structures: &[Structure],
    eta: f64,
    seed: u64,
) -> Result<Discharge, LightningError> {
    let mut cfg = GridConfig::cloud_to_ground_2d(width, height, cell_size).with_seeds(vec![[
        launch_x,
        height - 1,
        0,
    ]]);
    let inv = 1.0 / cell_size;
    for s in structures {
        if !s.top_y.is_finite() || s.top_y < 0.0 {
            return Err(LightningError::InvalidRodHeight { height: s.top_y });
        }
        let x0 = (float::floor(s.x_min.max(0.0) * inv) as usize).min(width - 1);
        let x1 = (float::round(s.x_max.max(s.x_min).max(0.0) * inv) as usize).min(width - 1);
        let top_y = (float::round(s.top_y * inv) as usize).min(height.saturating_sub(2));
        cfg.add_grounded_rect_2d(x0, x1, top_y);
    }
    Discharge::new(cfg, eta, seed)
}

fn build_storm_initial(
    eta: f64,
    seed: u64,
) -> Result<(Vec<Structure>, Vec<LightningRod>, Discharge, usize), LightningError> {
    // Village cross-section: 120 × 84 cells @ 1.5 m = 180 m wide × 126 m tall
    let w = 120usize;
    let h = 84usize;
    let cell = 1.5_f64;
    let structures = vec![
        Structure {
            id: 1,
            x_min: 85.5,
            x_max: 91.5,
            top_y: 40.5,
        },
        Structure {
            id: 2,
            x_min: 72.0,
            x_max: 85.5,
            top_y: 15.0,
        },
        Structure {
            id: 3,
            x_min: 28.0,
            x_max: 44.0,
            top_y: 10.5,
        },
        Structure {
            id: 4,
            x_min: 132.0,
            x_max: 148.0,
            top_y: 12.0,
        },
        Structure {
            id: 5,
            x_min: 158.0,
            x_max: 164.0,
            top_y: 16.5,
        },
    ];
    let rods = vec![LightningRod::new(88.5, 0.0, 0.0, 40.5)?];
    let mut rng = Rng::new(seed ^ 0x9E37_79B9_7F4A_7C15);
    let launch_x = rng.range_u32(24, (w - 24) as u32) as usize;
    let discharge = build_structured_discharge(w, h, cell, launch_x, &structures, eta, seed)?;
    Ok((structures, rods, discharge, usize::MAX))
}

fn build_rod_initial(
    eta: f64,
    seed: u64,
    rod_height: f64,
) -> Result<(Vec<Structure>, Vec<LightningRod>, Discharge, usize), LightningError> {
    // Lightning rod protecting a pitched-roof house: 120 × 84 @ 1.0 m
    let w = 120usize;
    let h = 84usize;
    let cell = 1.0_f64;
    let rod_x = 52.0;
    let structures = vec![
        Structure {
            id: 1,
            x_min: rod_x - 1.0,
            x_max: rod_x + 1.0,
            top_y: rod_height,
        },
        Structure {
            id: 2,
            x_min: 56.0,
            x_max: 68.0,
            top_y: 8.5,
        },
    ];
    let rods = vec![LightningRod::new(rod_x, 0.0, 0.0, rod_height)?];
    let mut rng = Rng::new(seed ^ 0xA5A5_5A5A_1234_5678);
    let launch_x = rng.range_u32(42, 76) as usize;
    let discharge = build_structured_discharge(w, h, cell, launch_x, &structures, eta, seed)?;
    let _ = Vec3::ZERO;
    Ok((structures, rods, discharge, usize::MAX))
}

fn build_eta_initial(
    eta: f64,
    seed: u64,
) -> Result<(Vec<Structure>, Vec<LightningRod>, Discharge, usize), LightningError> {
    let w = 96usize;
    let h = 84usize;
    let cfg = GridConfig::cloud_to_ground_2d(w, h, 1.0);
    let discharge = Discharge::new(cfg, eta, seed)?;
    Ok((Vec::new(), Vec::new(), discharge, 1800))
}

fn build_lichtenberg_initial(
    eta: f64,
    seed: u64,
) -> Result<(Vec<Structure>, Vec<LightningRod>, Discharge, usize), LightningError> {
    let size = 97usize;
    let cfg = GridConfig::radial_2d(size, 0.006);
    let discharge = Discharge::new(cfg, eta, seed)?;
    Ok((Vec::new(), Vec::new(), discharge, 1600))
}
