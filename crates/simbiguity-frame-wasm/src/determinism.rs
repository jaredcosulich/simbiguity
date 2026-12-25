//! Stateless determinism probe and replay for `simbiguity-frame-wasm`.
//!
//! Applies a deterministic built-in scene-wire packet into a [`SceneMirror`],
//! encodes draw commands across `steps` camera angles, and fingerprints the
//! resulting command-buffer words.

use std::vec::Vec;

use simbiguity_core::Fingerprint;
use simbiguity_render::{
    encode_frame, CommandBuffer, FrameBuf, SceneMirror, WIRE_MAGIC, WIRE_VERSION,
};

fn push_u8(b: &mut Vec<u8>, v: u8) {
    b.push(v);
}

fn push_u32(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}

fn push_f32(b: &mut Vec<u8>, v: f32) {
    push_u32(b, v.to_bits());
}

fn push_f64(b: &mut Vec<u8>, v: f64) {
    b.extend_from_slice(&v.to_bits().to_le_bytes());
}

fn push_orbit_camera(b: &mut Vec<u8>, yaw: f64, pitch: f64, distance: f64) {
    push_u8(b, 0); // OrbitCamera
    push_f64(b, 0.0);
    push_f64(b, 0.0);
    push_f64(b, 0.0);
    push_f64(b, yaw);
    push_f64(b, pitch);
    push_f64(b, distance);
    push_f64(b, 45.0_f64.to_radians());
    push_f64(b, 0.1);
    push_f64(b, 100.0);
    push_f64(b, 0.05);
    push_f64(b, 1.5);
    push_f64(b, 1.0);
    push_f64(b, 50.0);
}

fn build_sample_wire_frame(step: u32, scenario: u32, seed: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(256);
    push_u32(&mut b, WIRE_MAGIC);
    push_u32(&mut b, WIRE_VERSION);
    let yaw = 0.25 * f64::from(seed % 16) + 0.12 * f64::from(step);
    let pitch = 0.35 + 0.05 * f64::from(scenario % 3);
    let distance = 6.0 + 0.5 * f64::from(scenario % 3);

    if step == 0 {
        // SEC_CAMERA (1<<0) | SEC_MESHES (1<<3)
        push_u32(&mut b, (1 << 0) | (1 << 3));
        push_orbit_camera(&mut b, yaw, pitch, distance);
        // 1 mesh, 0 dynamic meshes, 1 changed mesh (id 0: single triangle)
        push_u32(&mut b, 1);
        push_u32(&mut b, 0);
        push_u32(&mut b, 1);
        push_u32(&mut b, 0);
        // 3 vertices * 6 f32 = 18 f32
        let verts: [f32; 18] = [
            -1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0,
            0.0,
        ];
        push_u32(&mut b, verts.len() as u32);
        for v in verts {
            push_f32(&mut b, v);
        }
        // 3 indices
        push_u32(&mut b, 3);
        push_u32(&mut b, 0);
        push_u32(&mut b, 1);
        push_u32(&mut b, 2);
        // 0 surface floats
        push_u32(&mut b, 0);
    } else {
        // Camera-only delta frame: SEC_CAMERA (1<<0)
        push_u32(&mut b, 1 << 0);
        push_orbit_camera(&mut b, yaw, pitch, distance);
    }
    b
}

/// Applies a deterministic sequence of scene-wire frames through [`SceneMirror`]
/// and [`encode_frame`], returning the 64-bit FNV-1a digest over all emitted
/// command-buffer words.
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    let mut mirror = SceneMirror::new();
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();
    let mut fp = Fingerprint::new();
    let count = steps.clamp(1, 32);
    for step in 0..count {
        let packet = build_sample_wire_frame(step, scenario, seed);
        if mirror.apply(&packet).is_err() {
            return 0;
        }
        encode_frame(
            mirror.scene(),
            mirror.camera(),
            320,
            200,
            &mut buf,
            &mut out,
        );
        fp.u32(out.words().len() as u32);
        for &w in out.words() {
            fp.u32(w);
        }
    }
    let digest = fp.finish();
    if digest == 0 {
        1
    } else {
        digest
    }
}

/// Runs [`probe`] twice at `steps + k` and returns the verified digest when
/// both runs match bit-for-bit, or `0` on mismatch.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_golden_contract() {
        let manifest = include_str!("../determinism.toml");
        let mut checked = 0usize;
        let mut mismatches = 0usize;
        let (mut scenario, mut seed, mut steps, mut k) = (0u32, 0u32, 0u32, 0u32);
        for line in manifest.lines().map(str::trim) {
            if let Some(v) = line.strip_prefix("scenario = ") {
                scenario = v.parse().expect("scenario u32");
            } else if let Some(v) = line.strip_prefix("seed = ") {
                seed = v.parse().expect("seed u32");
            } else if let Some(v) = line.strip_prefix("steps = ") {
                steps = v.parse().expect("steps u32");
            } else if let Some(v) = line.strip_prefix("k = ") {
                k = v.parse().expect("k u32");
            } else if let Some(v) = line.strip_prefix("fingerprint = ") {
                let expected: u64 = v.trim_matches('"').parse().expect("fingerprint u64");
                let actual = probe(scenario, seed, steps);
                if actual != expected {
                    mismatches += 1;
                }
                let replayed = replay(scenario, seed, steps, k);
                assert_ne!(replayed, 0, "replay must not mismatch");
                assert_eq!(replayed, probe(scenario, seed, steps + k));
                checked += 1;
            }
        }
        assert!(
            checked >= 1,
            "determinism.toml must declare at least one case"
        );
        assert_eq!(
            mismatches, 0,
            "golden fingerprint mismatch in determinism.toml"
        );
    }

    /// Verifies that `frame_det_probe` and `frame_det_replay` match every
    /// golden fingerprint recorded in `determinism.toml` with zero mismatches.
    #[test]
    fn frame_det_probe_matches_contract() {
        assert_golden_contract();
    }

    /// Every recorded `determinism.toml` case reproduces its exact golden
    /// 64-bit FNV-1a command-buffer digest on native replay.
    #[test]
    fn determinism_golden_matches() {
        assert_golden_contract();
    }
}
