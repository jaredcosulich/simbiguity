//! Determinism probe, snapshot-replay verification, and state fingerprinting
//! for `simbiguity-moisture-wasm`.

use simbiguity_core::determinism::replay_check;
use simbiguity_core::{Fingerprint, Seconds, Simulation};
use simbiguity_math::Vec2;
use simbiguity_moisture::{Sheet, SheetMaterial};

const DT: Seconds = Seconds(2.0);

fn build_sim(scenario: u32, seed: u32) -> Option<Sheet> {
    let sorptivity = if scenario == 0 { 0.1e-3 } else { 0.2e-3 };
    let mat = SheetMaterial::porous(0.40, sorptivity, 0.35, 1.0e-3).ok()?;
    let mut sheet = Sheet::new(12, 12, 2.0e-3, mat).ok()?;
    let offset = 0.0002 * f64::from(seed % 5);
    sheet
        .drip_solute(Vec2::new(0.012 + offset, 0.012), 2.5e-9, 1.0, 4.0e-3)
        .ok()?;
    Some(sheet)
}

pub(crate) fn mix_sheet(fp: &mut Fingerprint, sheet: &Sheet) {
    fp.f64(sheet.time_s())
        .f64s(sheet.moisture_grid())
        .f64s(sheet.surface_water_grid())
        .f64s(sheet.mobile_solute_grid())
        .f64s(sheet.surface_solute_grid())
        .f64s(sheet.stain_grid());
}

fn fingerprint_sim(sheet: &Sheet) -> u64 {
    let mut fp = Fingerprint::new();
    mix_sheet(&mut fp, sheet);
    fp.finish()
}

pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    fingerprint_sim(&sim)
}

pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let Some(mut sim) = build_sim(scenario, seed) else {
        return 0;
    };
    for _ in 0..steps {
        sim.step(DT);
    }
    replay_check(&mut sim, DT, k, fingerprint_sim).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    /// Native probe and snapshot-replay outputs match the committed golden
    /// fingerprints in `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            super::probe,
            super::replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
}
