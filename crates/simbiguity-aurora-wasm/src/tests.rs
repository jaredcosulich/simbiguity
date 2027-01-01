//! Unit tests for `simbiguity-aurora-wasm`: C-ABI lifecycle, error handling,
//! all four showcase presets, spectral primaries, fjord heightfield, and
//! deterministic fingerprinting.

use std::slice;

use simbiguity_math::Vec3;

use crate::fjord::fjord_height;
use crate::presets::PresetKind;
use crate::spectral::{linear_to_srgb_u8, wavelength_to_linear_srgb, SpectralPrimaries};
use crate::{
    aurora_abi_version, aurora_commands_ptr, aurora_encode, aurora_fingerprint, aurora_free,
    aurora_last_error_len, aurora_last_error_ptr, aurora_mesh_count, aurora_mesh_indices_len,
    aurora_mesh_indices_ptr, aurora_mesh_surface_len, aurora_mesh_surface_ptr, aurora_mesh_version,
    aurora_mesh_version_at, aurora_mesh_vertices_len, aurora_mesh_vertices_ptr, aurora_new,
    aurora_orbit, aurora_readouts, aurora_set_camera, aurora_set_params, aurora_step,
    aurora_text_ptr, aurora_texture_count, aurora_texture_height, aurora_texture_pixels_len,
    aurora_texture_pixels_ptr, aurora_texture_srgb, aurora_texture_version, aurora_texture_width,
    aurora_trigger_substorm, aurora_zoom, AuroraView, ABI_VERSION,
};

fn last_error_string() -> std::string::String {
    let ptr = aurora_last_error_ptr();
    let len = aurora_last_error_len();
    if ptr.is_null() || len == 0 {
        return std::string::String::new();
    }
    // SAFETY: `aurora_last_error_ptr/len` point into the thread-local UTF-8 error buffer.
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    std::string::String::from_utf8_lossy(bytes).into_owned()
}

/// C-ABI rejects invalid preset codes and null handles cleanly, reporting UTF-8
/// error messages without panicking.
#[test]
fn abi_rejects_invalid_preset_and_null_handles() {
    assert_eq!(aurora_abi_version(), ABI_VERSION);
    assert_eq!(aurora_new(99), 0);
    assert!(last_error_string().contains("unknown aurora preset"));

    assert_eq!(aurora_step(0, 0.1), -1);
    assert!(last_error_string().contains("null"));
    assert_eq!(aurora_set_params(0, 3.0, 2.0), -1);
    assert_eq!(aurora_trigger_substorm(0, 1.0), -1);
    assert_eq!(aurora_orbit(0, 0.1, 0.1), -1);
    assert_eq!(aurora_zoom(0, 1.1), -1);
    assert_eq!(aurora_set_camera(0, 0.0, 0.1, 30.0), -1);
    assert_eq!(aurora_mesh_version(0), 0);
    assert_eq!(aurora_mesh_version_at(0, 0), 0);
    assert_eq!(aurora_texture_version(0, 0), 0);
    assert_eq!(aurora_fingerprint(0), 0);
    assert_eq!(aurora_mesh_count(0), -1);
    assert!(aurora_mesh_vertices_ptr(0, 0).is_null());
    assert_eq!(aurora_mesh_vertices_len(0, 0), 0);
    assert!(aurora_mesh_surface_ptr(0, 0).is_null());
    assert_eq!(aurora_mesh_surface_len(0, 0), 0);
    assert!(aurora_mesh_indices_ptr(0, 0).is_null());
    assert_eq!(aurora_mesh_indices_len(0, 0), 0);
    assert_eq!(aurora_texture_count(0), -1);
    assert_eq!(aurora_texture_width(0, 0), 0);
    assert_eq!(aurora_texture_height(0, 0), 0);
    assert_eq!(aurora_texture_srgb(0, 0), -1);
    assert!(aurora_texture_pixels_ptr(0, 0).is_null());
    assert_eq!(aurora_texture_pixels_len(0, 0), 0);
    assert_eq!(aurora_encode(0, 320, 240), -1);
    assert!(aurora_commands_ptr(0).is_null());
    assert_eq!(aurora_readouts(0), -1);
    assert!(aurora_text_ptr(0).is_null());
    aurora_free(0);
}

/// Every preset (`0..=3`) constructs meshes, textures, draw commands, JSON
/// readouts, supports stepping/controls/camera, and reproduces bit-exact fingerprints.
#[test]
fn all_presets_round_trip_through_c_abi() {
    for code in 0..=3u32 {
        let h1 = aurora_new(code);
        let h2 = aurora_new(code);
        assert_ne!(h1, 0);
        assert_ne!(h2, 0);
        assert_eq!(aurora_fingerprint(h1), aurora_fingerprint(h2));

        let mesh_count = aurora_mesh_count(h1);
        assert!(mesh_count >= 3, "preset {code} should have >= 3 meshes");
        for id in 0..(mesh_count as u32) {
            assert!(!aurora_mesh_vertices_ptr(h1, id).is_null());
            assert!(aurora_mesh_vertices_len(h1, id) > 0);
            assert!(!aurora_mesh_indices_ptr(h1, id).is_null());
            assert!(aurora_mesh_indices_len(h1, id) > 0);
            let _ = aurora_mesh_surface_ptr(h1, id);
            let _ = aurora_mesh_surface_len(h1, id);
        }

        let tex_count = aurora_texture_count(h1);
        assert!(tex_count >= 1, "preset {code} should have >= 1 texture");
        for id in 0..(tex_count as u32) {
            assert!(aurora_texture_width(h1, id) > 0);
            assert!(aurora_texture_height(h1, id) > 0);
            assert!(aurora_texture_srgb(h1, id) >= 0);
            assert!(!aurora_texture_pixels_ptr(h1, id).is_null());
            assert!(aurora_texture_pixels_len(h1, id) > 0);
        }

        let v0 = aurora_mesh_version(h1);
        assert_eq!(aurora_step(h1, 0.2), 0);
        assert_eq!(aurora_step(h2, 0.2), 0);
        assert_eq!(aurora_fingerprint(h1), aurora_fingerprint(h2));
        assert!(aurora_mesh_version(h1) > v0);

        assert_eq!(aurora_set_params(h1, 6.5, 4.0), 0);
        assert_eq!(aurora_trigger_substorm(h1, 1.4), 0);
        assert_eq!(aurora_orbit(h1, 0.1, -0.05), 0);
        assert_eq!(aurora_zoom(h1, 0.9), 0);
        assert_eq!(aurora_set_camera(h1, 0.2, 0.15, 45.0), 0);

        let words = aurora_encode(h1, 640, 480);
        assert!(words > 0);
        assert!(!aurora_commands_ptr(h1).is_null());

        let rlen = aurora_readouts(h1);
        assert!(rlen > 0);
        let rptr = aurora_text_ptr(h1);
        assert!(!rptr.is_null());
        // SAFETY: `rptr` points into `AuroraView::text` of length `rlen`.
        let json = unsafe { std::str::from_utf8(slice::from_raw_parts(rptr, rlen as usize)) }
            .expect("valid utf8 json");
        assert!(json.contains("\"preset\":"));
        assert!(json.contains("\"profile\":"));

        aurora_free(h1);
        aurora_free(h2);
    }
}

/// Spectral CIE 1931 primaries map 557.7 nm to green-dominant, 630.0 nm to
/// red-dominant, 427.8 nm to blue/violet-dominant, and fjord height carves a
/// water channel below `y = 0` flanked by snowy ridges above `y = 10`.
#[test]
fn spectral_primaries_and_fjord_topography() {
    let prim = SpectralPrimaries::compute();
    assert!(prim.green_5577[1] > prim.green_5577[0]);
    assert!(prim.red_6300[0] > prim.red_6300[1] && prim.red_6300[0] > prim.red_6300[2]);
    assert!(prim.violet_4278[2] > prim.violet_4278[1]);

    let c557 = wavelength_to_linear_srgb(557.7);
    assert!(c557[1] >= 0.99);
    assert_eq!(linear_to_srgb_u8(0.0), 0);
    assert_eq!(linear_to_srgb_u8(1.0), 255);

    // Channel centre near foreground is underwater (< 0); flanking peaks rise well above water.
    assert!(fjord_height(0.0, 10.0) < 0.0);
    assert!(fjord_height(55.0, -20.0) > 8.0);
    assert!(fjord_height(-55.0, -20.0) > 8.0);

    // Non-positive step leaves AuroraView state untouched.
    let mut view = AuroraView::new(PresetKind::Quiet).expect("quiet view");
    let fp = view.fingerprint();
    view.step(0.0);
    view.step(f64::NAN);
    assert_eq!(view.fingerprint(), fp);
    assert!(view.camera.eye().distance(Vec3::ZERO) > 1.0);

    // PresetKind metadata helpers match expected parameters and fjord vs dipole flags.
    assert!(PresetKind::Quiet.is_fjord());
    assert!(PresetKind::Substorm.is_fjord());
    assert!(PresetKind::Sar.is_fjord());
    assert!(!PresetKind::Dipole.is_fjord());
    let (q_kp, q_e0, q_shear) = PresetKind::Quiet.default_params();
    let (s_kp, s_e0, s_shear) = PresetKind::Substorm.default_params();
    assert!(s_kp > q_kp && s_e0 > q_e0 && s_shear > q_shear);
    assert_eq!(PresetKind::Dipole.slug(), "dipole");
}

fn fnv_mix_bytes(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= u64::from(b);
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

fn hash_live_view_frame(view: &mut AuroraView) -> u64 {
    let words_len = view.encode(320, 240);
    // SAFETY: `commands_ptr` points to `words_len` valid `u32` words encoded above.
    let cmd_words = unsafe { slice::from_raw_parts(view.commands_ptr(), words_len) };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    fnv_mix_bytes(&mut h, &(words_len as u64).to_le_bytes());
    for &w in cmd_words {
        fnv_mix_bytes(&mut h, &w.to_le_bytes());
    }
    for mesh in &view.scene.meshes {
        fnv_mix_bytes(&mut h, &(mesh.vertices.len() as u64).to_le_bytes());
        for &v in &mesh.vertices {
            fnv_mix_bytes(&mut h, &v.to_bits().to_le_bytes());
        }
        fnv_mix_bytes(&mut h, &(mesh.surface.len() as u64).to_le_bytes());
        for &s in &mesh.surface {
            fnv_mix_bytes(&mut h, &s.to_bits().to_le_bytes());
        }
        fnv_mix_bytes(&mut h, &(mesh.indices.len() as u64).to_le_bytes());
        for &idx in &mesh.indices {
            fnv_mix_bytes(&mut h, &idx.to_le_bytes());
        }
    }
    for tex in &view.scene.textures {
        fnv_mix_bytes(&mut h, &tex.width.to_le_bytes());
        fnv_mix_bytes(&mut h, &tex.height.to_le_bytes());
        fnv_mix_bytes(&mut h, &[u8::from(tex.srgb)]);
        fnv_mix_bytes(&mut h, &tex.pixels);
    }
    // SAFETY: `text_ptr` points to `text_len` valid UTF-8 readout bytes.
    let text_bytes = unsafe { slice::from_raw_parts(view.text_ptr(), view.text_len()) };
    fnv_mix_bytes(&mut h, text_bytes);
    h
}

/// Plan acceptance (`aurora_live_frame_hash_unchanged_from_golden == 0`):
/// hashes encoded draw commands, every mesh buffer, every texture buffer, and
/// JSON readouts after 30 live steps (`dt = 0.16 s`) across all four presets
/// and pins the deterministic golden hash.
#[test]
fn aurora_live_frame_hash_unchanged_from_golden() {
    let mut combined: u64 = 0xcbf2_9ce4_8422_2325;
    for kind in [
        PresetKind::Quiet,
        PresetKind::Substorm,
        PresetKind::Sar,
        PresetKind::Dipole,
    ] {
        let mut view = AuroraView::new(kind).expect("aurora view");
        for _ in 0..30 {
            view.step(0.16);
        }
        let preset_hash = hash_live_view_frame(&mut view);
        fnv_mix_bytes(&mut combined, &preset_hash.to_le_bytes());
    }
    const GOLDEN: u64 = 0x986d_1589_a82d_1c4f;
    assert_eq!(
        combined ^ GOLDEN,
        0,
        "live frame hash drifted: got {combined:#018x}, expected {GOLDEN:#018x}"
    );
}

/// Per-resource dirty tracking bumps only the curtain meshes and curtain
/// texture on a fjord live step, bumps only the water texture on camera motion,
/// and bumps only trail meshes (or earth texture on `kp` change) in dipole mode.
#[test]
fn aurora_live_step_bumps_only_dirty_resources() {
    // 1. Fjord preset via C-ABI.
    let h = aurora_new(PresetKind::Quiet as u32);
    assert_ne!(h, 0);
    let m_count = aurora_mesh_count(h) as u32;
    let t_count = aurora_texture_count(h) as u32;
    assert!(m_count >= 5, "fjord has terrain, water, star, and curtains");
    assert_eq!(t_count, 4, "fjord has terrain, water, water_norm, curtain");
    assert_eq!(aurora_mesh_version_at(h, m_count), 0);
    assert_eq!(aurora_texture_version(h, t_count), 0);

    let mv0: std::vec::Vec<u32> = (0..m_count)
        .map(|id| aurora_mesh_version_at(h, id))
        .collect();
    let tv0: std::vec::Vec<u32> = (0..t_count)
        .map(|id| aurora_texture_version(h, id))
        .collect();
    let gv0 = aurora_mesh_version(h);

    // Warm live step: ONLY curtain meshes (id >= 3) and curtain texture (id == 3) bump.
    assert_eq!(aurora_step(h, 0.16), 0);
    assert!(aurora_mesh_version(h) > gv0);
    for id in 0..3 {
        assert_eq!(
            aurora_mesh_version_at(h, id),
            mv0[id as usize],
            "static fjord mesh {id} must not bump on live step"
        );
    }
    for id in 3..m_count {
        assert!(
            aurora_mesh_version_at(h, id) > mv0[id as usize],
            "curtain mesh {id} must bump on live step"
        );
    }
    for id in 0..3 {
        assert_eq!(
            aurora_texture_version(h, id),
            tv0[id as usize],
            "static/water texture {id} must not bump on fixed-eye live step"
        );
    }
    assert!(aurora_texture_version(h, 3) > tv0[3]);

    // No-op camera calls bump nothing; moving camera bumps ONLY water tex (id == 1).
    let gv1 = aurora_mesh_version(h);
    let tv1: std::vec::Vec<u32> = (0..t_count)
        .map(|id| aurora_texture_version(h, id))
        .collect();
    let mv1: std::vec::Vec<u32> = (0..m_count)
        .map(|id| aurora_mesh_version_at(h, id))
        .collect();
    assert_eq!(aurora_orbit(h, 0.0, 0.0), 0);
    assert_eq!(aurora_zoom(h, 1.0), 0);
    assert_eq!(aurora_mesh_version(h), gv1);

    assert_eq!(aurora_orbit(h, 0.15, -0.05), 0);
    assert!(aurora_mesh_version(h) > gv1);
    for id in 0..m_count {
        assert_eq!(aurora_mesh_version_at(h, id), mv1[id as usize]);
    }
    assert_eq!(aurora_texture_version(h, 0), tv1[0]);
    assert!(aurora_texture_version(h, 1) > tv1[1]);
    assert_eq!(aurora_texture_version(h, 2), tv1[2]);
    assert_eq!(aurora_texture_version(h, 3), tv1[3]);

    // Parameter change bumps water texture as well as curtains.
    let water_v = aurora_texture_version(h, 1);
    assert_eq!(aurora_set_params(h, 7.5, 9.0), 0);
    assert!(aurora_texture_version(h, 1) > water_v);

    // Substorm pulse invalidates water key and re-bakes water texture.
    let water_v2 = aurora_texture_version(h, 1);
    assert_eq!(aurora_trigger_substorm(h, 1.8), 0);
    assert!(aurora_texture_version(h, 1) > water_v2);
    aurora_free(h);

    // 2. Dipole preset: live step bumps ONLY trail meshes (ids 3, 4); earth tex
    // (id 0) bumps ONLY when kp changes.
    let dh = aurora_new(PresetKind::Dipole as u32);
    assert_ne!(dh, 0);
    let dm_count = aurora_mesh_count(dh) as u32;
    assert_eq!(dm_count, 6);
    assert_eq!(aurora_texture_count(dh), 1);

    let dmv0: std::vec::Vec<u32> = (0..dm_count)
        .map(|id| aurora_mesh_version_at(dh, id))
        .collect();
    let earth_v0 = aurora_texture_version(dh, 0);

    assert_eq!(aurora_step(dh, 0.16), 0);
    for id in [0u32, 1, 2, 5] {
        assert_eq!(aurora_mesh_version_at(dh, id), dmv0[id as usize]);
    }
    assert!(aurora_mesh_version_at(dh, 3) > dmv0[3]);
    assert!(aurora_mesh_version_at(dh, 4) > dmv0[4]);
    assert_eq!(aurora_texture_version(dh, 0), earth_v0);

    // Same kp leaves earth texture untouched; new kp re-bakes earth texture.
    let (dip_kp, _, _) = PresetKind::Dipole.default_params();
    assert_eq!(aurora_set_params(dh, dip_kp, 8.0), 0);
    assert_eq!(aurora_texture_version(dh, 0), earth_v0);

    assert_eq!(aurora_set_params(dh, 8.5, 8.0), 0);
    assert!(aurora_texture_version(dh, 0) > earth_v0);
    aurora_free(dh);
}

/// Plan acceptance (`aurora_live_step_cost <= 4 ms` via same-run ratio):
/// measures warm `AuroraView::step(0.16)` interleaved with `reference_work_loop`
/// and guards against regressions.
#[test]
#[ignore = "same_run_ratio"]
fn aurora_live_step_cost() {
    use simbiguity_core::timing::{
        check_ratio_budget, measure_interleaved_ratio, reference_work_loop,
    };

    const ROUNDS: usize = 7;
    const STEPS_PER_ROUND: usize = 10;
    const REF_ITERS: u32 = 3_000_000;
    const MAX_RATIO: f64 = 3.0;
    const TARGET_STEP_MS: f64 = 4.0;

    let mut view = AuroraView::new(PresetKind::Quiet).expect("quiet view");
    for _ in 0..5 {
        view.step(0.16);
    }

    let measurement = measure_interleaved_ratio(
        ROUNDS,
        || {
            for _ in 0..STEPS_PER_ROUND {
                view.step(0.16);
            }
        },
        || {
            std::hint::black_box(reference_work_loop(REF_ITERS));
        },
    );

    let per_step_ms = measurement.median_subject_ms / (STEPS_PER_ROUND as f64);
    std::eprintln!(
        "aurora_live_step_cost: median_ratio={:.4}x per_step={:.4}ms (target <= {:.1}ms) (subject={:.3}ms ref={:.3}ms)",
        measurement.median_ratio,
        per_step_ms,
        TARGET_STEP_MS,
        measurement.median_subject_ms,
        measurement.median_reference_ms,
    );

    if let Err(msg) = check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "aurora_live_step_cost",
    ) {
        panic!("{msg}");
    }
    if cfg!(all(not(coverage), not(debug_assertions))) {
        assert!(
            per_step_ms <= TARGET_STEP_MS,
            "expected <= {TARGET_STEP_MS} ms per live step, got {per_step_ms:.4} ms"
        );
    }
}

/// Diagnostic per-phase wall-time breakdown across 30 warm live steps of the
/// fjord Quiet preset (sim substeps, curtain texture bake, curtain mesh
/// rebuild, water reflection bake, readouts, and frame encode).
#[test]
#[ignore = "print_only"]
fn aurora_live_step_phase_breakdown() {
    use std::time::Instant;

    use simbiguity_core::{Seconds, Simulation};

    use crate::curtain_mesh::{build_curtain_mesh, rebuild_curtain_mesh_into};
    use crate::curtain_texture::{
        bake_curtain_texture, CurtainBakeCache, CURTAIN_TEX_H, CURTAIN_TEX_W,
    };
    use crate::dipole_scene::DipoleBottleState;
    use crate::presets::preset_curtain_placements;
    use crate::readouts::{format_readouts, ReadoutCache};
    use crate::water::{bake_water_reflection_texture, WaterBakeScratch, WATER_TEX_SIZE};

    const FRAMES: usize = 30;
    let mut view = AuroraView::new(PresetKind::Quiet).expect("quiet view");
    let primaries = SpectralPrimaries::compute();
    let placements = preset_curtain_placements(PresetKind::Quiet);
    let mut meshes: std::vec::Vec<_> = placements
        .iter()
        .map(|&p| build_curtain_mesh(&view.sim, p))
        .collect();
    let mut base_pos = std::vec::Vec::with_capacity(view.sim.state().rays.len() * 3);
    let mut curtain_tex = simbiguity_render::Texture {
        width: CURTAIN_TEX_W,
        height: CURTAIN_TEX_H,
        pixels: std::vec![0u8; (CURTAIN_TEX_W * CURTAIN_TEX_H * 4) as usize],
        srgb: true,
    };
    let mut curtain_cache = CurtainBakeCache::default();
    let mut water_tex = simbiguity_render::Texture {
        width: WATER_TEX_SIZE,
        height: WATER_TEX_SIZE,
        pixels: std::vec![0u8; (WATER_TEX_SIZE * WATER_TEX_SIZE * 4) as usize],
        srgb: true,
    };
    let mut water_scratch = WaterBakeScratch::with_capacity(view.sim.state().rays.len());
    let dipole_state = DipoleBottleState::new();
    let mut readout_cache = ReadoutCache::default();
    let mut readout_buf = std::string::String::with_capacity(1024);

    // Warm caches.
    let _ = bake_curtain_texture(&mut curtain_tex, &view.sim, &primaries, &mut curtain_cache);
    bake_water_reflection_texture(
        &mut water_tex,
        &view.sim,
        &primaries,
        view.camera.eye(),
        &mut water_scratch,
    );
    format_readouts(
        PresetKind::Quiet,
        &view.sim,
        Some(&dipole_state),
        &mut readout_cache,
        &mut readout_buf,
    );

    let (mut sim_ns, mut tex_ns, mut mesh_ns, mut water_ns, mut ro_ns, mut enc_ns) =
        (0u128, 0u128, 0u128, 0u128, 0u128, 0u128);
    let eye = view.camera.eye();
    for _ in 0..FRAMES {
        let t0 = Instant::now();
        let mut rem = 0.16_f64;
        while rem > 1e-6 {
            let h = rem.min(0.05);
            view.sim.step(Seconds(h));
            rem -= h;
        }
        sim_ns += t0.elapsed().as_nanos();

        let t1 = Instant::now();
        let _ = bake_curtain_texture(&mut curtain_tex, &view.sim, &primaries, &mut curtain_cache);
        tex_ns += t1.elapsed().as_nanos();

        let t2 = Instant::now();
        for (mesh, &placement) in meshes.iter_mut().zip(placements.iter()) {
            rebuild_curtain_mesh_into(mesh, &view.sim, placement, &mut base_pos);
        }
        mesh_ns += t2.elapsed().as_nanos();

        let t3 = Instant::now();
        bake_water_reflection_texture(
            &mut water_tex,
            &view.sim,
            &primaries,
            eye,
            &mut water_scratch,
        );
        water_ns += t3.elapsed().as_nanos();

        let t4 = Instant::now();
        format_readouts(
            PresetKind::Quiet,
            &view.sim,
            Some(&dipole_state),
            &mut readout_cache,
            &mut readout_buf,
        );
        ro_ns += t4.elapsed().as_nanos();

        let t5 = Instant::now();
        let _ = view.encode(640, 480);
        enc_ns += t5.elapsed().as_nanos();
    }
    let f = FRAMES as f64 * 1e6;
    std::eprintln!(
        "aurora_live_step_phase_breakdown (per frame ms): sim={:.3} curtain_tex={:.3} curtain_mesh={:.3} water_tex={:.3} readouts={:.3} encode={:.3}",
        sim_ns as f64 / f,
        tex_ns as f64 / f,
        mesh_ns as f64 / f,
        water_ns as f64 / f,
        ro_ns as f64 / f,
        enc_ns as f64 / f,
    );
}
