//! Unit tests for the test-only preset spin-up cache, extracted spin-up
//! helpers, and alpine lighting/camera framing in `simbiguity-glaciers-wasm`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, OnceLock};

use simbiguity_glaciers::Glacier;
use simbiguity_render::{encode_frame, CommandBuffer, FrameBuf, Look, Scene, SceneMirror};

use crate::lighting::{apply_alpine_lighting, preset_camera};
use crate::presets::{
    get_or_try_init_slot, preset_glacier_params, preset_spin_up_count, record_terminus,
    scene_kind_index, seed_thickness_above_ela, TerminusRecord, CELL_SIZE_M, GRID_N,
};
use crate::{GlacierView, SceneKind};

/// Serializes `view`'s first frame through the wire mirror and returns the
/// encoded command-buffer words for byte-exact comparison.
fn encode_first_frame_commands(view: &mut GlacierView) -> Vec<u32> {
    view.write_wire().expect("write wire");
    let mut mirror = SceneMirror::new();
    mirror.apply(view.wire_bytes()).expect("apply wire");
    let mut buf = FrameBuf::new();
    let mut out = CommandBuffer::new();
    encode_frame(
        mirror.scene(),
        mirror.camera(),
        640,
        480,
        &mut buf,
        &mut out,
    );
    out.words().to_vec()
}

/// Counts word-level differences (including length differences) between two
/// encoded command-buffer word slices.
fn command_word_diff(a: &[u32], b: &[u32]) -> usize {
    a.iter().zip(b.iter()).filter(|(x, y)| x != y).count() + a.len().abs_diff(b.len())
}

/// Building each preset twice through `GlacierView::new` encodes byte-identical
/// first-frame command buffers while spinning up each preset at most once per
/// test process.
#[test]
fn preset_cache_encodes_identical_first_frame_commands() {
    for kind in [SceneKind::Grow, SceneKind::Retreat, SceneKind::Carve] {
        let mut first = GlacierView::new(kind).expect("first view builds");
        let mut second = GlacierView::new(kind).expect("second view builds");
        assert_eq!(
            first.fingerprint(),
            second.fingerprint(),
            "{kind:?} fingerprints must match across repeated constructions"
        );
        let cmd_a = encode_first_frame_commands(&mut first);
        let cmd_b = encode_first_frame_commands(&mut second);
        assert_eq!(
            command_word_diff(&cmd_a, &cmd_b),
            0,
            "{kind:?} first-frame commands must be identical across repeated builds"
        );
        assert_eq!(
            preset_spin_up_count(kind),
            1,
            "{kind:?} should spin up exactly once per test process"
        );
    }
}

/// Mutating one view's glacier (`step_years`) must not affect a freshly built
/// view of the same kind, proving the preset cache hands out independent clones
/// with zero command-byte drift.
#[test]
fn preset_cache_returns_independent_clones() {
    for kind in [SceneKind::Grow, SceneKind::Retreat, SceneKind::Carve] {
        let mut baseline = GlacierView::new(kind).expect("baseline view builds");
        let baseline_fp = baseline.fingerprint();
        let baseline_cmds = encode_first_frame_commands(&mut baseline);

        // Mutate the first view's glacier directly via `step_years`.
        baseline.glacier.step_years(5.0);
        let mutated_fp = baseline.fingerprint();
        assert_ne!(
            mutated_fp, baseline_fp,
            "{kind:?} stepping a view's glacier should mutate its state"
        );

        let mut fresh = GlacierView::new(kind).expect("fresh view builds after mutation");
        assert_eq!(
            fresh.fingerprint(),
            baseline_fp,
            "{kind:?} fresh view fingerprint must match unmutated baseline"
        );
        let fresh_cmds = encode_first_frame_commands(&mut fresh);
        let byte_diff = command_word_diff(&baseline_cmds, &fresh_cmds) * 4;
        assert_eq!(
            byte_diff, 0,
            "{kind:?} fresh view must have 0 byte diff after stepping another view"
        );
    }
}

/// `get_or_try_init_slot` caches successful builds as independent clones,
/// never caches `Err`, recovers from a poisoned mutex, and runs the builder
/// strictly once under concurrent thread contention.
#[test]
fn slot_cache_handles_errors_clones_poison_and_concurrency() {
    // 1. Errors are not cached; subsequent success populates the slot and returns clones.
    let cell: OnceLock<Vec<u32>> = OnceLock::new();
    let lock = Mutex::new(());
    let calls = AtomicUsize::new(0);

    let err = get_or_try_init_slot(&cell, &lock, || -> Result<Vec<u32>, &'static str> {
        calls.fetch_add(1, Ordering::SeqCst);
        Err("transient failure")
    });
    assert_eq!(err, Err("transient failure"));
    assert!(cell.get().is_none(), "failed init must leave slot empty");

    let mut v1 = get_or_try_init_slot(&cell, &lock, || -> Result<Vec<u32>, &'static str> {
        calls.fetch_add(1, Ordering::SeqCst);
        Ok(vec![1, 2, 3])
    })
    .expect("retry succeeds");
    v1.push(99);

    let v2 = get_or_try_init_slot(&cell, &lock, || -> Result<Vec<u32>, &'static str> {
        calls.fetch_add(1, Ordering::SeqCst);
        Ok(vec![9, 9, 9])
    })
    .expect("cached hit succeeds");
    assert_eq!(
        v2,
        vec![1, 2, 3],
        "mutating one clone must not affect cache"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    // 2. Poisoned mutex recovery still leaves the slot usable.
    let poisoned_cell: OnceLock<u32> = OnceLock::new();
    let poisoned_lock = Arc::new(Mutex::new(()));
    let lock_clone = Arc::clone(&poisoned_lock);
    let _ = std::thread::spawn(move || {
        let _g = lock_clone.lock().expect("lock acquired");
        panic!("intentional panic to poison init lock");
    })
    .join();
    assert!(poisoned_lock.is_poisoned());
    let val = get_or_try_init_slot(&poisoned_cell, &poisoned_lock, || -> Result<u32, ()> {
        Ok(42)
    })
    .expect("recovers from poisoned mutex");
    assert_eq!(val, 42);

    // 3. Concurrent threads racing on an empty slot run the builder exactly once.
    let shared_cell = Arc::new(OnceLock::<Vec<usize>>::new());
    let shared_lock = Arc::new(Mutex::new(()));
    let build_count = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(4));
    let mut handles = Vec::new();
    for _ in 0..4 {
        let c = Arc::clone(&shared_cell);
        let l = Arc::clone(&shared_lock);
        let cnt = Arc::clone(&build_count);
        let b = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            b.wait();
            get_or_try_init_slot(&c, &l, || -> Result<Vec<usize>, ()> {
                cnt.fetch_add(1, Ordering::SeqCst);
                Ok(vec![7, 11, 13])
            })
            .expect("concurrent init succeeds")
        }));
    }
    for h in handles {
        assert_eq!(h.join().expect("thread joins"), vec![7, 11, 13]);
    }
    assert_eq!(build_count.load(Ordering::SeqCst), 1);
}

/// Extracted preset spin-up helpers (`scene_kind_index`,
/// `preset_glacier_params`, `seed_thickness_above_ela`, `record_terminus`)
/// preserve preset indices, sliding parameters, clamping bounds, and terminus
/// snapshot behavior across typical and edge inputs.
#[test]
fn preset_spin_up_helpers_invariants() {
    assert_eq!(scene_kind_index(SceneKind::Grow), 0);
    assert_eq!(scene_kind_index(SceneKind::Retreat), 1);
    assert_eq!(scene_kind_index(SceneKind::Carve), 2);

    let grow_p = preset_glacier_params(SceneKind::Grow);
    let retreat_p = preset_glacier_params(SceneKind::Retreat);
    let carve_p = preset_glacier_params(SceneKind::Carve);
    assert!(carve_p.sliding.sliding_coeff > grow_p.sliding.sliding_coeff);
    assert_eq!(
        grow_p.sliding.sliding_coeff,
        retreat_p.sliding.sliding_coeff
    );
    assert!((grow_p.balance.ela_m - SceneKind::Grow.default_ela()).abs() < 1e-12);

    // Below-ELA cells clamp to 0, above-ELA cells scale linearly, and high peaks cap at max_h.
    let seeded = seed_thickness_above_ela(&[2000.0, 2800.0, 2900.0, 4500.0], 2800.0, 0.15, 50.0);
    assert_eq!(seeded.len(), 4);
    assert_eq!(seeded[0], 0.0);
    assert_eq!(seeded[1], 0.0);
    assert!((seeded[2] - 15.0).abs() < 1e-12);
    assert_eq!(seeded[3], 50.0);
    assert!(seed_thickness_above_ela(&[], 2800.0, 0.15, 50.0).is_empty());

    // Ice-free glacier records no terminus; glacier with thick ice appends a TerminusRecord.
    let flat_bed = vec![2500.0; GRID_N * GRID_N];
    let mut g = Glacier::with_params(GRID_N, GRID_N, &flat_bed, CELL_SIZE_M, grow_p)
        .expect("flat glacier builds");
    let mut history: Vec<TerminusRecord> = Vec::new();
    record_terminus(&mut history, &g, 10.0);
    assert!(history.is_empty(), "ice-free glacier has no terminus");

    let mut thick = vec![0.0; GRID_N * GRID_N];
    thick[GRID_N * (GRID_N / 2) + 4] = 40.0;
    g.set_thickness(&thick).expect("set thickness");
    record_terminus(&mut history, &g, 25.0);
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].year, 25.0);
    assert!((history[0].ela_m - g.effective_ela()).abs() < 1e-12);
}

/// Extracted `lighting` helpers (`preset_camera`, `apply_alpine_lighting`)
/// configure finite, distinct framing cameras per preset and attach an outdoor
/// atmosphere plus sky-bounce sun light.
#[test]
fn lighting_and_camera_helpers_configure_scene() {
    let cam_grow = preset_camera(SceneKind::Grow);
    let cam_retreat = preset_camera(SceneKind::Retreat);
    let cam_carve = preset_camera(SceneKind::Carve);
    for cam in [cam_grow, cam_retreat, cam_carve] {
        assert!(cam.distance > 15.0 && cam.distance.is_finite());
        assert!(cam.yaw.is_finite() && cam.pitch.is_finite());
    }
    assert_ne!(cam_grow.yaw, cam_carve.yaw);
    assert_ne!(cam_grow.distance, cam_retreat.distance);

    let mut scene = Scene::new();
    Look::realistic().apply_to_scene(&mut scene);
    apply_alpine_lighting(&mut scene);
    assert!(scene.atmosphere.is_some());
    assert!(
        scene.lights.len() >= 2,
        "expected primary sun plus cool sky-bounce light"
    );
}
