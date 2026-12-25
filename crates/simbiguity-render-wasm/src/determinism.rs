//! Determinism probe, replay check, and golden-hash test for
//! `simbiguity-render-wasm`.

use simbiguity_core::Fingerprint;

use crate::camera::CameraView;
use crate::materials::MaterialsView;
use crate::world::WorldView;

#[inline(never)]
fn mix_words(fp: &mut Fingerprint, words: &[u32]) {
    for &w in words {
        fp.u32(w);
    }
}

#[inline(never)]
fn fingerprint_materials(v: &MaterialsView) -> u64 {
    let mut fp = Fingerprint::new();
    fp.u32(v.preset)
        .u32(v.lights)
        .f64s(&[
            v.distance,
            v.scene.ev100,
            v.scene.ambient_lux,
            v.camera.yaw,
            v.camera.pitch,
            v.camera.distance,
            v.camera.target.x,
            v.camera.target.y,
            v.camera.target.z,
        ])
        .usize(v.scene.nodes.len())
        .usize(v.scene.lights.len());
    mix_words(&mut fp, v.out.words());
    fp.finish()
}

#[inline(never)]
fn fingerprint_camera(v: &CameraView) -> u64 {
    let mut fp = Fingerprint::new();
    fp.f64s(&[
        v.dials.aperture,
        v.dials.shutter,
        v.dials.iso,
        v.fan_angle,
        v.scene.ev100,
        v.camera.yaw,
        v.camera.pitch,
        v.camera.distance,
    ])
    .u32(u32::from(v.daylight) | (u32::from(v.autofocus) << 1))
    .usize(v.scene.nodes.len());
    mix_words(&mut fp, v.out.words());
    fp.finish()
}

/// Canonical 64-bit FNV-1a fingerprint for handle `h`, or `0` if invalid.
pub(crate) fn fingerprint(h: u32) -> u64 {
    let fp = crate::materials::fingerprint_with(h, fingerprint_materials);
    if fp != 0 {
        return fp;
    }
    let fp = crate::camera::fingerprint_with(h, fingerprint_camera);
    if fp != 0 {
        return fp;
    }
    crate::world::fingerprint_with(h, WorldView::fingerprint)
}

/// Encodes a deterministic `64 × 64` scene frame after `steps` steps and
/// hashes the readouts and draw commands. `scenario == 2` exercises the
/// unified walkable world (`WorldView`).
pub(crate) fn probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    if scenario == 2 {
        let hour = 12.0 + f64::from(seed % 5) * 0.5;
        let mut view = WorldView::new(seed, hour);
        let _ = view.stream_step(f64::INFINITY);
        for _ in 0..steps.min(256) {
            view.step(1.0, 0.0, 1.0 / 60.0);
        }
        let _ = view.encode(64, 64);
        let mut fp = Fingerprint::new();
        fp.u32(scenario)
            .u32(seed)
            .u32(steps)
            .u64(view.fingerprint());
        return fp.finish();
    }
    let lights = if scenario & 1 == 0 { 1 } else { 4 };
    let distance = 1.0 + f64::from(seed % 5) * 0.25;
    let mut view = MaterialsView::new(distance, lights);
    let yaw_step = (3.0 + f64::from(seed % 7) * 0.5).to_radians();
    let pitch_step = (1.0 + f64::from(scenario % 3) * 0.5).to_radians();
    for _ in 0..steps.min(256) {
        view.camera.orbit(yaw_step, pitch_step);
    }
    let readouts = view.readouts();
    let words = view.encode(64, 64);
    let mut fp = Fingerprint::new();
    fp.u32(scenario).u32(seed).u32(steps);
    fp.f64s(&readouts);
    fp.usize(words.len());
    mix_words(&mut fp, words);
    if let Some(mesh) = view.scene.meshes.first() {
        fp.usize(mesh.vertices.len());
        fp.f32s(&mesh.vertices);
    }
    fp.finish()
}

/// Runs [`probe`] twice at `steps + k` and returns the fingerprint when both
/// runs agree bit-for-bit, or `0` on mismatch.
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
    /// Native probe and replay outputs match the committed golden fingerprints
    /// in `determinism.toml`.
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
