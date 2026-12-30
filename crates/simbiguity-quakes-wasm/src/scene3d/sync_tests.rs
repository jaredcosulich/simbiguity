//! Differential correctness, quiet-frame version-silence, cost-ratio, and
//! per-part timing tests for incremental 3D synchronization in [`QuakesView3d`].

use std::time::Instant;
use std::vec;

use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{Vec2, Vec3};
use simbiguity_quakes::{
    seismic_moment_from_magnitude, BuildingRow, OfcConfig, OfcFault, QuakeEvent, WaveModel,
};
use simbiguity_render::Mesh;

use crate::scene3d::buildings::{build_building_mesh, update_building_mesh_in_place};
use crate::scene3d::sync::effective_flash_bits;
use crate::scene3d::sync_waves::events_affect_terrain;
use crate::scene3d::QuakesView3d;
use crate::{quakes_mesh_item_version, quakes_new, quakes_texture_item_version};

fn make_event(id: u64, x: f64, y: f64, depth: f64, mw: f64) -> QuakeEvent {
    QuakeEvent {
        id,
        time_s: 0.0,
        epicentre_km: Vec3::new(x, y, -depth.abs()),
        seismic_moment_nm: seismic_moment_from_magnitude(mw).expect("valid Mw"),
        magnitude: mw,
        rupture_cells: 1,
        total_slip_m: 1.0,
    }
}

fn count_differing_scene_bytes(a: &mut QuakesView3d, b: &mut QuakesView3d) -> usize {
    let mut diffs = 0usize;

    let wa = a.encode(320, 200);
    let wb = b.encode(320, 200);
    let cmds_a = unsafe { core::slice::from_raw_parts(a.commands_ptr(), wa) };
    let cmds_b = unsafe { core::slice::from_raw_parts(b.commands_ptr(), wb) };
    if cmds_a.len() != cmds_b.len() {
        diffs += cmds_a.len().abs_diff(cmds_b.len()) * 4;
    }
    for (&x, &y) in cmds_a.iter().zip(cmds_b.iter()) {
        if x != y {
            diffs += (x ^ y).to_le_bytes().iter().filter(|&&b| b != 0).count();
        }
    }

    assert_eq!(a.scene.meshes.len(), b.scene.meshes.len());
    for (ma, mb) in a.scene.meshes.iter().zip(b.scene.meshes.iter()) {
        if ma.vertices.len() != mb.vertices.len() {
            diffs += ma.vertices.len().abs_diff(mb.vertices.len()) * 4;
        }
        for (&va, &vb) in ma.vertices.iter().zip(mb.vertices.iter()) {
            if va.to_bits() != vb.to_bits() {
                diffs += 4;
            }
        }
        if ma.indices.len() != mb.indices.len() {
            diffs += ma.indices.len().abs_diff(mb.indices.len()) * 4;
        }
        for (&ia, &ib) in ma.indices.iter().zip(mb.indices.iter()) {
            if ia != ib {
                diffs += 4;
            }
        }
        if ma.surface.len() != mb.surface.len() {
            diffs += ma.surface.len().abs_diff(mb.surface.len()) * 4;
        }
        for (&sa, &sb) in ma.surface.iter().zip(mb.surface.iter()) {
            if sa.to_bits() != sb.to_bits() {
                diffs += 4;
            }
        }
    }

    assert_eq!(a.scene.textures.len(), b.scene.textures.len());
    for (ta, tb) in a.scene.textures.iter().zip(b.scene.textures.iter()) {
        assert_eq!(
            (ta.width, ta.height, ta.srgb),
            (tb.width, tb.height, tb.srgb)
        );
        if ta.pixels.len() != tb.pixels.len() {
            diffs += ta.pixels.len().abs_diff(tb.pixels.len());
        }
        for (&pa, &pb) in ta.pixels.iter().zip(tb.pixels.iter()) {
            if pa != pb {
                diffs += 1;
            }
        }
    }

    diffs
}

fn total_version_bumps(
    v3: &QuakesView3d,
    prev_mesh: u32,
    prev_tex: u32,
    prev_mesh_items: &[u32],
    prev_tex_items: &[u32],
) -> u32 {
    let mut bumps = v3
        .mesh_version()
        .wrapping_sub(prev_mesh)
        .wrapping_add(v3.texture_version().wrapping_sub(prev_tex));
    for (id, &prev) in prev_mesh_items.iter().enumerate() {
        bumps = bumps.wrapping_add(v3.mesh_item_version(id).wrapping_sub(prev));
    }
    for (id, &prev) in prev_tex_items.iter().enumerate() {
        bumps = bumps.wrapping_add(v3.texture_item_version(id).wrapping_sub(prev));
    }
    bumps
}

/// Verifies bit-for-bit equality between incremental 3D sync and unconditional
/// full rebuild across scripted OFC, Triangulate, and valley-town building runs
/// (required acceptance test: 0 differing frame, mesh, and texture bytes).
#[test]
fn quakes_incremental_sync_matches_full_rebuild() {
    let mut inc = QuakesView3d::with_grid(16);
    let mut full = QuakesView3d::with_grid(16);
    let wm = WaveModel::CRUSTAL_DEFAULT;
    let mut total_diffs = 0usize;

    // 1. OFC fault: initial bake, quiet frames with decaying sub-threshold flash, active rupture.
    inc.configure_for_scene(1);
    full.configure_for_scene(1);
    let mut fault = OfcFault::new(OfcConfig::default(), 42).expect("ofc fault");
    let mut flash = vec![0.0f32; fault.state().stress.len()];
    for step in 0..8usize {
        if step == 3 || step == 6 {
            fault.step(Seconds(0.1));
            if let Some(f0) = flash.get_mut(step * 7) {
                *f0 = 0.85;
            }
        } else if step == 4 {
            for v in &mut flash {
                *v *= 0.01;
            }
        }
        full.invalidate_sync_caches();
        inc.sync_fault(fault.state(), fault.config().threshold, &flash);
        full.sync_fault(fault.state(), fault.config().threshold, &flash);

        let ev = make_event(step as u64 + 1, -4.0, 0.0, 8.0, 5.8);
        let t = if step < 2 {
            0.0
        } else {
            (step - 1) as f64 * 1.1
        };
        inc.sync_waves(core::slice::from_ref(&ev), t, &wm);
        full.sync_waves(core::slice::from_ref(&ev), t, &wm);
        total_diffs += count_differing_scene_bytes(&mut inc, &mut full);
    }

    // 2. Triangulate: quiet pre-arrival, P/S arrival rings, repeated identical radii, reset.
    inc.configure_for_scene(2);
    full.configure_for_scene(2);
    let stations = [
        Vec2::new(-30.0, -10.0),
        Vec2::new(25.0, -15.0),
        Vec2::new(5.0, 30.0),
    ];
    let tri_ev = make_event(99, 0.0, 0.0, 3.0, 6.0);
    for &(t, arrived, radii) in &[
        (0.0, [false, false, false], [0.0, 0.0, 0.0]),
        (2.5, [true, false, false], [35.0, 0.0, 0.0]),
        (2.5, [true, false, false], [35.0, 0.0, 0.0]),
        (6.0, [true, true, true], [35.0, 42.0, 32.0]),
        (90.0, [true, true, true], [35.0, 42.0, 32.0]),
    ] {
        full.invalidate_sync_caches();
        inc.sync_triangulate(&stations, &radii, &arrived);
        full.sync_triangulate(&stations, &radii, &arrived);
        inc.sync_waves(core::slice::from_ref(&tri_ev), t, &wm);
        full.sync_waves(core::slice::from_ref(&tri_ev), t, &wm);
        total_diffs += count_differing_scene_bytes(&mut inc, &mut full);
    }

    // 3. Valley town buildings: quiet pre-arrival, strong shaking, settling back to rest.
    inc.configure_for_scene(4);
    full.configure_for_scene(4);
    let town_ev = make_event(200, -10.0, 0.0, 10.0, 6.4);
    let mut row = BuildingRow::valley_town(Vec2::new(-10.0, 0.0)).expect("valley town");
    for frame in 0..14usize {
        let t = match frame {
            0 | 1 => 0.0,
            2..=9 => (frame - 1) as f64 * 1.6,
            _ => 180.0 + (frame - 10) as f64 * 5.0,
        };
        if (2..=9).contains(&frame) {
            row.step_with_events(Seconds(0.1), core::slice::from_ref(&town_ev), t, wm);
        } else if frame >= 10 {
            row.reset();
        }
        full.invalidate_sync_caches();
        inc.sync_waves(core::slice::from_ref(&town_ev), t, &wm);
        full.sync_waves(core::slice::from_ref(&town_ev), t, &wm);
        inc.sync_buildings(&row);
        full.sync_buildings(&row);
        total_diffs += count_differing_scene_bytes(&mut inc, &mut full);
    }

    assert_eq!(
        total_diffs, 0,
        "incremental sync diverged from full rebuild by {total_diffs} bytes"
    );
}

/// Verifies that quiet frames across OFC, Triangulate, and Town scenes bump
/// neither global nor per-item mesh/texture versions (target: 0 bumps), while
/// a real change bumps only the affected item's version counter.
#[test]
fn quakes_quiet_frame_bumps_no_version() {
    let mut v3 = QuakesView3d::with_grid(16);
    let wm = WaveModel::CRUSTAL_DEFAULT;

    // Warm up OFC fault + quiet waves + rest buildings once.
    let fault = OfcFault::new(OfcConfig::default(), 7).expect("ofc fault");
    let flash = vec![0.01f32; fault.state().stress.len()];
    let quiet_ev = make_event(1, -10.0, 0.0, 10.0, 6.0);
    let mut row = BuildingRow::valley_town(Vec2::new(-10.0, 0.0)).expect("valley town");
    let stations = [
        Vec2::new(-30.0, -10.0),
        Vec2::new(25.0, -15.0),
        Vec2::new(5.0, 30.0),
    ];
    let radii = [35.0, 42.0, 32.0];
    let arrived = [true, true, true];

    v3.sync_fault(fault.state(), fault.config().threshold, &flash);
    v3.sync_waves(core::slice::from_ref(&quiet_ev), 0.0, &wm);
    v3.sync_buildings(&row);
    v3.sync_triangulate(&stations, &radii, &arrived);

    let prev_mesh = v3.mesh_version();
    let prev_tex = v3.texture_version();
    let prev_mesh_items: Vec<u32> = (0..v3.scene.meshes.len())
        .map(|i| v3.mesh_item_version(i))
        .collect();
    let prev_tex_items: Vec<u32> = (0..v3.scene.textures.len())
        .map(|i| v3.texture_item_version(i))
        .collect();

    // Quiet repeat frame (including sub-threshold flash 0.015 <= 0.02).
    let sub_flash = vec![0.015f32; fault.state().stress.len()];
    v3.sync_fault(fault.state(), fault.config().threshold, &sub_flash);
    v3.sync_waves(core::slice::from_ref(&quiet_ev), 0.0, &wm);
    v3.sync_buildings(&row);
    v3.sync_triangulate(&stations, &radii, &arrived);

    assert_eq!(
        total_version_bumps(&v3, prev_mesh, prev_tex, &prev_mesh_items, &prev_tex_items),
        0,
        "quiet frame must produce zero mesh or texture version bumps"
    );

    // Triggering a visible flash bumps ONLY the fault texture item version.
    let mut active_flash = vec![0.0f32; fault.state().stress.len()];
    active_flash[0] = 0.75;
    v3.sync_fault(fault.state(), fault.config().threshold, &active_flash);
    assert_eq!(v3.texture_version(), prev_tex + 1);
    for (id, &prev) in prev_tex_items.iter().enumerate() {
        if id == v3.fault_tex.0 as usize {
            assert_eq!(v3.texture_item_version(id), prev + 1);
        } else {
            assert_eq!(v3.texture_item_version(id), prev);
        }
    }

    // Swaying buildings during active wave arrival bumps building meshes without touching static crust.
    let terrain_v0 = v3.mesh_item_version(v3.terrain_mesh.0 as usize);
    row.step_with_events(Seconds(0.1), core::slice::from_ref(&quiet_ev), 6.0, wm);
    v3.sync_buildings(&row);
    assert!(v3.mesh_version() > prev_mesh);
    assert_eq!(
        v3.mesh_item_version(v3.terrain_mesh.0 as usize),
        terrain_v0,
        "sync_buildings must not dirty the terrain mesh"
    );
}

/// Verifies `update_building_mesh_in_place` matches `build_building_mesh` bit-for-bit
/// across zero, positive, negative sway, and falls back cleanly on an uninitialised mesh.
#[test]
fn building_mesh_in_place_matches_fresh_build_bit_for_bit() {
    let mut mesh = build_building_mesh(1.18, 2.05, 1.18, 0.0, 0.0);
    for &(sx, sz) in &[(0.0, 0.0), (0.35, -0.22), (-0.41, 0.19), (0.0, 0.0)] {
        update_building_mesh_in_place(&mut mesh, 1.18, 2.05, 1.18, sx, sz);
        let fresh = build_building_mesh(1.18, 2.05, 1.18, sx, sz);
        assert_eq!(mesh.indices, fresh.indices);
        assert_eq!(mesh.vertices.len(), fresh.vertices.len());
        for (a, b) in mesh.vertices.iter().zip(fresh.vertices.iter()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        for (a, b) in mesh.surface.iter().zip(fresh.surface.iter()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    let mut empty = Mesh::default();
    update_building_mesh_in_place(&mut empty, 1.05, 0.75, 1.05, 0.12, -0.08);
    let fresh = build_building_mesh(1.05, 0.75, 1.05, 0.12, -0.08);
    assert_eq!(empty.vertices.len(), fresh.vertices.len());
    assert_eq!(empty.indices, fresh.indices);
}

/// Verifies `effective_flash_bits` collapses values `<= 0.02` to 0 and keeps
/// visible flashes distinct, and `events_affect_terrain` gates pre-arrival,
/// active shaking, post-coda, empty, and non-finite timestamps accurately.
#[test]
fn dirty_predicates_gate_subthreshold_flash_and_inactive_waves() {
    assert_eq!(effective_flash_bits(0.0), 0);
    assert_eq!(effective_flash_bits(-0.1), 0);
    assert_eq!(effective_flash_bits(0.02), 0);
    assert_ne!(effective_flash_bits(0.021), 0);
    assert_eq!(effective_flash_bits(0.5), 0.5_f32.to_bits());

    let wm = WaveModel::CRUSTAL_DEFAULT;
    let ev = make_event(1, -10.0, 0.0, 10.0, 6.0);
    assert!(!events_affect_terrain(&[], 5.0, &wm));
    assert!(!events_affect_terrain(
        core::slice::from_ref(&ev),
        f64::NAN,
        &wm
    ));
    assert!(!events_affect_terrain(
        core::slice::from_ref(&ev),
        -1.0,
        &wm
    ));
    assert!(!events_affect_terrain(core::slice::from_ref(&ev), 0.5, &wm));
    assert!(events_affect_terrain(core::slice::from_ref(&ev), 5.0, &wm));
    assert!(!events_affect_terrain(
        core::slice::from_ref(&ev),
        500.0,
        &wm
    ));
}

/// Verifies `quakes_mesh_item_version` and `quakes_texture_item_version` C-ABI
/// exports return valid versions for live items and `0` for out-of-range IDs.
#[test]
fn ffi_item_version_exports_report_live_and_oob_ids() {
    assert_eq!(quakes_new(4, 6.0, 10.0, 42), 0);
    assert!(crate::quakes_encode(160, 100) > 0);
    assert!(quakes_mesh_item_version(0) >= 1);
    assert!(quakes_texture_item_version(0) >= 1);
    assert_eq!(quakes_mesh_item_version(99_999), 0);
    assert_eq!(quakes_texture_item_version(99_999), 0);
}

/// Same-run interleaved cost-ratio benchmark verifying quiet incremental sync
/// frames run at `<= 0.2x` the cost of a forced full rebuild.
#[test]
#[ignore = "same_run_ratio"]
fn quakes_quiet_frame_cost_ratio() {
    let mut inc = QuakesView3d::new();
    let mut full = QuakesView3d::new();
    let wm = WaveModel::CRUSTAL_DEFAULT;
    let fault = OfcFault::new(OfcConfig::default(), 42).expect("ofc fault");
    let flash = vec![0.0f32; fault.state().stress.len()];
    let ev = make_event(1, -10.0, 0.0, 10.0, 6.0);
    let row = BuildingRow::valley_town(Vec2::new(-10.0, 0.0)).expect("valley town");

    // Warm up incremental caches once.
    inc.sync_fault(fault.state(), fault.config().threshold, &flash);
    inc.sync_waves(core::slice::from_ref(&ev), 0.0, &wm);
    inc.sync_buildings(&row);

    const ITERS: usize = 32;
    let m = measure_interleaved_ratio(
        7,
        || {
            for _ in 0..ITERS {
                inc.sync_fault(fault.state(), fault.config().threshold, &flash);
                inc.sync_waves(core::slice::from_ref(&ev), 0.0, &wm);
                inc.sync_buildings(&row);
            }
        },
        || {
            for _ in 0..ITERS {
                full.invalidate_sync_caches();
                full.sync_fault(fault.state(), fault.config().threshold, &flash);
                full.sync_waves(core::slice::from_ref(&ev), 0.0, &wm);
                full.sync_buildings(&row);
            }
        },
    );
    std::eprintln!(
        "quakes_quiet_frame_cost_ratio: median={:.4}x (quiet={:.3} ms vs full={:.3} ms, range={:.4}..{:.4}x)",
        m.median_ratio,
        m.median_subject_ms,
        m.median_reference_ms,
        m.min_ratio,
        m.max_ratio,
    );
    check_ratio_budget(&m, 0.2, true, "quakes_quiet_frame_cost_ratio")
        .expect("quiet frame ratio exceeded 0.2x budget");
}

/// Prints a per-part timing breakdown comparing warm quiet sync against forced
/// full rebuild across fault bake, terrain heave + normals, wave rings, and buildings.
#[test]
#[ignore = "print_only"]
fn quakes_sync_per_part_timing_breakdown() {
    let mut v3 = QuakesView3d::new();
    let wm = WaveModel::CRUSTAL_DEFAULT;
    let fault = OfcFault::new(OfcConfig::default(), 42).expect("ofc fault");
    let flash = vec![0.0f32; fault.state().stress.len()];
    let ev = make_event(1, -10.0, 0.0, 10.0, 6.0);
    let row = BuildingRow::valley_town(Vec2::new(-10.0, 0.0)).expect("valley town");

    const N: usize = 64;

    // Warm fault
    v3.sync_fault(fault.state(), fault.config().threshold, &flash);
    let t0 = Instant::now();
    for _ in 0..N {
        v3.sync_fault(fault.state(), fault.config().threshold, &flash);
    }
    let fault_quiet_us = t0.elapsed().as_secs_f64() * 1e6 / N as f64;
    let t0 = Instant::now();
    for _ in 0..N {
        v3.invalidate_sync_caches();
        v3.sync_fault(fault.state(), fault.config().threshold, &flash);
    }
    let fault_full_us = t0.elapsed().as_secs_f64() * 1e6 / N as f64;

    // Terrain + rings (quiet vs forced full rebuild)
    v3.sync_waves(core::slice::from_ref(&ev), 0.0, &wm);
    let t0 = Instant::now();
    for _ in 0..N {
        v3.sync_waves(core::slice::from_ref(&ev), 0.0, &wm);
    }
    let waves_quiet_us = t0.elapsed().as_secs_f64() * 1e6 / N as f64;
    let t0 = Instant::now();
    for _ in 0..N {
        v3.invalidate_sync_caches();
        v3.sync_waves(core::slice::from_ref(&ev), 0.0, &wm);
    }
    let waves_full_us = t0.elapsed().as_secs_f64() * 1e6 / N as f64;

    // Active wave rings + terrain heave
    let t0 = Instant::now();
    for i in 0..N {
        v3.sync_waves(core::slice::from_ref(&ev), 4.0 + i as f64 * 0.05, &wm);
    }
    let waves_active_us = t0.elapsed().as_secs_f64() * 1e6 / N as f64;

    // Buildings (quiet vs forced full rebuild)
    v3.sync_buildings(&row);
    let t0 = Instant::now();
    for _ in 0..N {
        v3.sync_buildings(&row);
    }
    let bldg_quiet_us = t0.elapsed().as_secs_f64() * 1e6 / N as f64;
    let t0 = Instant::now();
    for _ in 0..N {
        v3.invalidate_sync_caches();
        v3.sync_buildings(&row);
    }
    let bldg_full_us = t0.elapsed().as_secs_f64() * 1e6 / N as f64;

    std::eprintln!(
        "quakes per-part sync timing (us/frame):\n  \
         fault bake:     quiet={fault_quiet_us:7.2} us  full={fault_full_us:7.2} us\n  \
         terrain+rings:  quiet={waves_quiet_us:7.2} us  full={waves_full_us:7.2} us  active={waves_active_us:7.2} us\n  \
         buildings (30): quiet={bldg_quiet_us:7.2} us  full={bldg_full_us:7.2} us"
    );
}
