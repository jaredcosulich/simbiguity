//! Behavioural success and error-status coverage for every `#[no_mangle]`
//! export of `simbiguity-physics-wasm` (169 exports across core physics,
//! presets, assets, cloth, determinism, breakage, granular, hands, mechanisms,
//! smooth, softbody, and status).

use simbiguity_physics_wasm::breakage::abi::*;
use simbiguity_physics_wasm::cloth::{
    physics_hanging_chain_readout, physics_new_cloth_scene, physics_set_wind,
};
use simbiguity_physics_wasm::granular::abi::*;
use simbiguity_physics_wasm::hands::abi::*;
use simbiguity_physics_wasm::mechanisms::abi::*;
use simbiguity_physics_wasm::smooth::abi::*;
use simbiguity_physics_wasm::softbody::abi::*;
use simbiguity_physics_wasm::status::{
    physics_abi_version, physics_last_error_len, physics_last_error_ptr, ABI_VERSION, ERR_HANDLE,
    OK,
};
use simbiguity_physics_wasm::{
    physics_advance, physics_commands_ptr, physics_det_probe, physics_det_replay, physics_encode,
    physics_fingerprint, physics_free, physics_mesh_count, physics_mesh_indices_len,
    physics_mesh_indices_ptr, physics_mesh_surface_len, physics_mesh_surface_ptr,
    physics_mesh_vertices_len, physics_mesh_vertices_ptr, physics_momentum, physics_new_ball_pit,
    physics_new_binary, physics_new_box_drop, physics_new_chain, physics_new_cloth,
    physics_new_cradle, physics_new_double_pendulum, physics_new_driven_oscillator,
    physics_new_figure_eight, physics_new_orbit, physics_new_pendulum, physics_new_projectile,
    physics_new_rolling_ramp, physics_new_sliding_block, physics_new_spring_mass,
    physics_new_tennis_racket, physics_particle_count, physics_positions_ptr, physics_push,
    physics_results_ptr, physics_set_camera, physics_set_cradle_speed,
    physics_set_driven_oscillator_c, physics_set_driven_oscillator_omega, physics_set_friction,
    physics_set_integrator, physics_set_pendulum_angle, physics_set_restitution,
    physics_set_time_scale, physics_step_time_ms, physics_tennis_racket_readout,
    physics_texture_count, physics_texture_height, physics_texture_pixels_len,
    physics_texture_pixels_ptr, physics_texture_srgb, physics_texture_width, physics_time,
};

fn read_last_error() -> String {
    let len = physics_last_error_len() as usize;
    let bytes = unsafe { core::slice::from_raw_parts(physics_last_error_ptr(), len) };
    String::from_utf8(bytes.to_vec()).expect("valid UTF-8 last_error")
}

/// Core physics session lifecycle, all demo preset constructors, stepping,
/// encoding, mesh/texture queries, cloth scenes, determinism exports, and
/// error-status handling on invalid handles, bad parameters, and OOB indices.
#[test]
fn core_presets_assets_cloth_and_determinism_exports() {
    assert_eq!(physics_abi_version(), ABI_VERSION);

    // Every parameterless preset creates a valid session, advances, and frees.
    let presets: [(&str, extern "C" fn() -> u32); 12] = [
        ("pendulum", physics_new_pendulum),
        ("spring_mass", physics_new_spring_mass),
        ("projectile", physics_new_projectile),
        ("chain", physics_new_chain),
        ("cradle", physics_new_cradle),
        ("orbit", physics_new_orbit),
        ("binary", physics_new_binary),
        ("figure_eight", physics_new_figure_eight),
        ("sliding_block", physics_new_sliding_block),
        ("tennis_racket", physics_new_tennis_racket),
        ("rolling_ramp", physics_new_rolling_ramp),
        ("box_drop", physics_new_box_drop),
    ];
    for (name, ctor) in presets {
        let h = ctor();
        assert_ne!(h, 0, "preset {name} should return valid handle");
        assert_eq!(physics_advance(h, 0.01), OK, "preset {name} advance");
        assert!(physics_time(h) > 0.0, "preset {name} time");
        assert!(physics_encode(h, 160, 120) > 2, "preset {name} encode");
        assert!(!physics_commands_ptr(h).is_null());
        assert_eq!(physics_free(h), OK);
    }

    // Parameterized presets + error paths for invalid parameters.
    let bp = physics_new_ball_pit(4);
    assert_ne!(bp, 0);
    assert!(physics_particle_count(bp) >= 4);
    assert_eq!(physics_free(bp), OK);

    let dp = physics_new_double_pendulum(0.05);
    assert_ne!(dp, 0);
    assert_eq!(physics_particle_count(dp), 6);
    assert_eq!(physics_free(dp), OK);
    let dp0 = physics_new_double_pendulum(0.0);
    assert_ne!(dp0, 0);
    assert_eq!(physics_free(dp0), OK);

    let cl = physics_new_cloth(2);
    assert_ne!(cl, 0);
    assert_eq!(physics_particle_count(cl), 4);
    assert_eq!(physics_free(cl), OK);

    let osc = physics_new_driven_oscillator(1.0, 10.0, 0.5, 1.0, 3.0);
    assert_ne!(osc, 0);
    assert_eq!(physics_set_driven_oscillator_omega(osc, 4.0), OK);
    assert_eq!(physics_set_driven_oscillator_c(osc, 0.2), OK);
    assert_eq!(physics_advance(osc, 0.01), OK);
    assert_eq!(physics_free(osc), OK);
    assert_eq!(physics_new_driven_oscillator(-1.0, 10.0, 0.5, 1.0, 3.0), 0);
    assert!(!read_last_error().is_empty());

    // Cloth scene exports + error paths.
    let cs = physics_new_cloth_scene(0);
    assert_ne!(cs, 0);
    assert_eq!(physics_set_wind(cs, 2.0), OK);
    assert_eq!(physics_set_wind(cs, f64::NAN), -2);
    assert!(!read_last_error().is_empty());
    assert!(physics_hanging_chain_readout(cs, 0).is_nan());
    assert!(physics_hanging_chain_readout(cs, 1).is_nan());
    assert_eq!(physics_free(cs), OK);
    assert_eq!(physics_new_cloth_scene(99), 0);
    assert!(!read_last_error().is_empty());
    assert_eq!(physics_set_wind(cs, 1.0), ERR_HANDLE);

    let hc = physics_new_cloth_scene(4);
    assert_ne!(hc, 0);
    assert!(physics_hanging_chain_readout(hc, 0).is_nan());
    assert!((physics_hanging_chain_readout(hc, 1) - 1.668_368).abs() < 1e-4);
    assert!(physics_hanging_chain_readout(hc, 99).is_nan());
    assert!(physics_hanging_chain_readout(0, 1).is_nan());
    assert_eq!(physics_free(hc), OK);
    assert!(physics_hanging_chain_readout(hc, 1).is_nan());

    // Core stepping, forces, readouts, assets, and determinism on a pendulum.
    let h = physics_new_pendulum();
    assert_ne!(h, 0);
    assert_eq!(physics_set_integrator(h, 0), OK);
    assert_eq!(physics_set_integrator(h, 1), OK);
    assert_eq!(physics_set_integrator(h, 2), OK);
    assert_eq!(physics_set_integrator(h, 9), -2);
    assert!(read_last_error().contains("invalid integrator"));
    assert_eq!(physics_set_integrator(h, 0), OK);

    assert_eq!(physics_set_time_scale(h, 0.5), OK);
    assert_eq!(physics_set_time_scale(0, 0.5), OK);
    assert_eq!(physics_set_pendulum_angle(h, 5.0), OK);
    assert_eq!(physics_set_pendulum_angle(h, 90.0), OK);
    assert_eq!(physics_set_pendulum_angle(h, f64::NAN), -2);
    assert!(read_last_error().contains("pendulum angle"));
    let cr = physics_new_cradle();
    assert_ne!(cr, 0);
    assert_eq!(physics_set_cradle_speed(cr, 60.0), OK);
    assert_eq!(physics_set_cradle_speed(cr, 0.0), -2);
    assert_eq!(physics_set_cradle_speed(cr, -1.0), -2);
    assert_eq!(physics_set_cradle_speed(cr, f64::INFINITY), -2);
    assert!(read_last_error().contains("cradle speed"));
    assert_eq!(physics_free(cr), OK);
    assert_eq!(physics_set_cradle_speed(cr, 10.0), ERR_HANDLE);
    assert_eq!(physics_set_restitution(h, 0.7), OK);
    assert_eq!(physics_set_friction(h, 0.3), OK);
    assert_eq!(physics_set_camera(h, 30.0, 20.0, 12.0), OK);
    assert_eq!(physics_push(h, 1, 2.0, 0.0, 0.0), OK);
    assert_eq!(physics_advance(h, 0.016), OK);
    assert_eq!(physics_advance(h, -1.0), -2);
    assert!(read_last_error().contains("invalid time step"));

    assert!(physics_time(h) > 0.0);
    assert!(physics_step_time_ms(h) >= 0.0);
    assert_eq!(physics_particle_count(h), 2);
    assert!(physics_momentum(h) > 0.0);
    let rptr = physics_results_ptr(h);
    assert!(!rptr.is_null());
    let energies = unsafe { core::slice::from_raw_parts(rptr, 4) };
    assert!(energies[3].is_finite());
    let pptr = physics_positions_ptr(h);
    assert!(!pptr.is_null());
    let pos = unsafe { core::slice::from_raw_parts(pptr, 6) };
    assert!(pos.iter().all(|v| v.is_finite()));

    // Encode + mesh & texture queries (valid + OOB error status + last_error).
    assert!(physics_encode(h, 320, 200) > 2);
    assert!(!physics_commands_ptr(h).is_null());
    let mc = physics_mesh_count(h);
    assert!(mc > 0);
    assert!(!physics_mesh_vertices_ptr(h, 0).is_null());
    assert!(physics_mesh_vertices_len(h, 0) > 0);
    assert!(!physics_mesh_indices_ptr(h, 0).is_null());
    assert!(physics_mesh_indices_len(h, 0) > 0);
    assert!(!physics_mesh_surface_ptr(h, 0).is_null());
    assert!(physics_mesh_surface_len(h, 0) >= 0);

    let oob_m = mc as u32 + 5;
    assert!(physics_mesh_vertices_ptr(h, oob_m).is_null());
    assert!(read_last_error().contains("index out of bounds"));
    assert_eq!(physics_mesh_vertices_len(h, oob_m), 0);
    assert!(physics_mesh_indices_ptr(h, oob_m).is_null());
    assert_eq!(physics_mesh_indices_len(h, oob_m), 0);
    assert!(physics_mesh_surface_ptr(h, oob_m).is_null());
    assert_eq!(physics_mesh_surface_len(h, oob_m), 0);

    let tc = physics_texture_count(h);
    assert!(tc > 0);
    let tw = physics_texture_width(h, 0);
    let th = physics_texture_height(h, 0);
    assert!(tw > 0 && th > 0);
    let srgb = physics_texture_srgb(h, 0);
    assert!(srgb == 0 || srgb == 1);
    assert!(!physics_texture_pixels_ptr(h, 0).is_null());
    assert_eq!(physics_texture_pixels_len(h, 0), tw * th * 4);

    let oob_t = tc as u32 + 5;
    assert_eq!(physics_texture_width(h, oob_t), -1);
    assert_eq!(physics_texture_height(h, oob_t), -1);
    assert_eq!(physics_texture_srgb(h, oob_t), -1);
    assert!(physics_texture_pixels_ptr(h, oob_t).is_null());
    assert_eq!(physics_texture_pixels_len(h, oob_t), -1);
    assert!(read_last_error().contains("index out of bounds"));

    // Determinism exports.
    let fp = physics_fingerprint(h);
    assert_ne!(fp, 0);
    assert_eq!(physics_fingerprint(0), 0);
    assert_eq!(physics_fingerprint(999_999), 0);
    let dp1 = physics_det_probe(0, 3, 20);
    let dp2 = physics_det_probe(0, 3, 20);
    assert_ne!(dp1, 0);
    assert_eq!(dp1, dp2);
    assert_eq!(physics_det_replay(0, 3, 10, 10), dp1);

    // Freed-handle error checks for every core/asset/preset-setter export.
    assert_eq!(physics_free(h), OK);
    assert_eq!(physics_free(h), ERR_HANDLE);
    assert_eq!(physics_set_integrator(h, 0), ERR_HANDLE);
    assert_eq!(physics_push(h, 0, 1.0, 0.0, 0.0), ERR_HANDLE);
    assert_eq!(physics_advance(h, 0.01), ERR_HANDLE);
    assert_eq!(physics_encode(h, 100, 100), ERR_HANDLE);
    assert!(physics_commands_ptr(h).is_null());
    assert_eq!(physics_mesh_count(h), ERR_HANDLE);
    assert!(physics_mesh_vertices_ptr(h, 0).is_null());
    assert_eq!(physics_mesh_vertices_len(h, 0), 0);
    assert!(physics_mesh_indices_ptr(h, 0).is_null());
    assert_eq!(physics_mesh_indices_len(h, 0), 0);
    assert!(physics_mesh_surface_ptr(h, 0).is_null());
    assert_eq!(physics_mesh_surface_len(h, 0), 0);
    assert_eq!(physics_texture_count(h), ERR_HANDLE);
    assert_eq!(physics_texture_width(h, 0), ERR_HANDLE);
    assert_eq!(physics_texture_height(h, 0), ERR_HANDLE);
    assert_eq!(physics_texture_srgb(h, 0), ERR_HANDLE);
    assert!(physics_texture_pixels_ptr(h, 0).is_null());
    assert_eq!(physics_texture_pixels_len(h, 0), ERR_HANDLE);
    assert_eq!(physics_set_camera(h, 0.0, 0.0, 10.0), ERR_HANDLE);
    assert!(physics_results_ptr(h).is_null());
    assert_eq!(physics_time(h), 0.0);
    assert_eq!(physics_step_time_ms(h), 0.0);
    assert_eq!(physics_particle_count(h), 0);
    assert!(physics_positions_ptr(h).is_null());
    assert_eq!(physics_momentum(h), 0.0);
    assert_eq!(physics_set_restitution(h, 0.5), ERR_HANDLE);
    assert_eq!(physics_set_friction(h, 0.5), ERR_HANDLE);
    assert_eq!(physics_set_driven_oscillator_omega(h, 1.0), ERR_HANDLE);
    assert_eq!(physics_set_driven_oscillator_c(h, 0.1), ERR_HANDLE);
    assert_eq!(physics_set_pendulum_angle(h, 45.0), ERR_HANDLE);
    assert_eq!(physics_set_cradle_speed(h, 5.0), ERR_HANDLE);
    assert!(physics_tennis_racket_readout(h, 0).is_nan());
    assert!(physics_tennis_racket_readout(0, 1).is_nan());
    assert!(read_last_error().contains("invalid handle"));

    let tr = physics_new_tennis_racket();
    assert_ne!(tr, 0);
    assert!(physics_tennis_racket_readout(tr, 0).is_nan());
    assert!((physics_tennis_racket_readout(tr, 1) - 1.603897).abs() < 1e-4);
    assert!(physics_tennis_racket_readout(tr, 99).is_nan());
    assert_eq!(physics_free(tr), OK);
}

/// Breakage and Granular submodule exports succeed with valid handles and
/// return error statuses, null pointers, NaN readouts, and diagnostic messages
/// on invalid handles, unknown presets/floors/materials, and OOB indices.
#[test]
fn breakage_and_granular_exports_behaviour_and_errors() {
    // --- Breakage (24 exports) ---
    let b = physics_breakage_new();
    assert_ne!(b, 0);
    let b_cfg = physics_breakage_new_with(4, 1, 1.5, 42, 10);
    assert_ne!(b_cfg, 0);
    assert!(physics_breakage_encode(b_cfg, 160, 120) > 2);
    assert_eq!(physics_breakage_free(b_cfg), OK);
    assert_eq!(physics_breakage_new_with(99, -1, -1.0, 0, -1), 0);
    assert!(read_last_error().contains("unknown breakage preset"));
    assert_eq!(physics_breakage_new_with(0, 99, -1.0, 0, -1), 0);
    assert!(read_last_error().contains("unknown breakage floor"));
    assert_eq!(physics_breakage_preset(b, 0), OK);
    assert_eq!(physics_breakage_preset(b, 99), -2);
    assert!(read_last_error().contains("unknown breakage preset"));
    assert_eq!(physics_breakage_set_height(b, 1.5), OK);
    assert_eq!(physics_breakage_set_floor(b, 0), OK);
    assert_eq!(physics_breakage_set_floor(b, 99), -2);
    assert!(read_last_error().contains("unknown breakage floor"));
    assert_eq!(physics_breakage_set_seed(b, 42), OK);
    assert_eq!(physics_breakage_drop(b), OK);
    assert_eq!(physics_breakage_seek(b, 5), OK);
    assert!(physics_breakage_frame(b, 1.0 / 60.0) >= 0);
    assert_eq!(physics_breakage_pause(b, 1), OK);
    assert_eq!(physics_breakage_pause(b, 0), OK);
    assert_eq!(physics_breakage_orbit(b, 0.2, 0.1), OK);
    assert_eq!(physics_breakage_zoom(b, 1.05), OK);
    let idle = physics_breakage_idle(b, 160, 120);
    assert!(idle == 0 || idle == 1);
    assert!(physics_breakage_readout(b, 0).is_finite());
    assert!(physics_breakage_readout(b, 999).is_nan());
    let b_lo = physics_breakage_hash_lo(b);
    let b_hi = physics_breakage_hash_hi(b);
    assert_eq!(physics_breakage_hash_lo(b), b_lo);
    assert_eq!(physics_breakage_hash_hi(b), b_hi);
    assert_ne!(b_lo | b_hi, 0);
    assert!(physics_breakage_encode(b, 160, 120) > 2);
    assert!(!physics_breakage_commands_ptr(b).is_null());
    let bmc = physics_breakage_mesh_count(b);
    assert!(bmc > 0);
    assert!(!physics_breakage_mesh_vertices_ptr(b, 0).is_null());
    assert!(physics_breakage_mesh_vertices_len(b, 0) > 0);
    assert!(!physics_breakage_mesh_indices_ptr(b, 0).is_null());
    assert!(physics_breakage_mesh_indices_len(b, 0) > 0);
    assert!(physics_breakage_mesh_vertices_ptr(b, bmc as u32 + 5).is_null());
    assert_eq!(physics_breakage_mesh_vertices_len(b, bmc as u32 + 5), 0);
    assert!(physics_breakage_mesh_indices_ptr(b, bmc as u32 + 5).is_null());
    assert_eq!(physics_breakage_mesh_indices_len(b, bmc as u32 + 5), 0);

    assert_eq!(physics_breakage_free(b), OK);
    assert_eq!(physics_breakage_free(b), ERR_HANDLE);
    assert_eq!(physics_breakage_preset(b, 0), ERR_HANDLE);
    assert_eq!(physics_breakage_set_height(b, 1.0), ERR_HANDLE);
    assert_eq!(physics_breakage_set_floor(b, 0), ERR_HANDLE);
    assert_eq!(physics_breakage_set_seed(b, 1), ERR_HANDLE);
    assert_eq!(physics_breakage_drop(b), ERR_HANDLE);
    assert_eq!(physics_breakage_seek(b, 1), ERR_HANDLE);
    assert_eq!(physics_breakage_frame(b, 0.016), ERR_HANDLE);
    assert_eq!(physics_breakage_pause(b, 1), ERR_HANDLE);
    assert_eq!(physics_breakage_orbit(b, 0.1, 0.1), ERR_HANDLE);
    assert_eq!(physics_breakage_zoom(b, 1.0), ERR_HANDLE);
    assert_eq!(physics_breakage_idle(b, 100, 100), ERR_HANDLE);
    assert!(physics_breakage_readout(b, 0).is_nan());
    assert_eq!(physics_breakage_hash_lo(b), 0);
    assert_eq!(physics_breakage_hash_hi(b), 0);
    assert_eq!(physics_breakage_encode(b, 100, 100), ERR_HANDLE);
    assert!(physics_breakage_commands_ptr(b).is_null());
    assert_eq!(physics_breakage_mesh_count(b), ERR_HANDLE);
    assert!(physics_breakage_mesh_vertices_ptr(b, 0).is_null());
    assert_eq!(physics_breakage_mesh_vertices_len(b, 0), ERR_HANDLE);
    assert!(physics_breakage_mesh_indices_ptr(b, 0).is_null());
    assert_eq!(physics_breakage_mesh_indices_len(b, 0), ERR_HANDLE);
    assert!(read_last_error().contains("invalid breakage handle"));

    // --- Granular (23 exports) ---
    let g = physics_granular_new();
    assert_ne!(g, 0);
    assert_eq!(physics_granular_preset(g, 0), OK);
    assert_eq!(physics_granular_preset(g, 99), -2);
    assert!(read_last_error().contains("unknown granular preset"));
    assert_eq!(physics_granular_set_material(g, 0), OK);
    assert_eq!(physics_granular_set_material(g, 99), -2);
    assert_eq!(physics_granular_set_moisture(g, 0.25), OK);
    assert_eq!(physics_granular_walk(g, 0.5, 0.0), OK);
    assert_eq!(physics_granular_reset(g), OK);
    assert_eq!(physics_granular_seek(g, 2), OK);
    assert!(physics_granular_frame(g, 1.0 / 60.0) >= 0);
    assert_eq!(physics_granular_pause(g, 1), OK);
    assert_eq!(physics_granular_pause(g, 0), OK);
    assert_eq!(physics_granular_orbit(g, 0.1, 0.1), OK);
    assert_eq!(physics_granular_zoom(g, 1.05), OK);
    let gidle = physics_granular_idle(g, 160, 120);
    assert!(gidle == 0 || gidle == 1);
    assert!(physics_granular_readout(g, 0).is_finite());
    assert!(physics_granular_readout(g, 999).is_nan());
    let g_lo = physics_granular_hash_lo(g);
    let g_hi = physics_granular_hash_hi(g);
    assert_eq!(physics_granular_hash_lo(g), g_lo);
    assert_eq!(physics_granular_hash_hi(g), g_hi);
    assert_ne!(g_lo | g_hi, 0);
    assert!(physics_granular_encode(g, 160, 120) > 2);
    assert!(!physics_granular_commands_ptr(g).is_null());
    let gmc = physics_granular_mesh_count(g);
    assert!(gmc > 0);
    assert!(!physics_granular_mesh_vertices_ptr(g, 0).is_null());
    assert!(physics_granular_mesh_vertices_len(g, 0) > 0);
    assert!(!physics_granular_mesh_indices_ptr(g, 0).is_null());
    assert!(physics_granular_mesh_indices_len(g, 0) > 0);
    assert!(physics_granular_mesh_vertices_ptr(g, gmc as u32 + 5).is_null());
    assert_eq!(physics_granular_mesh_vertices_len(g, gmc as u32 + 5), 0);
    assert!(physics_granular_mesh_indices_ptr(g, gmc as u32 + 5).is_null());
    assert_eq!(physics_granular_mesh_indices_len(g, gmc as u32 + 5), 0);

    assert_eq!(physics_granular_free(g), OK);
    assert_eq!(physics_granular_free(g), ERR_HANDLE);
    assert_eq!(physics_granular_preset(g, 0), ERR_HANDLE);
    assert_eq!(physics_granular_set_material(g, 0), ERR_HANDLE);
    assert_eq!(physics_granular_set_moisture(g, 0.1), ERR_HANDLE);
    assert_eq!(physics_granular_walk(g, 0.1, 0.1), ERR_HANDLE);
    assert_eq!(physics_granular_reset(g), ERR_HANDLE);
    assert_eq!(physics_granular_seek(g, 1), ERR_HANDLE);
    assert_eq!(physics_granular_frame(g, 0.016), ERR_HANDLE);
    assert_eq!(physics_granular_pause(g, 1), ERR_HANDLE);
    assert_eq!(physics_granular_orbit(g, 0.1, 0.1), ERR_HANDLE);
    assert_eq!(physics_granular_zoom(g, 1.0), ERR_HANDLE);
    assert_eq!(physics_granular_idle(g, 100, 100), ERR_HANDLE);
    assert!(physics_granular_readout(g, 0).is_nan());
    assert_eq!(physics_granular_hash_lo(g), 0);
    assert_eq!(physics_granular_hash_hi(g), 0);
    assert_eq!(physics_granular_encode(g, 100, 100), ERR_HANDLE);
    assert!(physics_granular_commands_ptr(g).is_null());
    assert_eq!(physics_granular_mesh_count(g), ERR_HANDLE);
    assert!(physics_granular_mesh_vertices_ptr(g, 0).is_null());
    assert_eq!(physics_granular_mesh_vertices_len(g, 0), ERR_HANDLE);
    assert!(physics_granular_mesh_indices_ptr(g, 0).is_null());
    assert_eq!(physics_granular_mesh_indices_len(g, 0), ERR_HANDLE);
    assert!(read_last_error().contains("invalid granular handle"));
}

/// Hands, Mechanisms, Smooth, and Softbody submodule exports succeed on live
/// handles and return error statuses, null pointers, NaN readouts, and error
/// messages on bad handles, unknown presets/actions/switches, and OOB indices.
#[test]
fn hands_mechanisms_smooth_and_softbody_exports() {
    // --- Hands (20 exports) ---
    let h = physics_hands_new();
    assert_ne!(h, 0);
    assert_eq!(physics_hands_preset(h, 0), OK);
    assert_eq!(physics_hands_preset(h, 99), -2);
    assert!(physics_hands_frame(h, 1.0 / 60.0) >= 0);
    assert!(physics_hands_pointer_down(h, 80.0, 60.0, 160.0, 120.0) >= 0);
    assert_eq!(physics_hands_pointer_move(h, 90.0, 60.0, 160.0, 120.0), OK);
    assert_eq!(physics_hands_push(h, 0.1), OK);
    assert_eq!(physics_hands_tilt(h, 0.05), OK);
    assert_eq!(physics_hands_precision(h, 1), OK);
    assert_eq!(physics_hands_pointer_up(h), OK);
    assert_eq!(physics_hands_pause(h, 1), OK);
    assert_eq!(physics_hands_pause(h, 0), OK);
    let hidle = physics_hands_idle(h, 160, 120);
    assert!(hidle == 0 || hidle == 1);
    assert!(physics_hands_readout(h, 0).is_finite());
    assert!(physics_hands_readout(h, 999).is_nan());
    assert!(physics_hands_encode(h, 160, 120) > 2);
    assert!(!physics_hands_commands_ptr(h).is_null());
    let hmc = physics_hands_mesh_count(h);
    assert!(hmc > 0);
    assert!(!physics_hands_mesh_vertices_ptr(h, 0).is_null());
    assert!(physics_hands_mesh_vertices_len(h, 0) > 0);
    assert!(!physics_hands_mesh_indices_ptr(h, 0).is_null());
    assert!(physics_hands_mesh_indices_len(h, 0) > 0);
    assert!(physics_hands_mesh_vertices_ptr(h, hmc as u32 + 5).is_null());
    assert_eq!(physics_hands_mesh_vertices_len(h, hmc as u32 + 5), 0);
    assert!(physics_hands_mesh_indices_ptr(h, hmc as u32 + 5).is_null());
    assert_eq!(physics_hands_mesh_indices_len(h, hmc as u32 + 5), 0);

    assert_eq!(physics_hands_free(h), OK);
    assert_eq!(physics_hands_free(h), ERR_HANDLE);
    assert_eq!(physics_hands_frame(h, 0.016), ERR_HANDLE);
    assert_eq!(
        physics_hands_pointer_down(h, 0.0, 0.0, 100.0, 100.0),
        ERR_HANDLE
    );
    assert_eq!(
        physics_hands_pointer_move(h, 0.0, 0.0, 100.0, 100.0),
        ERR_HANDLE
    );
    assert_eq!(physics_hands_pointer_up(h), ERR_HANDLE);
    assert_eq!(physics_hands_push(h, 0.1), ERR_HANDLE);
    assert_eq!(physics_hands_tilt(h, 0.1), ERR_HANDLE);
    assert_eq!(physics_hands_precision(h, 1), ERR_HANDLE);
    assert_eq!(physics_hands_preset(h, 0), ERR_HANDLE);
    assert_eq!(physics_hands_pause(h, 1), ERR_HANDLE);
    assert_eq!(physics_hands_idle(h, 100, 100), ERR_HANDLE);
    assert!(physics_hands_readout(h, 0).is_nan());
    assert_eq!(physics_hands_encode(h, 100, 100), ERR_HANDLE);
    assert!(physics_hands_commands_ptr(h).is_null());
    assert_eq!(physics_hands_mesh_count(h), ERR_HANDLE);
    assert!(physics_hands_mesh_vertices_ptr(h, 0).is_null());
    assert_eq!(physics_hands_mesh_vertices_len(h, 0), ERR_HANDLE);
    assert!(physics_hands_mesh_indices_ptr(h, 0).is_null());
    assert_eq!(physics_hands_mesh_indices_len(h, 0), ERR_HANDLE);
    assert!(!read_last_error().is_empty());

    // --- Mechanisms (15 exports) ---
    let m = physics_mech_new();
    assert_ne!(m, 0);
    assert_eq!(physics_mech_preset(m, 0), OK);
    assert_eq!(physics_mech_preset(m, 99), -2);
    assert_eq!(physics_mech_act(m, 0), OK);
    assert_eq!(physics_mech_act(m, 99), -2);
    assert!(physics_mech_frame(m, 1.0 / 60.0) >= 0);
    assert_eq!(physics_mech_pause(m, 1), OK);
    assert_eq!(physics_mech_pause(m, 0), OK);
    let midle = physics_mech_idle(m, 160, 120);
    assert!(midle == 0 || midle == 1);
    assert!(physics_mech_readout(m, 0).is_finite());
    assert!(physics_mech_readout(m, 999).is_nan());
    assert!(physics_mech_encode(m, 160, 120) > 2);
    assert!(!physics_mech_commands_ptr(m).is_null());
    let mmc = physics_mech_mesh_count(m);
    assert!(mmc > 0);
    assert!(!physics_mech_mesh_vertices_ptr(m, 0).is_null());
    assert!(physics_mech_mesh_vertices_len(m, 0) > 0);
    assert!(!physics_mech_mesh_indices_ptr(m, 0).is_null());
    assert!(physics_mech_mesh_indices_len(m, 0) > 0);
    assert!(physics_mech_mesh_vertices_ptr(m, mmc as u32 + 5).is_null());
    assert_eq!(physics_mech_mesh_vertices_len(m, mmc as u32 + 5), 0);
    assert!(physics_mech_mesh_indices_ptr(m, mmc as u32 + 5).is_null());
    assert_eq!(physics_mech_mesh_indices_len(m, mmc as u32 + 5), 0);

    assert_eq!(physics_mech_free(m), OK);
    assert_eq!(physics_mech_free(m), ERR_HANDLE);
    assert_eq!(physics_mech_frame(m, 0.016), ERR_HANDLE);
    assert_eq!(physics_mech_act(m, 0), ERR_HANDLE);
    assert_eq!(physics_mech_preset(m, 0), ERR_HANDLE);
    assert_eq!(physics_mech_pause(m, 1), ERR_HANDLE);
    assert_eq!(physics_mech_idle(m, 100, 100), ERR_HANDLE);
    assert!(physics_mech_readout(m, 0).is_nan());
    assert_eq!(physics_mech_encode(m, 100, 100), ERR_HANDLE);
    assert!(physics_mech_commands_ptr(m).is_null());
    assert_eq!(physics_mech_mesh_count(m), ERR_HANDLE);
    assert!(physics_mech_mesh_vertices_ptr(m, 0).is_null());
    assert_eq!(physics_mech_mesh_vertices_len(m, 0), ERR_HANDLE);
    assert!(physics_mech_mesh_indices_ptr(m, 0).is_null());
    assert_eq!(physics_mech_mesh_indices_len(m, 0), ERR_HANDLE);

    // --- Smooth (14 exports) ---
    let sm = physics_smooth_new();
    assert_ne!(sm, 0);
    assert!(physics_smooth_frame(sm, 1.0 / 60.0) >= 0);
    let sidle = physics_smooth_idle(sm, 160, 120);
    assert!(sidle == 0 || sidle == 1);
    assert_eq!(physics_smooth_set(sm, 0, 1), OK);
    assert_eq!(physics_smooth_set(sm, 99, 1), -2);
    assert!(read_last_error().contains("unknown switch"));
    assert_eq!(physics_smooth_set_render_scale(sm, 0.75), OK);
    assert!(physics_smooth_encode(sm, 160, 120) > 2);
    assert!(!physics_smooth_commands_ptr(sm).is_null());
    let smc = physics_smooth_mesh_count(sm);
    assert!(smc > 0);
    assert!(!physics_smooth_mesh_vertices_ptr(sm, 0).is_null());
    assert!(physics_smooth_mesh_vertices_len(sm, 0) > 0);
    assert!(!physics_smooth_mesh_indices_ptr(sm, 0).is_null());
    assert!(physics_smooth_mesh_indices_len(sm, 0) > 0);
    assert!(physics_smooth_mesh_vertices_ptr(sm, smc as u32 + 5).is_null());
    assert_eq!(physics_smooth_mesh_vertices_len(sm, smc as u32 + 5), 0);
    assert!(physics_smooth_mesh_indices_ptr(sm, smc as u32 + 5).is_null());
    assert_eq!(physics_smooth_mesh_indices_len(sm, smc as u32 + 5), 0);
    assert!(physics_smooth_readout(sm, 0).is_finite());
    assert!(physics_smooth_readout(sm, 999).is_nan());

    assert_eq!(physics_smooth_free(sm), OK);
    assert_eq!(physics_smooth_free(sm), ERR_HANDLE);
    assert_eq!(physics_smooth_frame(sm, 0.016), ERR_HANDLE);
    assert_eq!(physics_smooth_idle(sm, 100, 100), ERR_HANDLE);
    assert_eq!(physics_smooth_set(sm, 0, 1), ERR_HANDLE);
    assert_eq!(physics_smooth_set_render_scale(sm, 0.5), ERR_HANDLE);
    assert_eq!(physics_smooth_encode(sm, 100, 100), ERR_HANDLE);
    assert!(physics_smooth_commands_ptr(sm).is_null());
    assert_eq!(physics_smooth_mesh_count(sm), ERR_HANDLE);
    assert!(physics_smooth_mesh_vertices_ptr(sm, 0).is_null());
    assert_eq!(physics_smooth_mesh_vertices_len(sm, 0), ERR_HANDLE);
    assert!(physics_smooth_mesh_indices_ptr(sm, 0).is_null());
    assert_eq!(physics_smooth_mesh_indices_len(sm, 0), ERR_HANDLE);
    assert!(physics_smooth_readout(sm, 0).is_nan());

    // --- Softbody (19 exports) ---
    let sb = physics_softbody_new();
    assert_ne!(sb, 0);
    assert_eq!(physics_softbody_preset(sb, 0), OK);
    assert_eq!(physics_softbody_preset(sb, 99), -2);
    assert!(read_last_error().contains("unknown soft body preset"));
    assert!(physics_softbody_frame(sb, 1.0 / 60.0) >= 0);
    assert_eq!(physics_softbody_pause(sb, 1), OK);
    assert_eq!(physics_softbody_pause(sb, 0), OK);
    assert_eq!(physics_softbody_press(sb, 1), OK);
    assert_eq!(physics_softbody_press(sb, 0), OK);
    assert_eq!(physics_softbody_orbit(sb, 0.1, 0.1), OK);
    assert_eq!(physics_softbody_zoom(sb, 1.05), OK);
    let sbidle = physics_softbody_idle(sb, 160, 120);
    assert!(sbidle == 0 || sbidle == 1);
    assert!(physics_softbody_readout(sb, 0).is_finite());
    assert!(physics_softbody_readout(sb, 999).is_nan());
    let sb_lo = physics_softbody_hash_lo(sb);
    let sb_hi = physics_softbody_hash_hi(sb);
    assert_eq!(physics_softbody_hash_lo(sb), sb_lo);
    assert_eq!(physics_softbody_hash_hi(sb), sb_hi);
    assert_ne!(sb_lo | sb_hi, 0);
    assert!(physics_softbody_encode(sb, 160, 120) > 2);
    assert!(!physics_softbody_commands_ptr(sb).is_null());
    let sbmc = physics_softbody_mesh_count(sb);
    assert!(sbmc > 0);
    assert!(!physics_softbody_mesh_vertices_ptr(sb, 0).is_null());
    assert!(physics_softbody_mesh_vertices_len(sb, 0) > 0);
    assert!(!physics_softbody_mesh_indices_ptr(sb, 0).is_null());
    assert!(physics_softbody_mesh_indices_len(sb, 0) > 0);
    assert!(physics_softbody_mesh_vertices_ptr(sb, sbmc as u32 + 5).is_null());
    assert_eq!(physics_softbody_mesh_vertices_len(sb, sbmc as u32 + 5), 0);
    assert!(physics_softbody_mesh_indices_ptr(sb, sbmc as u32 + 5).is_null());
    assert_eq!(physics_softbody_mesh_indices_len(sb, sbmc as u32 + 5), 0);

    assert_eq!(physics_softbody_free(sb), OK);
    assert_eq!(physics_softbody_free(sb), ERR_HANDLE);
    assert_eq!(physics_softbody_preset(sb, 0), ERR_HANDLE);
    assert_eq!(physics_softbody_frame(sb, 0.016), ERR_HANDLE);
    assert_eq!(physics_softbody_pause(sb, 1), ERR_HANDLE);
    assert_eq!(physics_softbody_press(sb, 1), ERR_HANDLE);
    assert_eq!(physics_softbody_orbit(sb, 0.1, 0.1), ERR_HANDLE);
    assert_eq!(physics_softbody_zoom(sb, 1.0), ERR_HANDLE);
    assert_eq!(physics_softbody_idle(sb, 100, 100), ERR_HANDLE);
    assert!(physics_softbody_readout(sb, 0).is_nan());
    assert_eq!(physics_softbody_hash_lo(sb), 0);
    assert_eq!(physics_softbody_hash_hi(sb), 0);
    assert_eq!(physics_softbody_encode(sb, 100, 100), ERR_HANDLE);
    assert!(physics_softbody_commands_ptr(sb).is_null());
    assert_eq!(physics_softbody_mesh_count(sb), ERR_HANDLE);
    assert!(physics_softbody_mesh_vertices_ptr(sb, 0).is_null());
    assert_eq!(physics_softbody_mesh_vertices_len(sb, 0), ERR_HANDLE);
    assert!(physics_softbody_mesh_indices_ptr(sb, 0).is_null());
    assert_eq!(physics_softbody_mesh_indices_len(sb, 0), ERR_HANDLE);
    assert!(read_last_error().contains("invalid softbody handle"));
}
