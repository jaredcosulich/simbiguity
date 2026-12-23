//! Acceptance and unit tests for the 3D paddock view, rigid-segment rig,
//! CPG/Froude thresholds, dust puffs, chase camera spring, and C-ABI exports.

use simbiguity_anim::Spring;
use simbiguity_core::Simulation;
use simbiguity_locomotion::pendulum::speed_for_froude;
use simbiguity_locomotion::{Animal, BodyPlan, Gait, Species};

use crate::paddock::{
    paddock_ground_at, PaddockView, CAM_SPRING_OMEGA, DEFAULT_GRASS_BLADES, FIXED_DT,
};
use crate::{
    locomotion_eval, locomotion_out_len, locomotion_out_ptr, locomotion_paddock_advance,
    locomotion_paddock_commands_len, locomotion_paddock_commands_ptr, locomotion_paddock_encode,
    locomotion_paddock_fingerprint, locomotion_paddock_free, locomotion_paddock_mesh_count,
    locomotion_paddock_mesh_indices_len, locomotion_paddock_mesh_indices_ptr,
    locomotion_paddock_mesh_skin_len, locomotion_paddock_mesh_skin_ptr,
    locomotion_paddock_mesh_surface_len, locomotion_paddock_mesh_surface_ptr,
    locomotion_paddock_mesh_version, locomotion_paddock_mesh_vertices_len,
    locomotion_paddock_mesh_vertices_ptr, locomotion_paddock_new, locomotion_paddock_orbit,
    locomotion_paddock_readouts, locomotion_paddock_set_camera_preset,
    locomotion_paddock_set_follow, locomotion_paddock_set_gait_override,
    locomotion_paddock_set_speed, locomotion_paddock_set_terrain, locomotion_paddock_text_ptr,
    locomotion_paddock_texture_count, locomotion_paddock_texture_height,
    locomotion_paddock_texture_pixels_len, locomotion_paddock_texture_pixels_ptr,
    locomotion_paddock_texture_srgb, locomotion_paddock_texture_width, locomotion_paddock_zoom,
};

fn read_out_f64() -> Vec<f64> {
    unsafe {
        let len = locomotion_out_len();
        if len == 0 {
            return Vec::new();
        }
        core::slice::from_raw_parts(locomotion_out_ptr(), len).to_vec()
    }
}

fn fnv1a_pairs(pairs: &[(f64, f64)]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &(x, y) in pairs {
        for bits in [x.to_bits(), y.to_bits()] {
            for b in bits.to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    h
}

/// Drawn upper- and lower-leg rigid segments sit on the engine's exact hip, knee,
/// and foot positions within 1e-6 m throughout 5 s of horse gallop.
#[test]
fn paddock_leg_segments_sit_on_engine_joints() {
    let mut view = PaddockView::with_options(Species::Horse, 0, 42, true, 0).expect("horse view");
    view.set_speed(8.8).expect("set gallop speed");
    let mut max_err = 0.0f64;
    let steps = (5.0 / FIXED_DT).round() as usize;
    for k in 0..steps {
        view.step_fixed(FIXED_DT);
        if k % 4 == 0 {
            view.pose();
            let angles = view.animal().leg_angles();
            for (i, a) in angles.iter().enumerate() {
                let ((u_top, u_bot), (l_top, l_bot)) = view.leg_segment_endpoints(i);
                max_err = max_err
                    .max((u_top - a.hip_position).length())
                    .max((u_bot - a.knee_position).length())
                    .max((l_top - a.knee_position).length())
                    .max((l_bot - a.foot_position).length());
            }
        }
    }
    assert!(
        max_err <= 1e-6,
        "max drawn leg endpoint error {max_err:.3e} m > 1e-6 m"
    );
}

/// Drawn thigh and shank capsule meshes match `BodyPlan::upper_leg_m` and `lower_leg_m`
/// within 1e-6 m for the horse.
#[test]
fn paddock_segment_lengths_match_body_plan() {
    let plan = BodyPlan::horse();
    let view = PaddockView::with_options(Species::Horse, 0, 42, true, 0).expect("horse view");
    let (upper_len, lower_len) = view.leg_segment_lengths();
    assert!(
        (upper_len - plan.upper_leg_m).abs() <= 1e-6,
        "drawn upper leg {upper_len} m != BodyPlan::upper_leg_m {} m",
        plan.upper_leg_m
    );
    assert!(
        (lower_len - plan.lower_leg_m).abs() <= 1e-6,
        "drawn lower leg {lower_len} m != BodyPlan::lower_leg_m {} m",
        plan.lower_leg_m
    );
}

/// Every foot with `in_contact == true` rests on the drawn bumpy terrain surface
/// within 5 mm (0.005 m) — no floating or sunken hooves/paws.
#[test]
fn paddock_stance_feet_touch_drawn_ground() {
    for (species, speed) in [(Species::Dog, 2.2), (Species::Horse, 3.8)] {
        let mut view = PaddockView::with_options(species, 1, 42, true, 0).expect("bumpy view");
        view.set_speed(speed).expect("set trot speed");
        view.advance(1.0);
        let mut max_gap = 0.0f64;
        let mut stance_samples = 0usize;
        for _ in 0..180 {
            view.advance(1.0 / 60.0);
            let contacts = view.animal().foot_contacts();
            let angles = view.animal().leg_angles();
            for (i, (fc, a)) in contacts.iter().zip(angles.iter()).enumerate() {
                if fc.in_contact {
                    let sole_y = view.foot_sole_world_y(i);
                    let ground_y = view.drawn_terrain_y(a.foot_position.x, a.foot_position.z);
                    let gap = (sole_y - ground_y).abs();
                    max_gap = max_gap.max(gap);
                    stance_samples += 1;
                }
            }
        }
        assert!(stance_samples > 100, "expected stance samples");
        assert!(
            max_gap <= 0.005,
            "{species:?} max stance foot-to-drawn-ground gap {max_gap:.6} m > 0.005 m"
        );
    }
}

/// Horse walk-to-trot transition speed sits at Fr = 0.5: sqrt(0.5 * 9.81 * 1.35) = 2.573 m/s.
#[test]
fn horse_walk_trot_speed_at_froude_half() {
    let l0 = BodyPlan::horse().leg_length_m;
    let v_crit = speed_for_froude(0.5, l0, 9.81);
    assert!(
        (v_crit - 2.573).abs() <= 0.005,
        "horse Fr=0.5 speed {v_crit:.4} m/s outside 2.573 ± 0.005 m/s"
    );

    let mut slow = PaddockView::with_options(Species::Horse, 0, 42, true, 0).expect("horse slow");
    slow.set_speed(v_crit - 0.35).expect("below Fr=0.5");
    slow.advance(2.5);
    assert_eq!(slow.animal().gait(), Gait::Walk);

    let mut fast = PaddockView::with_options(Species::Horse, 0, 42, true, 0).expect("horse fast");
    fast.set_speed(v_crit + 0.35).expect("above Fr=0.5");
    fast.advance(2.5);
    assert_eq!(fast.animal().gait(), Gait::Trot);
}

/// Human walk-to-run transition speed sits at Fr = 0.5: sqrt(0.5 * 9.81 * 0.90) = 2.101 m/s.
#[test]
fn human_walk_run_speed_at_froude_half() {
    let l0 = BodyPlan::human().leg_length_m;
    let v_crit = speed_for_froude(0.5, l0, 9.81);
    assert!(
        (v_crit - 2.101).abs() <= 0.005,
        "human Fr=0.5 speed {v_crit:.4} m/s outside 2.101 ± 0.005 m/s"
    );

    let mut slow = PaddockView::with_options(Species::Human, 0, 42, true, 0).expect("human slow");
    slow.set_speed(v_crit - 0.35).expect("below Fr=0.5");
    slow.advance(2.5);
    assert_eq!(slow.animal().gait(), Gait::Walk);

    let mut fast = PaddockView::with_options(Species::Human, 0, 42, true, 0).expect("human fast");
    fast.set_speed(v_crit + 0.35).expect("above Fr=0.5");
    fast.advance(2.5);
    assert_eq!(fast.animal().gait(), Gait::Run);
}

/// Exactly one dust puff spawns for every `in_contact` false -> true transition over 10 s of trot.
#[test]
fn one_dust_puff_per_touchdown() {
    let mut view = PaddockView::with_options(Species::Horse, 0, 42, true, 0).expect("horse trot");
    view.set_speed(3.8).expect("set trot speed");

    let mut prev: Vec<bool> = view
        .animal()
        .foot_contacts()
        .iter()
        .map(|fc| fc.in_contact)
        .collect();
    let mut touchdowns: u64 = 0;

    let steps = (10.0 / FIXED_DT).round() as usize;
    for _ in 0..steps {
        view.step_fixed(FIXED_DT);
        for (i, fc) in view.animal().foot_contacts().iter().enumerate() {
            if fc.in_contact && !prev[i] {
                touchdowns += 1;
            }
            prev[i] = fc.in_contact;
        }
    }
    assert!(
        touchdowns >= 30,
        "expected >= 30 touchdowns in 10 s trot, got {touchdowns}"
    );
    assert_eq!(
        view.total_puffs_spawned(),
        touchdowns,
        "puffs spawned ({}) != touchdown count ({touchdowns})",
        view.total_puffs_spawned()
    );
}

/// The critically damped chase camera spring never overshoots a 5 m step in target.
#[test]
fn chase_camera_never_overshoots() {
    let mut spring = Spring::critical(0.0, CAM_SPRING_OMEGA);
    spring.target = 5.0;
    let mut max_val = f64::NEG_INFINITY;
    for _ in 0..1200 {
        spring.step(FIXED_DT);
        max_val = max_val.max(spring.value());
    }
    let overshoot = (max_val - 5.0).max(0.0);
    assert!(
        overshoot <= 1e-9,
        "critically damped chase camera overshot 5 m target by {overshoot:.3e} m"
    );
    assert!(
        (spring.value() - 5.0).abs() < 1e-4,
        "spring did not settle near 5.0 m: {}",
        spring.value()
    );
}

/// Diagonal hooves FL (0) and HR (3) land in phase (within 0.05 cycle) during horse trot.
#[test]
fn trot_diagonal_hooves_land_together() {
    let mut view = PaddockView::with_options(Species::Horse, 0, 42, true, 0).expect("horse trot");
    view.set_speed(3.8).expect("set trot speed");
    view.advance(2.0);
    assert_eq!(view.animal().gait(), Gait::Trot);

    let mut prev_fl = view.animal().foot_contacts()[0].in_contact;
    let mut max_phase_diff = 0.0f64;
    let mut observed = 0usize;
    for _ in 0..960 {
        view.step_fixed(FIXED_DT);
        let fl_now = view.animal().foot_contacts()[0].in_contact;
        if fl_now && !prev_fl {
            let cpg = view.animal().cpg();
            let raw = (cpg.phase_cycle(0) - cpg.phase_cycle(3)).abs();
            let diff = raw.min(1.0 - raw);
            max_phase_diff = max_phase_diff.max(diff);
            observed += 1;
        }
        prev_fl = fl_now;
    }
    assert!(observed >= 3, "expected >= 3 FL trot touchdowns");
    assert!(
        max_phase_diff <= 0.05,
        "FL-HR diagonal phase difference {max_phase_diff:.4} cycle > 0.05"
    );
}

/// With the lateral terrain modulation disabled, the 3D paddock flat horse trot preset
/// reproduces the 2D `locomotion_eval` CoM trajectory hash bit-identically.
#[test]
fn paddock_preset_matches_2d_eval() {
    let _guard = crate::tests::ABI_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let steps = 180usize;
    let duration = (steps as f64) * FIXED_DT;

    // 2D path via locomotion_eval
    let eval_len = unsafe { locomotion_eval(2, 3.8, -1, 0, duration, FIXED_DT, 42) };
    assert!(eval_len > 60);
    let out = read_out_f64();
    let leg_count = out[17] as usize;
    let hist_offset = 18 + 10 * leg_count;
    let hist_count = out[hist_offset] as usize;
    assert_eq!(hist_count, steps);
    let mut eval_traj = Vec::with_capacity(hist_count);
    for k in 0..hist_count {
        let base = hist_offset + 1 + 8 * k;
        eval_traj.push((out[base + 1], out[base + 2]));
    }

    // 3D paddock path with lateral_on = false
    let mut view =
        PaddockView::with_options(Species::Horse, 0, 42, false, 0).expect("horse flat 3d");
    view.set_speed(3.8).expect("set trot speed");
    let mut paddock_traj = Vec::with_capacity(steps);
    for _ in 0..steps {
        view.step_fixed(FIXED_DT);
        let st = <Animal as Simulation>::state(view.animal());
        paddock_traj.push((st.position.x, st.position.y));
    }

    assert_eq!(
        fnv1a_pairs(&paddock_traj),
        fnv1a_pairs(&eval_traj),
        "3D paddock CoM trajectory hash diverged from 2D locomotion_eval"
    );
}

/// Two independent paddock runs with the same seed and controls yield the exact same
/// `locomotion_paddock_fingerprint`.
#[test]
fn paddock_deterministic_replay() {
    let run_once = || -> u64 {
        let h = locomotion_paddock_new(2, 1, 77);
        assert_ne!(h, 0);
        assert_eq!(locomotion_paddock_set_speed(h, 6.2), 0);
        assert_eq!(locomotion_paddock_advance(h, 2.0), 0);
        assert_eq!(locomotion_paddock_set_camera_preset(h, 1), 0);
        assert_eq!(locomotion_paddock_advance(h, 1.0), 0);
        let fp = locomotion_paddock_fingerprint(h);
        locomotion_paddock_free(h);
        fp
    };
    let a = run_once();
    let b = run_once();
    assert_ne!(a, 0);
    assert_eq!(
        a, b,
        "paddock fingerprint differed across deterministic replays"
    );
}

/// The scalar `simbiguity_locomotion_wasm.wasm` budget and built artifact fit within 250,000 B.
#[test]
fn simbiguity_locomotion_wasm_scalar_size_within_budget() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let budget_text =
        std::fs::read_to_string(root.join("site/pkg-budget/simbiguity_locomotion_wasm.txt"))
            .expect("read simbiguity_locomotion_wasm.txt");
    let scalar_budget = budget_text
        .lines()
        .map(str::trim)
        .find_map(|line| {
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let mut parts = line.split_whitespace();
            let name = parts.next()?;
            let bytes = parts.next()?;
            (name == "simbiguity_locomotion_wasm.wasm")
                .then(|| bytes.parse::<u64>().expect("numeric budget"))
        })
        .expect("missing scalar budget entry");
    assert!(
        scalar_budget <= 250_000,
        "scalar budget {scalar_budget} B > 250000 B"
    );
    let wasm_path = root.join("site/pkg/simbiguity_locomotion_wasm.wasm");
    if wasm_path.exists() {
        let sz = std::fs::metadata(&wasm_path)
            .expect("stat scalar wasm")
            .len();
        assert!(
            sz <= 250_000 && sz <= scalar_budget,
            "simbiguity_locomotion_wasm.wasm size {sz} B exceeds budget {scalar_budget} B"
        );
    }
}

/// Exercises every `locomotion_paddock_*` C-ABI export, mesh/texture upload accessors,
/// JSON readouts, camera controls, terrain switching, and null-handle error paths.
#[test]
fn paddock_abi_surface_and_error_paths() {
    let _guard = crate::tests::ABI_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // Invalid species & null handle guards
    assert_eq!(locomotion_paddock_new(99, 0, 1), 0);
    assert_eq!(locomotion_paddock_advance(0, 0.1), -1);
    assert_eq!(locomotion_paddock_set_speed(0, 2.0), -1);
    assert_eq!(locomotion_paddock_set_gait_override(0, -1), -1);
    assert_eq!(locomotion_paddock_set_terrain(0, 1), -1);
    assert_eq!(locomotion_paddock_orbit(0, 0.1, 0.1), -1);
    assert_eq!(locomotion_paddock_zoom(0, 1.1), -1);
    assert_eq!(locomotion_paddock_set_follow(0, 1), -1);
    assert_eq!(locomotion_paddock_set_camera_preset(0, 0), -1);
    assert_eq!(locomotion_paddock_mesh_count(0), -1);
    assert_eq!(locomotion_paddock_texture_count(0), -1);
    assert_eq!(locomotion_paddock_texture_srgb(0, 0), -1);
    assert_eq!(locomotion_paddock_encode(0, 320, 200), -1);
    assert_eq!(locomotion_paddock_readouts(0), -1);
    assert_eq!(locomotion_paddock_mesh_version(0), 0);
    assert_eq!(locomotion_paddock_commands_len(0), 0);
    assert_eq!(locomotion_paddock_fingerprint(0), 0);
    locomotion_paddock_free(0);

    // Human biped round-trip through full C-ABI surface
    let h = locomotion_paddock_new(0, 0, 42);
    assert_ne!(h, 0);
    assert_eq!(locomotion_paddock_set_speed(h, -1.0), -1);
    assert_eq!(locomotion_paddock_advance(h, -0.5), -1);
    assert_eq!(locomotion_paddock_set_gait_override(h, 99), -1);
    assert_eq!(locomotion_paddock_set_gait_override(h, 5), -1); // gallop incompatible with human

    assert_eq!(locomotion_paddock_set_speed(h, 3.2), 0);
    assert_eq!(locomotion_paddock_set_gait_override(h, -1), 0);
    assert_eq!(locomotion_paddock_orbit(h, 0.1, -0.05), 0);
    assert_eq!(locomotion_paddock_zoom(h, 1.05), 0);
    assert_eq!(locomotion_paddock_set_follow(h, 0), 0);
    assert_eq!(locomotion_paddock_set_follow(h, 1), 0);
    assert_eq!(locomotion_paddock_set_camera_preset(h, 2), 0);
    assert_eq!(locomotion_paddock_set_camera_preset(h, 0), 0);
    let v0 = locomotion_paddock_mesh_version(h);
    assert_eq!(locomotion_paddock_set_terrain(h, 1), 0);
    assert!(locomotion_paddock_mesh_version(h) > v0);
    assert_eq!(locomotion_paddock_advance(h, 0.5), 0);

    let mc = locomotion_paddock_mesh_count(h);
    assert!(mc >= 6);
    assert!(!locomotion_paddock_mesh_vertices_ptr(h, 0).is_null());
    assert!(locomotion_paddock_mesh_vertices_len(h, 0) > 0);
    assert!(!locomotion_paddock_mesh_indices_ptr(h, 0).is_null());
    assert!(locomotion_paddock_mesh_indices_len(h, 0) > 0);
    assert!(!locomotion_paddock_mesh_surface_ptr(h, 0).is_null());
    assert!(locomotion_paddock_mesh_surface_len(h, 0) > 0);

    let tc = locomotion_paddock_texture_count(h);
    assert!(tc >= 3);
    assert!(locomotion_paddock_texture_width(h, 0) > 0);
    assert!(locomotion_paddock_texture_height(h, 0) > 0);
    assert_eq!(locomotion_paddock_texture_srgb(h, 0), 1);
    assert!(!locomotion_paddock_texture_pixels_ptr(h, 0).is_null());
    assert!(locomotion_paddock_texture_pixels_len(h, 0) > 0);

    let words = locomotion_paddock_encode(h, 320, 180);
    assert!(words > 0);
    assert_eq!(locomotion_paddock_commands_len(h), words as usize);
    assert!(!locomotion_paddock_commands_ptr(h).is_null());

    let text_len = locomotion_paddock_readouts(h);
    assert!(text_len > 60);
    let json = unsafe {
        core::str::from_utf8(core::slice::from_raw_parts(
            locomotion_paddock_text_ptr(h),
            text_len as usize,
        ))
        .expect("valid utf8 readouts")
    };
    assert!(json.contains("\"species\":\"human\""));
    assert!(json.contains("\"history\":["));

    locomotion_paddock_free(h);
}

/// Shared `paddock_ground_at` matches `ground_fn` at `z = 0`, adds subtle lateral ripple
/// when enabled, and `PaddockView` exposes active puffs, camera target, and grass.
#[test]
fn paddock_ground_and_scene_helpers() {
    assert_eq!(paddock_ground_at(0, false, 4.2, 1.5), 0.0);
    assert_eq!(paddock_ground_at(0, true, 4.2, 0.0), 0.0);
    assert!(paddock_ground_at(0, true, 4.2, 1.0).abs() > 0.01);
    assert!(
        (paddock_ground_at(1, false, 2.5, 0.0) - paddock_ground_at(1, true, 2.5, 0.0)).abs()
            < 1e-12
    );

    let mut view = PaddockView::new(Species::Horse, 0, 42).expect("default horse view");
    let grass_len = view.scene.grass.as_ref().map_or(0, |g| g.transforms.len());
    assert!(
        (10_000..=DEFAULT_GRASS_BLADES).contains(&grass_len),
        "paddock grass count {grass_len} should be cover-driven within 10000..={DEFAULT_GRASS_BLADES}"
    );
    view.set_speed(8.8).expect("gallop");
    view.set_gait_override(Some(Gait::Pace)).expect("pace");
    let v0 = view.mesh_version();
    view.set_terrain(1);
    assert!(view.mesh_version() > v0);
    view.set_terrain(0);
    view.set_follow(false);
    view.set_follow(true);
    view.set_camera_preset(1);
    view.set_camera_preset(2);
    view.set_camera_preset(0);
    view.advance(1.2);
    assert!(view.chase_camera_target().x > 1.0);
    assert!(view.active_puff_count() > 0);
    view.orbit(0.1, 0.05);
    view.zoom(0.95);
    assert!(view.encode(320, 180) > 0);
}

/// Relocating grass tufts across a terrain re-centre preserves count, rotation, scale,
/// and tint while keeping every tuft grounded within 5 mm of `paddock_ground_at`.
#[test]
fn paddock_grass_relocation_stays_grounded() {
    let mut view = PaddockView::with_options(Species::Horse, 1, 42, true, 200).expect("bumpy view");
    let before: Vec<_> = view
        .scene
        .grass
        .as_ref()
        .expect("grass")
        .transforms
        .iter()
        .map(|tf| (tf.rotation, tf.scale, tf.tint))
        .collect();
    view.set_speed(8.8).expect("gallop");
    let v0 = view.mesh_version();
    view.advance(2.0);
    assert!(view.mesh_version() > v0, "expected terrain strip re-centre");
    let after = &view.scene.grass.as_ref().expect("grass").transforms;
    assert_eq!(after.len(), before.len());
    let mut max_err = 0.0f64;
    for (tf, (rot, scale, tint)) in after.iter().zip(before.iter()) {
        assert_eq!(tf.rotation, *rot);
        assert_eq!(tf.scale, *scale);
        assert_eq!(tf.tint, *tint);
        let expected_y = paddock_ground_at(1, true, tf.translation.x, tf.translation.z) - 0.015;
        max_err = max_err.max((tf.translation.y - expected_y).abs());
    }
    assert!(
        max_err <= 0.005,
        "relocated grass max vertical error {max_err:.6} m > 0.005 m"
    );
}

/// Required acceptance test: GPU skinning never alters locomotion physics —
/// a trotting skinned horse at 3.8 m/s settles at Fr = 1.09 ± 0.01, matching
/// an unskinned `Animal::horse` bit-identically while emitting `SetBonePalette`
/// and `PbrSkinned` / `DepthSkinned` draw commands.
#[test]
fn skinned_horse_froude_unchanged() {
    let mut view =
        PaddockView::with_options(Species::Horse, 0, 42, false, 0).expect("skinned horse");
    view.set_speed(3.8).expect("set trot speed");

    let mut bare = Animal::horse(42);
    bare.set_target_speed(3.8);

    let steps = (3.0 / FIXED_DT).round() as usize;
    for _ in 0..steps {
        view.step_fixed(FIXED_DT);
        bare.step(simbiguity_core::Seconds(FIXED_DT), |_, _| 0.0);
    }

    let skinned_fr = view.animal().state().froude_number;
    let bare_fr = bare.state().froude_number;
    assert_eq!(
        skinned_fr.to_bits(),
        bare_fr.to_bits(),
        "skinned horse Froude ({skinned_fr}) diverged from unskinned Animal ({bare_fr})"
    );
    assert!(
        (skinned_fr - 1.09).abs() <= 0.01,
        "skinned horse trot Froude {skinned_fr:.4} outside 1.09 ± 0.01"
    );
    assert_eq!(view.animal().gait(), Gait::Trot);

    // Verify the skinned paddock actually encodes GPU skinning commands.
    let words = view.encode(320, 180);
    assert!(words > 0);
    let cmd_slice =
        unsafe { core::slice::from_raw_parts(view.commands_ptr(), view.commands_len()) };
    let cmds = simbiguity_render::CommandBuffer::decode(cmd_slice).expect("decode paddock frame");
    assert!(cmds
        .iter()
        .any(|c| matches!(c, simbiguity_render::Command::SetBonePalette(_))));
    assert!(cmds.iter().any(|c| matches!(
        c,
        simbiguity_render::Command::SetProgram(simbiguity_render::Program::PbrSkinned)
    )));
    assert!(cmds.iter().any(|c| matches!(
        c,
        simbiguity_render::Command::SetProgram(simbiguity_render::Program::DepthSkinned)
    )));
}

/// Verifies the paddock WASM ABI exposes non-empty normalised GPU skin buffers
/// via `locomotion_paddock_mesh_skin_ptr` and `locomotion_paddock_mesh_skin_len`.
#[test]
fn paddock_abi_exposes_skinned_mesh_buffers() {
    let h = locomotion_paddock_new(2, 0, 42);
    assert_ne!(h, 0);
    let count = locomotion_paddock_mesh_count(h);
    assert!(count > 0);
    let mut skinned_meshes = 0usize;
    for id in 0..(count as u32) {
        let len = locomotion_paddock_mesh_skin_len(h, id);
        let ptr = locomotion_paddock_mesh_skin_ptr(h, id);
        if len > 0 {
            assert!(!ptr.is_null());
            assert_eq!(len % simbiguity_render::SKIN_STRIDE, 0);
            let slice = unsafe { core::slice::from_raw_parts(ptr, len) };
            for chunk in slice.chunks_exact(simbiguity_render::SKIN_STRIDE) {
                let sum = chunk[4] + chunk[5] + chunk[6] + chunk[7];
                assert!((sum - 1.0).abs() <= 1e-5);
            }
            skinned_meshes += 1;
        }
    }
    assert!(
        skinned_meshes >= 2,
        "expected skinned horse coat & foot meshes"
    );
    assert_eq!(locomotion_paddock_mesh_skin_len(0, 0), 0);
    assert!(locomotion_paddock_mesh_skin_ptr(0, 0).is_null());
    locomotion_paddock_free(h);
}
