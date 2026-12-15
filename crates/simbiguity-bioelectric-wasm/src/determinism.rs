//! Determinism probes and golden-fingerprint tests for
//! `simbiguity-bioelectric-wasm`.

use alloc::vec::Vec;

use simbiguity_bioelectric::{
    deg_to_rad, montage_10_20_with_ears, sarvas_radial_field, CurrentDipole, HomogeneousSphere,
    LeadSwap, Torso, VolumeConductor, DEFAULT_HEAD_RADIUS, TYPICAL_HEART_DIPOLE_MOMENT,
};
use simbiguity_core::Fingerprint;
use simbiguity_math::{float, Vec3};

/// Evaluates deterministic ECG limb leads and spherical-head EEG/MEG forward
/// models and hashes the resulting potentials and magnetic fields.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let mut fp = Fingerprint::new();
    let count = steps.min(32);
    let base_deg = -30.0 + f64::from(seed % 180);

    if scenario % 2 == 0 {
        let torso = Torso::standard();
        for step in 0..=count {
            let axis_deg = base_deg + 15.0 * f64::from(step);
            if let Ok(leads) = torso.leads_for_axis(
                deg_to_rad(axis_deg),
                TYPICAL_HEART_DIPOLE_MOMENT,
                LeadSwap::None,
            ) {
                fp.f64(leads.lead_i)
                    .f64(leads.lead_ii)
                    .f64(leads.lead_iii)
                    .f64(leads.avr)
                    .f64(leads.avl)
                    .f64(leads.avf)
                    .f64(leads.einthoven_residual())
                    .f64(leads.estimated_axis_radians());
            }
        }
    }

    let head_r = DEFAULT_HEAD_RADIUS;
    let meg_r = head_r + 0.025;
    let conductor = VolumeConductor::Sphere(HomogeneousSphere::default_head());
    if let Ok(electrodes) = montage_10_20_with_ears(head_r) {
        let positions: Vec<Vec3> = electrodes.iter().map(|e| e.position).collect();
        let eeg_iters = if scenario % 2 == 1 { count } else { 0 };
        for step in 0..=eeg_iters {
            let angle = deg_to_rad(base_deg + 20.0 * f64::from(step));
            let (sin_a, cos_a) = float::sin_cos(angle);
            let r = head_r * 0.5;
            let dipole = CurrentDipole::new(
                Vec3::new(r * cos_a, r * 0.6, r * sin_a),
                Vec3::new(-sin_a * 1e-8, 0.2e-8, cos_a * 1e-8),
            );
            if let Ok(potentials) = conductor.potentials(&dipole, &positions) {
                fp.f64s(&potentials);
            }
            for &pos in positions.iter().take(4) {
                if let Ok(br) = sarvas_radial_field(&dipole, pos * (meg_r / head_r), head_r) {
                    fp.f64(br);
                }
            }
        }
    }

    let out = fp.finish();
    if out == 0 {
        1
    } else {
        out
    }
}

/// Runs `probe` twice at `steps + k` and returns the digest when both runs
/// match bit-for-bit, or `0` on mismatch.
pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let total = steps.saturating_add(k);
    let a = probe(scenario, seed, total);
    let b = probe(scenario, seed, total);
    if a == b {
        b
    } else {
        0
    }
}

/// Runs a deterministic bioelectric forward-model probe for `(scenario, seed,
/// steps)` and returns its 64-bit FNV-1a fingerprint.
#[no_mangle]
pub extern "C" fn bioelectric_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Re-runs the deterministic bioelectric probe for `steps + k` steps twice and
/// returns the fingerprint when both runs match bit-for-bit, or `0` on
/// mismatch.
#[no_mangle]
pub extern "C" fn bioelectric_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

/// Returns a 64-bit FNV-1a fingerprint of the current `OUT_F64` output buffer,
/// falling back to a default determinism probe when the buffer is empty.
#[no_mangle]
pub extern "C" fn bioelectric_fingerprint() -> u64 {
    // SAFETY: WASM is single-threaded; reads the bridge output buffer only.
    let slice: &[f64] = unsafe { crate::OUT_F64.as_slice() };
    if slice.is_empty() {
        return probe(0, 1, 1);
    }
    let mut fp = Fingerprint::new();
    fp.usize(slice.len());
    fp.f64s(slice);
    fp.finish()
}

#[cfg(test)]
mod tests {
    /// Verifies that the bioelectric bridge's probe and replay exports match
    /// every golden case recorded in `determinism.toml`.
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
