//! Live engineering readouts for the Brittle Fracture ("Things that break")
//! demo.

use simbiguity_physics::World;

use super::FloorKind;

/// Live measurements exported to the Breakage demo UI.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BreakageReadouts {
    /// Simulated elapsed time, s.
    pub time: f64,
    /// Configured drop height, m.
    pub drop_height: f64,
    /// Active floor material index (`0` stone, `1` oak, `2` carpet).
    pub floor_id: f64,
    /// Total pieces across all dynamic test specimens (intact + shards).
    pub total_pieces: f64,
    /// Number of fracture events triggered so far.
    pub fracture_count: f64,
    /// Peak Hertzian ring tensile stress recorded in a fracture (MPa).
    pub peak_stress_mpa: f64,
    /// Sampled Weibull fracture strength of the breaking specimen (MPa).
    pub strength_mpa: f64,
    /// Cumulative impact energy of fracture events (J).
    pub impact_energy_j: f64,
    /// Current glass piece count.
    pub glass_pieces: f64,
    /// Current porcelain piece count.
    pub porcelain_pieces: f64,
    /// Current brass piece count (always 1 when present).
    pub brass_pieces: f64,
}

impl BreakageReadouts {
    /// Indexed slot (`0..=10`) matching the WASM ABI.
    pub fn slot(&self, i: u32) -> Option<f64> {
        match i {
            0 => Some(self.time),
            1 => Some(self.drop_height),
            2 => Some(self.floor_id),
            3 => Some(self.total_pieces),
            4 => Some(self.fracture_count),
            5 => Some(self.peak_stress_mpa),
            6 => Some(self.strength_mpa),
            7 => Some(self.impact_energy_j),
            8 => Some(self.glass_pieces),
            9 => Some(self.porcelain_pieces),
            10 => Some(self.brass_pieces),
            _ => None,
        }
    }
}

/// Counts dynamic specimen pieces in `world` and builds [`BreakageReadouts`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn collect_readouts(
    world: &World,
    elapsed: f64,
    drop_height: f64,
    floor: FloorKind,
    fracture_count: usize,
    peak_stress_mpa: f64,
    strength_mpa: f64,
    impact_energy_j: f64,
) -> BreakageReadouts {
    let mut glass_pieces = 0usize;
    let mut porcelain_pieces = 0usize;
    let mut brass_pieces = 0usize;
    for b in &world.bodies {
        if b.kinematic {
            continue;
        }
        match b.material {
            Some("glass") => glass_pieces += 1,
            Some("porcelain") => porcelain_pieces += 1,
            Some("brass") => brass_pieces += 1,
            _ => {}
        }
    }
    let total_pieces = glass_pieces + porcelain_pieces + brass_pieces;
    BreakageReadouts {
        time: elapsed,
        drop_height,
        floor_id: floor.index() as f64,
        total_pieces: total_pieces as f64,
        fracture_count: fracture_count as f64,
        peak_stress_mpa,
        strength_mpa,
        impact_energy_j,
        glass_pieces: glass_pieces as f64,
        porcelain_pieces: porcelain_pieces as f64,
        brass_pieces: brass_pieces as f64,
    }
}
