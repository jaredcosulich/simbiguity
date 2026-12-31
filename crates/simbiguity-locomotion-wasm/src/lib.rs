//! WebAssembly browser bridge for `simbiguity-locomotion`.
//!
//! Exports a flat C ABI (`locomotion_*`) with zero external dependencies,
//! consumed by `site/js/engines/locomotion.js`.
#![deny(missing_docs)]
#![allow(static_mut_refs)]
#![allow(clippy::missing_safety_doc)]

mod body_meshes;
mod determinism;
pub mod paddock;
mod paddock_abi;
mod paddock_assets;
mod paddock_dust;
mod paddock_grass;
mod paddock_pose;
mod paddock_readouts;
mod paddock_terrain;
#[cfg(test)]
mod paddock_tests;
mod quadruped_mesh;
mod skin_builder;
mod swim_fly;

pub use paddock::{
    paddock_ground_at, PaddockView, BENCH_GRASS_BLADES, DEFAULT_GRASS_BLADES, FIXED_DT,
};
pub use paddock_abi::{
    locomotion_paddock_advance, locomotion_paddock_commands_len, locomotion_paddock_commands_ptr,
    locomotion_paddock_encode, locomotion_paddock_fingerprint, locomotion_paddock_free,
    locomotion_paddock_mesh_count, locomotion_paddock_mesh_indices_len,
    locomotion_paddock_mesh_indices_ptr, locomotion_paddock_mesh_skin_len,
    locomotion_paddock_mesh_skin_ptr, locomotion_paddock_mesh_surface_len,
    locomotion_paddock_mesh_surface_ptr, locomotion_paddock_mesh_version,
    locomotion_paddock_mesh_vertices_len, locomotion_paddock_mesh_vertices_ptr,
    locomotion_paddock_new, locomotion_paddock_orbit, locomotion_paddock_readouts,
    locomotion_paddock_set_camera_preset, locomotion_paddock_set_follow,
    locomotion_paddock_set_gait_override, locomotion_paddock_set_speed,
    locomotion_paddock_set_terrain, locomotion_paddock_text_ptr, locomotion_paddock_texture_count,
    locomotion_paddock_texture_height, locomotion_paddock_texture_pixels_len,
    locomotion_paddock_texture_pixels_ptr, locomotion_paddock_texture_srgb,
    locomotion_paddock_texture_width, locomotion_paddock_zoom,
};
pub use swim_fly::{
    locomotion_fly_eval, locomotion_fly_live_init, locomotion_fly_live_step, locomotion_swim_eval,
    locomotion_swim_live_init, locomotion_swim_live_step,
};

use simbiguity_core::Seconds;
use simbiguity_locomotion::{Animal, BodyPlan, Gait, LocomotionError, Species};
use simbiguity_math::float::{cos, sin};

struct LiveAnimal {
    animal: Animal,
    terrain_kind: u32,
    history: Vec<[f64; 8]>,
}

static mut OUT_BUF: Vec<f64> = Vec::new();
static mut LAST_ERROR: String = String::new();
static mut LIVE_ANIMAL: Option<LiveAnimal> = None;

fn write_error(out: &mut String, err: &LocomotionError) {
    out.clear();
    match err {
        LocomotionError::NonPositiveStep(_) => {
            out.push_str("time step must be finite and positive")
        }
        LocomotionError::InvalidParameter { name, .. } => {
            out.push_str("invalid parameter `");
            out.push_str(name);
            out.push('`');
        }
        LocomotionError::InvalidBodyPlan(reason) => {
            out.push_str("invalid body plan: ");
            out.push_str(reason);
        }
        LocomotionError::IncompatibleGait { reason } => {
            out.push_str("incompatible gait: ");
            out.push_str(reason);
        }
    }
}

pub(crate) fn set_error(err: LocomotionError) -> i32 {
    unsafe {
        write_error(&mut LAST_ERROR, &err);
    }
    -1
}

pub(crate) fn set_error_msg(msg: &str) -> i32 {
    unsafe {
        LAST_ERROR.clear();
        LAST_ERROR.push_str(msg);
    }
    -1
}

pub(crate) fn write_out_buf(out: Vec<f64>) -> i32 {
    let len = out.len() as i32;
    unsafe {
        OUT_BUF = out;
    }
    len
}

fn decode_species(code: u32) -> Option<Species> {
    match code {
        0 => Some(Species::Human),
        1 => Some(Species::Dog),
        2 => Some(Species::Horse),
        3 => Some(Species::Cat),
        _ => None,
    }
}

fn decode_gait_override(code: i32) -> Result<Option<Gait>, &'static str> {
    match code {
        -1 => Ok(None),
        0 => Ok(Some(Gait::Walk)),
        1 => Ok(Some(Gait::Run)),
        2 => Ok(Some(Gait::Trot)),
        3 => Ok(Some(Gait::Pace)),
        4 => Ok(Some(Gait::Canter)),
        5 => Ok(Some(Gait::Gallop)),
        _ => Err("unknown gait override code"),
    }
}

fn encode_gait(gait: Gait) -> f64 {
    match gait {
        Gait::Walk => 0.0,
        Gait::Run => 1.0,
        Gait::Trot => 2.0,
        Gait::Pace => 3.0,
        Gait::Canter => 4.0,
        Gait::Gallop => 5.0,
    }
}

fn ground_fn(terrain_kind: u32, x: f64) -> f64 {
    match terrain_kind {
        1 => 0.10 * sin(1.35 * x) + 0.05 * sin(3.1 * x + 0.7) + 0.025 * cos(5.2 * x),
        _ => 0.0,
    }
}

fn sample_row(animal: &Animal) -> [f64; 8] {
    let st = animal.state_snapshot_ref();
    let contacts = animal.foot_contacts();
    let mut c = [0.0; 4];
    for (i, fc) in contacts.iter().enumerate() {
        if i < 4 {
            c[i] = if fc.in_contact { 1.0 } else { 0.0 };
        }
    }
    [
        st.time,
        st.position.x,
        st.position.y,
        st.speed,
        c[0],
        c[1],
        c[2],
        c[3],
    ]
}

trait AnimalStateRef {
    fn state_snapshot_ref(&self) -> &simbiguity_locomotion::AnimalState;
}

impl AnimalStateRef for Animal {
    fn state_snapshot_ref(&self) -> &simbiguity_locomotion::AnimalState {
        <Animal as simbiguity_core::Simulation>::state(self)
    }
}

fn pack_animal(animal: &Animal, terrain_kind: u32, history: &[[f64; 8]]) -> i32 {
    let st = animal.state_snapshot_ref();
    let plan = animal.body_plan();
    let n = st.leg_count;
    let mut out = Vec::with_capacity(19 + 10 * n + 8 * history.len());
    out.push(st.time);
    out.push(st.position.x);
    out.push(st.position.y);
    out.push(st.position.z);
    out.push(st.velocity.x);
    out.push(st.velocity.y);
    out.push(st.velocity.z);
    out.push(st.speed);
    out.push(st.target_speed);
    out.push(st.froude_number);
    out.push(encode_gait(st.gait));
    out.push(st.duty_factor);
    out.push(st.stride_frequency_hz);
    out.push(st.pitch_rad);
    out.push(plan.leg_length_m);
    out.push(plan.torso_length_m);
    out.push(terrain_kind as f64);
    out.push(n as f64);

    let contacts = animal.foot_contacts();
    let angles = animal.leg_angles();
    for i in 0..n {
        let a = &angles[i];
        let fc = &contacts[i];
        out.push(a.hip_position.x);
        out.push(a.hip_position.y);
        out.push(a.knee_position.x);
        out.push(a.knee_position.y);
        out.push(a.foot_position.x);
        out.push(a.foot_position.y);
        out.push(a.hip_rad);
        out.push(a.knee_rad);
        out.push(if fc.in_contact { 1.0 } else { 0.0 });
        out.push(fc.phase);
    }

    out.push(history.len() as f64);
    for row in history {
        out.extend_from_slice(row);
    }
    write_out_buf(out)
}

/// Browser ABI version spoken by this bridge (`locomotion_abi_version`).
pub const ABI_VERSION: u32 = 1;

/// Browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn locomotion_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn locomotion_last_error_ptr() -> *const u8 {
    LAST_ERROR.as_ptr()
}

/// Byte length of the UTF-8 error message from the last failed call.
#[no_mangle]
pub unsafe extern "C" fn locomotion_last_error_len() -> usize {
    LAST_ERROR.len()
}

/// Pointer to the most recent output `f64` buffer written by a locomotion call.
#[no_mangle]
pub unsafe extern "C" fn locomotion_out_ptr() -> *const f64 {
    OUT_BUF.as_ptr()
}

/// Number of `f64` elements currently in the output buffer.
#[no_mangle]
pub unsafe extern "C" fn locomotion_out_len() -> usize {
    OUT_BUF.len()
}

/// Evaluates the built-in terrain elevation `y(x)` in metres (`0` = flat, `1` = bumpy hills).
#[no_mangle]
pub extern "C" fn locomotion_ground_height(terrain_kind: u32, x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    ground_fn(terrain_kind, x)
}

/// Evaluates one animal deterministically from `t = 0` to `duration` seconds
/// at step `dt`, returning pose, IK leg coordinates and footfall history in `OUT_BUF`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn locomotion_eval(
    species: u32,
    target_speed: f64,
    gait_override: i32,
    terrain_kind: u32,
    duration: f64,
    dt: f64,
    seed: u64,
) -> i32 {
    let Some(sp) = decode_species(species) else {
        return set_error_msg("unknown species code");
    };
    if !target_speed.is_finite() || target_speed < 0.0 {
        return set_error(LocomotionError::InvalidParameter {
            name: "target_speed",
            value: target_speed,
        });
    }
    if !duration.is_finite() || duration < 0.0 {
        return set_error(LocomotionError::InvalidParameter {
            name: "duration",
            value: duration,
        });
    }
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(LocomotionError::NonPositiveStep(dt));
    }
    let override_gait = match decode_gait_override(gait_override) {
        Ok(g) => g,
        Err(msg) => return set_error_msg(msg),
    };
    let mut animal = match Animal::new(BodyPlan::from_species(sp), seed) {
        Ok(a) => a,
        Err(e) => return set_error(e),
    };
    animal.set_target_speed(target_speed);
    if let Err(e) = animal.set_gait_override(override_gait) {
        return set_error(e);
    }

    let total_steps = ((duration / dt).round().max(0.0) as usize).min(12_000);
    let record_window = 2.4;
    let start_record_t = (duration - record_window).max(0.0);
    let mut history = Vec::with_capacity(200);
    if total_steps == 0 {
        history.push(sample_row(&animal));
    }
    for _ in 0..total_steps {
        animal.step(Seconds(dt), |x, _| ground_fn(terrain_kind, x));
        let t = animal.state_snapshot_ref().time;
        if t >= start_record_t - 1e-9 {
            history.push(sample_row(&animal));
        }
    }
    if history.len() > 200 {
        // Downsample evenly while preserving exact endpoints.
        let mut thinned = Vec::with_capacity(200);
        let last = history.len() - 1;
        for k in 0..200 {
            let idx = (k * last) / 199;
            thinned.push(history[idx]);
        }
        history = thinned;
    }
    pack_animal(&animal, terrain_kind, &history)
}

/// Initialises the live-stepping animal state and writes its initial snapshot.
#[no_mangle]
pub unsafe extern "C" fn locomotion_live_init(
    species: u32,
    target_speed: f64,
    gait_override: i32,
    terrain_kind: u32,
    seed: u64,
) -> i32 {
    let Some(sp) = decode_species(species) else {
        return set_error_msg("unknown species code");
    };
    if !target_speed.is_finite() || target_speed < 0.0 {
        return set_error(LocomotionError::InvalidParameter {
            name: "target_speed",
            value: target_speed,
        });
    }
    let override_gait = match decode_gait_override(gait_override) {
        Ok(g) => g,
        Err(msg) => return set_error_msg(msg),
    };
    let mut animal = match Animal::new(BodyPlan::from_species(sp), seed) {
        Ok(a) => a,
        Err(e) => return set_error(e),
    };
    animal.set_target_speed(target_speed);
    if let Err(e) = animal.set_gait_override(override_gait) {
        return set_error(e);
    }
    // Brief warmup so speed and initial foot positions start cleanly mid-stride.
    let mut history = Vec::with_capacity(180);
    let dt = 1.0 / 60.0;
    for _ in 0..90 {
        animal.step(Seconds(dt), |x, _| ground_fn(terrain_kind, x));
        history.push(sample_row(&animal));
    }
    let len = pack_animal(&animal, terrain_kind, &history);
    LIVE_ANIMAL = Some(LiveAnimal {
        animal,
        terrain_kind,
        history,
    });
    len
}

/// Steps the live animal forward by `steps` ticks of `dt` seconds.
#[no_mangle]
pub unsafe extern "C" fn locomotion_live_step(
    target_speed: f64,
    gait_override: i32,
    steps: usize,
    dt: f64,
) -> i32 {
    if !target_speed.is_finite() || target_speed < 0.0 {
        return set_error(LocomotionError::InvalidParameter {
            name: "target_speed",
            value: target_speed,
        });
    }
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(LocomotionError::NonPositiveStep(dt));
    }
    let override_gait = match decode_gait_override(gait_override) {
        Ok(g) => g,
        Err(msg) => return set_error_msg(msg),
    };
    let Some(live) = LIVE_ANIMAL.as_mut() else {
        return set_error_msg("live animal not initialised");
    };
    live.animal.set_target_speed(target_speed);
    if let Err(e) = live.animal.set_gait_override(override_gait) {
        return set_error(e);
    }
    let clamped = steps.min(240);
    let terrain_kind = live.terrain_kind;
    for _ in 0..clamped {
        live.animal
            .step(Seconds(dt), |x, _| ground_fn(terrain_kind, x));
        live.history.push(sample_row(&live.animal));
    }
    if live.history.len() > 180 {
        let excess = live.history.len() - 180;
        live.history.drain(0..excess);
    }
    pack_animal(&live.animal, terrain_kind, &live.history)
}

/// Evaluates Walk, Trot, Pace and Gallop side by side on a horse preset for
/// Hildebrand footfall diagrams, packing all four panels into `OUT_BUF`.
///
/// Format: `[count (4), (gait_id, speed, froude, duty_factor, freq_hz, p0, p1, p2, p3, n_samples, (t_rel, c0, c1, c2, c3)... ) × 4]`.
#[no_mangle]
pub unsafe extern "C" fn locomotion_diagrams_eval(dt: f64, seed: u64) -> i32 {
    if !dt.is_finite() || dt <= 0.0 {
        return set_error(LocomotionError::NonPositiveStep(dt));
    }
    let specs: [(Gait, f64); 4] = [
        (Gait::Walk, 1.65),
        (Gait::Trot, 3.80),
        (Gait::Pace, 3.80),
        (Gait::Gallop, 8.80),
    ];
    let warmup_steps = ((1.5 / dt).round().max(1.0) as usize).min(2000);
    let sample_steps = ((2.0 / dt).round().max(1.0) as usize).min(2000);
    let mut out = Vec::with_capacity(1 + 4 * (10 + 5 * 140));
    out.push(specs.len() as f64);

    for (idx, &(gait, speed)) in specs.iter().enumerate() {
        let mut horse = match Animal::new(BodyPlan::horse(), seed + idx as u64) {
            Ok(a) => a,
            Err(e) => return set_error(e),
        };
        horse.set_target_speed(speed);
        if let Err(e) = horse.set_gait_override(Some(gait)) {
            return set_error(e);
        }
        for _ in 0..warmup_steps {
            horse.step(Seconds(dt), |_, _| 0.0);
        }
        let t0 = horse.state_snapshot_ref().time;
        let mut samples = Vec::with_capacity(sample_steps);
        for _ in 0..sample_steps {
            horse.step(Seconds(dt), |_, _| 0.0);
            let st = horse.state_snapshot_ref();
            let fc = horse.foot_contacts();
            samples.push([
                st.time - t0,
                if fc[0].in_contact { 1.0 } else { 0.0 },
                if fc[1].in_contact { 1.0 } else { 0.0 },
                if fc[2].in_contact { 1.0 } else { 0.0 },
                if fc[3].in_contact { 1.0 } else { 0.0 },
            ]);
        }
        let st = horse.state_snapshot_ref();
        let cpg = horse.cpg();
        out.push(encode_gait(st.gait));
        out.push(st.speed);
        out.push(st.froude_number);
        out.push(st.duty_factor);
        out.push(st.stride_frequency_hz);
        out.push(cpg.phase_offset(2, 0));
        out.push(cpg.phase_offset(2, 1));
        out.push(0.0);
        out.push(cpg.phase_offset(2, 3));
        let keep = samples.len().min(140);
        out.push(keep as f64);
        let last = samples.len().saturating_sub(1);
        for k in 0..keep {
            let si = if keep > 1 { (k * last) / (keep - 1) } else { 0 };
            out.extend_from_slice(&samples[si]);
        }
    }
    write_out_buf(out)
}

/// Runs determinism scenario `scenario` with `seed` for `steps` fixed steps
/// and returns its FNV-1a 64-bit state fingerprint.
#[no_mangle]
pub extern "C" fn locomotion_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    determinism::probe(scenario, seed, steps)
}

/// Runs determinism scenario `scenario` with `seed` for `steps` steps, then
/// verifies snapshot/restore replay over `k` additional steps (returning `0`
/// on mismatch).
#[no_mangle]
pub extern "C" fn locomotion_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    determinism::replay(scenario, seed, steps, k)
}

/// Returns the FNV-1a 64-bit fingerprint of the active live animal (or the
/// latest output buffer when no live animal is active), or `0` when empty.
#[no_mangle]
pub extern "C" fn locomotion_fingerprint() -> u64 {
    unsafe {
        if let Some(live) = LIVE_ANIMAL.as_ref() {
            return determinism::fingerprint_animal(&live.animal);
        }
        if OUT_BUF.is_empty() {
            return 0;
        }
        let mut fp = simbiguity_core::Fingerprint::new();
        fp.usize(OUT_BUF.len()).f64s(&OUT_BUF);
        fp.finish()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Serialises unit tests that share the single-threaded WASM `OUT_BUF`,
    /// `LAST_ERROR`, and `LIVE_*` statics when `cargo test` runs them in
    /// parallel on native.
    pub(crate) static ABI_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn read_out() -> Vec<f64> {
        unsafe {
            let len = locomotion_out_len();
            if len == 0 {
                return Vec::new();
            }
            core::slice::from_raw_parts(locomotion_out_ptr(), len).to_vec()
        }
    }

    /// The locomotion WASM bridge reports ABI version 1, evaluates terrain heights,
    /// and simulates horse, human, and dog snapshots deterministically.
    #[test]
    fn wasm_bridge_eval_and_ground_height() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(locomotion_abi_version(), 1);
        assert_eq!(locomotion_ground_height(0, 3.5), 0.0);
        assert!(locomotion_ground_height(1, 1.0).abs() > 0.01);
        assert_eq!(locomotion_ground_height(1, f64::NAN), 0.0);

        unsafe {
            // Horse trotting at 3.8 m/s
            let len = locomotion_eval(2, 3.8, -1, 0, 2.5, 1.0 / 60.0, 42);
            assert!(len > 60);
            let out = read_out();
            assert_eq!(out[17] as usize, 4); // 4 legs
            assert_eq!(out[10] as usize, 2); // Trot

            // Human running at 3.5 m/s
            let hlen = locomotion_eval(0, 3.5, -1, 0, 2.5, 1.0 / 60.0, 42);
            assert!(hlen > 40);
            let hout = read_out();
            assert_eq!(hout[17] as usize, 2); // 2 legs
            assert_eq!(hout[10] as usize, 1); // Run
            assert!(hout[11] < 0.5); // duty factor < 0.5
        }
    }

    /// Live-stepping initializes, advances cleanly, and diagram eval packs all four gaits.
    #[test]
    fn wasm_bridge_live_and_diagrams() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let n0 = locomotion_live_init(1, 2.2, -1, 1, 7);
            assert!(n0 > 60);
            let snap0 = read_out();
            let t0 = snap0[0];

            let n1 = locomotion_live_step(2.6, -1, 15, 1.0 / 60.0);
            assert!(n1 > 60);
            let snap1 = read_out();
            assert!(snap1[0] > t0);
            assert!(snap1[1] > snap0[1]);

            let dlen = locomotion_diagrams_eval(1.0 / 60.0, 42);
            assert!(dlen > 100);
            let dout = read_out();
            assert_eq!(dout[0] as usize, 4);
        }
    }

    /// Invalid species, gait override, or step parameters return -1 and populate last_error.
    #[test]
    fn wasm_bridge_reports_errors() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            assert_eq!(locomotion_eval(99, 2.0, -1, 0, 1.0, 0.016, 1), -1);
            assert!(locomotion_last_error_len() > 0);
            let err = core::str::from_utf8(core::slice::from_raw_parts(
                locomotion_last_error_ptr(),
                locomotion_last_error_len(),
            ))
            .expect("utf8 error");
            assert!(err.contains("species"));

            // Incompatible gait override: gallop on a human biped
            assert_eq!(locomotion_eval(0, 3.0, 5, 0, 1.0, 0.016, 1), -1);
            assert!(locomotion_last_error_len() > 0);

            // Non-positive dt
            assert_eq!(locomotion_diagrams_eval(0.0, 1), -1);
            assert!(locomotion_last_error_len() > 0);
        }
    }

    /// Swimmer and flyer WASM bridge exports evaluate trout/eel/tuna and pigeon/gull/hummingbird
    /// deterministically, step live slots, and report errors on invalid inputs.
    #[test]
    fn wasm_bridge_swimmers_and_flyers() {
        let _guard = ABI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            // Trout cruising eval: St in [0.2, 0.4]
            let slen = locomotion_swim_eval(0, -1.0, -1.0, 4.0, 1.0 / 60.0, 42);
            assert!(slen > 80);
            let sout = read_out();
            assert!(sout[3] > 0.4); // speed
            assert!(sout[6] >= 0.2 && sout[6] <= 0.4); // strouhal
            assert_eq!(sout[14] as usize, 21); // MIDLINE_POINTS

            // Live swimmer slots 0 & 1
            let l0 = locomotion_swim_live_init(0, 1, 3.0, 0.08, 7);
            assert!(l0 > 80);
            let s0 = read_out();
            let l1 = locomotion_swim_live_step(0, 3.2, 0.08, 12, 1.0 / 60.0);
            assert!(l1 > 80);
            let s1 = read_out();
            assert!(s1[0] > s0[0]);

            // Pigeon scripted takeoff -> cruise -> stall sequence
            let flen = locomotion_fly_eval(0, 2, 13.5, 1.0, 6.0, 1.0 / 60.0, 42);
            assert!(flen > 40);
            let fout = read_out();
            assert!((fout[7] - 8.44).abs() <= 0.01); // V_min
            assert_eq!(fout[19] as usize, 1); // stalled at end of sequence

            // Hummingbird hover & live fly stepping
            let hlen = locomotion_fly_live_init(2, 0, 0.0, 1.0, 9);
            assert!(hlen > 30);
            let h0 = read_out();
            assert_eq!(h0[18] as usize, 2); // Hover regime
            let hstep = locomotion_fly_live_step(0.0, 1.0, 10, 1.0 / 60.0);
            assert!(hstep > 30);
            let h1 = read_out();
            assert!(h1[0] > h0[0]);

            // Invalid swimmer/flyer codes and slots report errors
            assert_eq!(locomotion_swim_eval(99, 4.0, 0.06, 1.0, 0.016, 1), -1);
            assert_eq!(locomotion_swim_live_init(2, 0, 4.0, 0.06, 1), -1);
            assert_eq!(locomotion_swim_live_step(0, 4.0, 0.06, 1, 0.0), -1);
            assert_eq!(locomotion_fly_eval(99, 0, 10.0, 1.0, 1.0, 0.016, 1), -1);
            assert_eq!(locomotion_fly_live_init(99, 0, 10.0, 1.0, 1), -1);
            assert_eq!(locomotion_fly_live_step(10.0, 1.0, 1, 0.0), -1);
        }
    }

    /// The locomotion WASM binary size budgets stay within 250,000 B (scalar) and 250,000 B (SIMD)
    /// and any built artifacts fit under them.
    #[test]
    fn wasm_size_locomotion() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let per_bundle = root.join("site/pkg-budget/simbiguity_locomotion_wasm.txt");
        let budget_text = if per_bundle.is_file() {
            std::fs::read_to_string(&per_bundle).expect("read simbiguity_locomotion_wasm.txt")
        } else {
            std::fs::read_to_string(root.join("site/pkg-budget.txt")).expect("read pkg-budget.txt")
        };
        let find_budget = |artifact: &str| -> u64 {
            budget_text
                .lines()
                .map(str::trim)
                .find_map(|line| {
                    if line.is_empty() || line.starts_with('#') {
                        return None;
                    }
                    let mut parts = line.split_whitespace();
                    let name = parts.next()?;
                    let bytes = parts.next()?;
                    (name == artifact).then(|| bytes.parse::<u64>().expect("numeric budget"))
                })
                .unwrap_or_else(|| panic!("missing budget entry for {artifact}"))
        };

        let scalar_budget = find_budget("simbiguity_locomotion_wasm.wasm");
        let simd_budget = find_budget("simbiguity_locomotion_wasm.simd.wasm");
        assert!(
            scalar_budget <= 250_000,
            "scalar budget {scalar_budget} > 250000"
        );
        assert!(simd_budget <= 250_000, "simd budget {simd_budget} > 250000");

        for (artifact, budget) in [
            ("simbiguity_locomotion_wasm.wasm", scalar_budget),
            ("simbiguity_locomotion_wasm.simd.wasm", simd_budget),
        ] {
            let p = root.join("site/pkg").join(artifact);
            if p.exists() {
                let sz = std::fs::metadata(&p).expect("stat wasm").len();
                assert!(
                    sz <= budget,
                    "{artifact} size {sz} B exceeds budget {budget} B"
                );
            }
        }
    }

    /// Galloping horse on bumpy ground with dust puffs and 30,000 grass blades steps and
    /// encodes 2560x1440 frames within the 8.0 ms p99 realtime frame budget.
    #[test]
    #[ignore = "realtime_budget"]
    fn gaits_paddock_frame_pacing() {
        const FRAMES: usize = 60;
        const BUDGET_MS: f64 = 8.0;
        let mut view = PaddockView::with_options(Species::Horse, 1, 42, true, BENCH_GRASS_BLADES)
            .expect("benchmark horse view");
        view.set_speed(8.8).expect("gallop speed");
        view.advance(2.5);
        let _ = view.encode(2560, 1440);

        let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |_| {
            view.advance(1.0 / 60.0);
            let words = view.encode(2560, 1440);
            std::hint::black_box(words);
        });
        std::println!("{}", stats.summary("gaits_paddock_frame_pacing"));
        stats
            .check_budget(BUDGET_MS, true, "gaits_paddock_frame_pacing")
            .unwrap_or_else(|e| panic!("{e}"));
    }

    /// Per-stage timing breakdown (p50/p99/max) for a galloping horse paddock frame
    /// with 30,000 grass blades at 2560x1440 across `step_fixed`, `terrain_and_breeze`,
    /// `pose`, and `encode`, asserting every individual stage stays within 4.0 ms p99.
    #[test]
    #[ignore = "realtime_budget"]
    fn gaits_paddock_stage_timings() {
        const FRAMES: usize = 60;
        const STAGE_BUDGET_MS: f64 = 4.0;
        let mut view = PaddockView::with_options(Species::Horse, 1, 42, true, BENCH_GRASS_BLADES)
            .expect("stage timing horse view");
        view.set_speed(8.8).expect("gallop speed");
        view.advance(2.5);
        let _ = view.encode(2560, 1440);

        let mut step_ms = Vec::with_capacity(FRAMES);
        let mut terrain_ms = Vec::with_capacity(FRAMES);
        let mut pose_ms = Vec::with_capacity(FRAMES);
        let mut encode_ms = Vec::with_capacity(FRAMES);
        for _ in 0..FRAMES {
            let t0 = std::time::Instant::now();
            view.advance_substeps_only(1.0 / 60.0);
            step_ms.push(t0.elapsed().as_secs_f64() * 1_000.0);

            let t1 = std::time::Instant::now();
            view.sync_terrain_and_breeze();
            terrain_ms.push(t1.elapsed().as_secs_f64() * 1_000.0);

            let t2 = std::time::Instant::now();
            view.pose();
            pose_ms.push(t2.elapsed().as_secs_f64() * 1_000.0);

            let t3 = std::time::Instant::now();
            let words = view.encode(2560, 1440);
            encode_ms.push(t3.elapsed().as_secs_f64() * 1_000.0);
            std::hint::black_box(words);
            assert!(words > 0);
        }

        for (label, samples) in [
            ("step_fixed", step_ms),
            ("terrain_and_breeze", terrain_ms),
            ("pose", pose_ms),
            ("encode", encode_ms),
        ] {
            let stats = simbiguity_core::timing::FramePacingStats::from_samples_ms(samples);
            let name = format!("gaits_stage.{label}");
            std::println!("{}", stats.summary(&name));
            stats
                .check_budget(STAGE_BUDGET_MS, true, &name)
                .unwrap_or_else(|e| panic!("{e}"));
        }
    }

    fn read_bench_budget_ratio(key: &str) -> f64 {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let text = std::fs::read_to_string(root.join("site/bench-budget.txt"))
            .expect("read site/bench-budget.txt");
        text.lines()
            .map(str::trim)
            .find_map(|line| {
                if line.is_empty() || line.starts_with('#') {
                    return None;
                }
                let mut parts = line.split_whitespace();
                if parts.next()? != "max_ratio" {
                    return None;
                }
                if parts.next()? != key {
                    return None;
                }
                parts.next()?.parse::<f64>().ok()
            })
            .unwrap_or_else(|| panic!("missing `max_ratio {key}` in site/bench-budget.txt"))
    }

    fn read_recorded_gaits_browser_ratio(variant: &str) -> Option<f64> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let text = std::fs::read_to_string(root.join("site/status/bench.json")).ok()?;
        let marker = format!("\"slug\": \"gaits\",\n    \"variant\": \"{variant}\"");
        let start = text.find(&marker)?;
        let rest = &text[start..];
        let ratio_key = "\"ratio\": ";
        let ratio_pos = rest.find(ratio_key)?;
        let after = &rest[ratio_pos + ratio_key.len()..];
        let end = after
            .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
            .unwrap_or(after.len());
        after[..end].parse::<f64>().ok()
    }

    /// Verifies `site/bench-budget.txt` pins `max_ratio gaits` to <= 8.0 and any
    /// recorded scalar browser-bench measurement in `site/status/bench.json` stays <= 8.0.
    #[test]
    fn gaits_browser_ratio() {
        const CEILING: f64 = 8.0;
        let budget = read_bench_budget_ratio("gaits");
        assert!(
            budget <= CEILING,
            "site/bench-budget.txt max_ratio gaits {budget} > {CEILING}"
        );
        if let Some(measured) = read_recorded_gaits_browser_ratio("scalar") {
            assert!(
                measured <= CEILING,
                "recorded scalar gaits browser ratio {measured} > {CEILING}"
            );
        }
    }

    /// Verifies `site/bench-budget.txt` pins `max_ratio gaits_simd` to <= 6.0 and any
    /// recorded SIMD browser-bench measurement in `site/status/bench.json` stays <= 6.0.
    #[test]
    fn gaits_simd_browser_ratio() {
        const CEILING: f64 = 6.0;
        let budget = read_bench_budget_ratio("gaits_simd");
        assert!(
            budget <= CEILING,
            "site/bench-budget.txt max_ratio gaits_simd {budget} > {CEILING}"
        );
        if let Some(measured) = read_recorded_gaits_browser_ratio("simd") {
            assert!(
                measured <= CEILING,
                "recorded SIMD gaits browser ratio {measured} > {CEILING}"
            );
        }
    }

    /// 600 frames of galloping horse on bumpy ground with 30,000 grass blades produce
    /// a bit-identical encoded command-word stream matching the unmodified baseline
    /// (0 differing frame hashes over 600 frames, across multiple terrain re-centres).
    #[test]
    fn gaits_paddock_deterministic() {
        const FRAMES: usize = 600;
        // Recorded on cb8637691+ (including the 54-word `Look::realistic()` GPU
        // luminance-reduction pass per frame: +32,400 words over 600 frames) for Horse,
        // terrain_kind=1, seed=42, 30,000 grass blades, gallop speed 8.8 m/s,
        // 600 frames of 1/60 s + 2560x1440 encode.
        const HEAD_BASELINE_DIGEST: u64 = 0xcbc9_8fb7_c07b_1f82;
        const HEAD_BASELINE_WORDS: u64 = 88_176_219;

        let run = || -> (u64, u64, u32, Vec<u64>) {
            let mut view =
                PaddockView::with_options(Species::Horse, 1, 42, true, BENCH_GRASS_BLADES)
                    .expect("deterministic horse view");
            view.set_speed(8.8).expect("gallop speed");
            let mut combined: u64 = 0xcbf2_9ce4_8422_2325;
            let mut total_words: u64 = 0;
            let mut frame_hashes = Vec::with_capacity(FRAMES);
            for _ in 0..FRAMES {
                view.advance(1.0 / 60.0);
                let len = view.encode(2560, 1440);
                assert!(len > 0);
                let words = unsafe { core::slice::from_raw_parts(view.commands_ptr(), len) };
                let mut frame_h: u64 = 0xcbf2_9ce4_8422_2325;
                for b in (len as u64).to_le_bytes() {
                    frame_h ^= u64::from(b);
                    frame_h = frame_h.wrapping_mul(0x0000_0100_0000_01b3);
                }
                for &w in words {
                    for b in w.to_le_bytes() {
                        frame_h ^= u64::from(b);
                        frame_h = frame_h.wrapping_mul(0x0000_0100_0000_01b3);
                    }
                }
                frame_hashes.push(frame_h);
                for b in frame_h.to_le_bytes() {
                    combined ^= u64::from(b);
                    combined = combined.wrapping_mul(0x0000_0100_0000_01b3);
                }
                total_words += len as u64;
            }
            (combined, total_words, view.mesh_version(), frame_hashes)
        };

        let (digest_a, words_a, mesh_ver, hashes_a) = run();
        assert!(
            mesh_ver > 1,
            "expected terrain strip re-centres during 600-frame gallop, got mesh_version={mesh_ver}"
        );
        assert_eq!(
            words_a, HEAD_BASELINE_WORDS,
            "encoded word count drifted from baseline"
        );
        assert_eq!(
            digest_a, HEAD_BASELINE_DIGEST,
            "600-frame command-word digest 0x{digest_a:016x} != baseline 0x{HEAD_BASELINE_DIGEST:016x}"
        );

        let (digest_b, _, _, hashes_b) = run();
        let differing = hashes_a
            .iter()
            .zip(hashes_b.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(differing, 0, "{differing} frame hashes differed on replay");
        assert_eq!(digest_a, digest_b);
    }
}
