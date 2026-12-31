//! Determinism probes and golden-fingerprint tests for `simbiguity-audio-wasm`.

use std::vec;
use std::vec::Vec;

use simbiguity_audio::{Soundscape, WorldInput};
use simbiguity_core::{Fingerprint, Snapshot};
use simbiguity_geometry::{
    material_index, Absorber, AcousticLayout, Emitter, EmitterKind, FloorPatch, LayoutPortal,
    LayoutRoom, OUTSIDE_ROOM,
};

use crate::state::State;

/// Embedded copy of the flagship period room's acoustic layout for deterministic
/// soundscape probing without depending on `simbiguity-render-wasm`.
fn flagship_probe_layout() -> AcousticLayout {
    let idx = |id: &str| material_index(id).unwrap_or(0);
    AcousticLayout {
        rooms: vec![LayoutRoom {
            min: [-2.4, 0.0, -2.2],
            max: [2.4, 3.0, 2.2],
            floor: idx("oak"),
            walls: idx("lime-plaster"),
            ceiling: idx("lime-plaster"),
        }],
        patches: vec![FloorPatch {
            room: 0,
            min: [-0.905, -1.005],
            max: [1.545, 0.845],
            material: idx("wool-carpet"),
        }],
        portals: vec![
            LayoutPortal {
                rooms: [0, OUTSIDE_ROOM],
                centre: [2.4, 1.6, -0.15],
                width: 1.50,
                height: 1.60,
                leaf: idx("glass"),
                open: 0.0,
            },
            LayoutPortal {
                rooms: [0, OUTSIDE_ROOM],
                centre: [-1.35, 1.02, -2.2],
                width: 0.82,
                height: 2.04,
                leaf: idx("oak"),
                open: 0.0,
            },
        ],
        absorbers: vec![
            Absorber {
                room: 0,
                material: idx("linen"),
                area: 12.0,
            },
            Absorber {
                room: 0,
                material: idx("oak"),
                area: 10.0,
            },
        ],
        emitters: vec![
            Emitter {
                kind: EmitterKind::Clock,
                room: 0,
                position: [1.22, 0.82, -0.15],
            },
            Emitter {
                kind: EmitterKind::Curtain,
                room: 0,
                position: [2.24, 1.55, 0.55],
            },
        ],
    }
}

fn flagship_walk_input(step: u32) -> WorldInput {
    let t = f64::from(step) / 60.0;
    WorldInput {
        eye: [-1.6 + 1.4 * t, 1.6, 1.2 - 0.7 * t],
        yaw: -0.68 + 0.02 * f64::from(step),
        grounded: true,
        door_open: Vec::new(),
        curtain_speed: if step % 60 < 30 { 0.35 } else { 0.0 },
    }
}

fn hash_soundscape_step(fp: &mut Fingerprint, sc: &mut Soundscape, step: u32) {
    let input = flagship_walk_input(step);
    let evs = sc.step(&input);
    fp.usize(evs.len());
    for ev in evs {
        fp.u32(ev.kind as u32)
            .usize(ev.bank)
            .f64(ev.offset_samples)
            .f64(ev.gain)
            .f64(ev.dry)
            .f64(ev.wet)
            .usize(ev.room.index())
            .f64(ev.cutoff_hz)
            .f64s(&ev.ears.delay_s)
            .f64s(&ev.ears.iir[0].0)
            .f64s(&ev.ears.iir[0].1)
            .f64s(&ev.ears.iir[1].0)
            .f64s(&ev.ears.iir[1].1);
    }
}

fn probe_flagship_soundscape(seed: u32, steps: u32) -> u64 {
    let layout = flagship_probe_layout();
    let Ok(mut sc) = Soundscape::from_layout(&layout, u64::from(seed)) else {
        return 0;
    };
    let mut fp = Fingerprint::new();
    fp.usize(sc.banks().len());
    for bank in sc.banks() {
        fp.usize(bank.len()).f32s(bank);
    }
    for ir in sc.impulse_responses() {
        fp.usize(ir.len()).f32s(ir);
    }
    let count = steps.min(600);
    for step in 0..count {
        hash_soundscape_step(&mut fp, &mut sc, step);
    }
    let out = fp.finish();
    if out == 0 {
        1
    } else {
        out
    }
}

/// Runs a small, self-contained acoustic walk through the two-room scene (or,
/// for `scenario == 2`, the flagship room [`Soundscape`]) and hashes its output.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    if scenario == 2 {
        return probe_flagship_soundscape(seed, steps);
    }
    let mut state = State::default();
    let frac = f64::from(seed % 100) / 100.0;
    state.source_power = 55.0 + 10.0 * frac;
    if scenario % 2 == 1 {
        state.door_open = 1.0;
        state.listener = [13.0, 3.0 + frac];
    } else {
        state.door_open = 0.25 * frac;
        state.listener = [4.0 + frac, 4.0];
    }

    let mut fp = Fingerprint::new();
    if state.hear().is_ok() {
        fp.f64s(&state.heard);
    }

    let count = steps.min(64);
    for step in 0..count {
        let t = f64::from(step + 1) / f64::from(count.max(1));
        state.door_open = (0.1 + 0.85 * t).clamp(0.0, 1.0);
        state.listener = [2.0 + 14.0 * t, 2.5 + 3.0 * frac];
        state.facing = 0.25 * f64::from(step);
        if state.hear().is_ok() {
            fp.f64s(&state.heard);
        }
    }

    for room in 0..2 {
        for band in 0..6 {
            if let Ok(t_sab) = state.rt60(room, band, false) {
                fp.f64(t_sab);
            }
            if let Ok(t_eyr) = state.rt60(room, band, true) {
                fp.f64(t_eyr);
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

/// Runs `probe` twice at `steps + k` (using [`Snapshot`] save/restore at `steps`
/// for `scenario == 2`) and returns the digest when both runs match bit-for-bit,
/// or `0` on mismatch.
pub(crate) fn replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let total = steps.saturating_add(k);
    if scenario == 2 {
        let layout = flagship_probe_layout();
        let Ok(mut sc) = Soundscape::from_layout(&layout, u64::from(seed)) else {
            return 0;
        };
        let split = steps.min(600);
        let end = total.min(600);
        let mut fp_prefix = Fingerprint::new();
        fp_prefix.usize(sc.banks().len());
        for bank in sc.banks() {
            fp_prefix.usize(bank.len()).f32s(bank);
        }
        for ir in sc.impulse_responses() {
            fp_prefix.usize(ir.len()).f32s(ir);
        }
        for step in 0..split {
            hash_soundscape_step(&mut fp_prefix, &mut sc, step);
        }
        let snap = sc.snapshot();
        let mut fp_a = fp_prefix;
        for step in split..end {
            hash_soundscape_step(&mut fp_a, &mut sc, step);
        }
        sc.restore(&snap);
        let mut fp_b = fp_prefix;
        for step in split..end {
            hash_soundscape_step(&mut fp_b, &mut sc, step);
        }
        let a = fp_a.finish();
        let b = fp_b.finish();
        let norm = if b == 0 { 1 } else { b };
        return if a == b { norm } else { 0 };
    }
    let a = probe(scenario, seed, total);
    let b = probe(scenario, seed, total);
    if a == b {
        b
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    /// Verifies that the audio bridge's probe and replay exports match every
    /// golden case recorded in `determinism.toml`.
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
