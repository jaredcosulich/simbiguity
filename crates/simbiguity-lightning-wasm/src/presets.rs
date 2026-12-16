//! Preset discharge builders for the four interactive lightning scenes.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_lightning::{
    strike_point_from_x, Discharge, GridConfig, LightningError, LightningRod, Structure,
};

use crate::scenes::SceneKind;

/// Returns `true` when `struck_id` matches the scene's primary tall target (spire or rod).
pub(crate) fn is_primary_hit(kind: SceneKind, struck_id: f64) -> bool {
    match kind {
        SceneKind::Storm | SceneKind::Rod => (struck_id - 1.0).abs() < 0.5,
        SceneKind::Eta | SceneKind::Lichtenberg => false,
    }
}

/// Builds the structures, air-terminal rods, grown discharge, and struck structure id for `kind`.
pub(crate) fn build_discharge_for_scene(
    kind: SceneKind,
    eta: f64,
    seed: u64,
    rod_height: f64,
) -> Result<(Vec<Structure>, Vec<LightningRod>, Discharge, f64), LightningError> {
    match kind {
        SceneKind::Storm => build_storm_scene(eta, seed),
        SceneKind::Rod => build_rod_scene(eta, seed, rod_height),
        SceneKind::Eta => build_eta_scene(eta, seed),
        SceneKind::Lichtenberg => build_lichtenberg_scene(eta, seed),
    }
}

fn build_storm_scene(
    eta: f64,
    seed: u64,
) -> Result<(Vec<Structure>, Vec<LightningRod>, Discharge, f64), LightningError> {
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
    let outcome = strike_point_from_x(w, h, cell, launch_x, &[], &structures, eta, seed)?;
    let struck_id = outcome
        .structure_index
        .and_then(|i| structures.get(i))
        .map_or(-1.0, |s| f64::from(s.id));
    Ok((structures, rods, outcome.discharge, struck_id))
}

fn build_rod_scene(
    eta: f64,
    seed: u64,
    rod_height: f64,
) -> Result<(Vec<Structure>, Vec<LightningRod>, Discharge, f64), LightningError> {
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
    let outcome = strike_point_from_x(w, h, cell, launch_x, &[], &structures, eta, seed)?;
    let struck_id = outcome
        .structure_index
        .and_then(|i| structures.get(i))
        .map_or(-1.0, |s| f64::from(s.id));
    Ok((structures, rods, outcome.discharge, struck_id))
}

fn build_eta_scene(
    eta: f64,
    seed: u64,
) -> Result<(Vec<Structure>, Vec<LightningRod>, Discharge, f64), LightningError> {
    let w = 96usize;
    let h = 84usize;
    let cfg = GridConfig::cloud_to_ground_2d(w, h, 1.0);
    let mut discharge = Discharge::new(cfg, eta, seed)?;
    discharge.grow_steps(1800);
    Ok((Vec::new(), Vec::new(), discharge, -1.0))
}

fn build_lichtenberg_scene(
    eta: f64,
    seed: u64,
) -> Result<(Vec<Structure>, Vec<LightningRod>, Discharge, f64), LightningError> {
    let size = 97usize;
    let cfg = GridConfig::radial_2d(size, 0.006);
    let mut discharge = Discharge::new(cfg, eta, seed)?;
    discharge.grow_steps(1600);
    Ok((Vec::new(), Vec::new(), discharge, -1.0))
}
