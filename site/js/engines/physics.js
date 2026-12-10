// physics.js — the browser API for simbiguity's physics engine.
//
//   import { loadPhysics } from "./engines/physics.js";
//   const physics = await loadPhysics("./simbiguity_physics_wasm.wasm");
//   const world = physics.World.create("box_drop");
//   world.step(1 / 60);              // one fixed step, in seconds
//   const words = world.encode(800, 600);  // a frame for WebGL2Executor
//   world.free();
//
// Everything is computed in Rust (crates/simbiguity-physics-wasm). This file
// only names the calls; see site/docs/browser-api.md for the conventions.

import { bridgeFromExports, loadBridge } from "./bridge.js";

/** The export prefix of this bridge. */
export const ENGINE = "physics";

/** The browser API version this module speaks (`physics_abi_version`). */
export const ABI_VERSION = 1;

/** Every export of simbiguity_physics_wasm.wasm; checked when it loads. */
export const EXPORTS = Object.freeze([
  "physics_abi_version", "physics_advance", "physics_breakage_commands_ptr",
  "physics_breakage_drop", "physics_breakage_encode", "physics_breakage_frame",
  "physics_breakage_free", "physics_breakage_hash_hi", "physics_breakage_hash_lo",
  "physics_breakage_idle", "physics_breakage_mesh_count", "physics_breakage_mesh_indices_len",
  "physics_breakage_mesh_indices_ptr", "physics_breakage_mesh_vertices_len",
  "physics_breakage_mesh_vertices_ptr", "physics_breakage_new", "physics_breakage_orbit",
  "physics_breakage_pause", "physics_breakage_preset", "physics_breakage_readout",
  "physics_breakage_seek", "physics_breakage_set_floor", "physics_breakage_set_height",
  "physics_breakage_set_seed", "physics_breakage_zoom", "physics_commands_ptr", "physics_encode",
  "physics_free", "physics_granular_commands_ptr", "physics_granular_encode",
  "physics_granular_frame", "physics_granular_free", "physics_granular_hash_hi",
  "physics_granular_hash_lo", "physics_granular_idle", "physics_granular_mesh_count",
  "physics_granular_mesh_indices_len", "physics_granular_mesh_indices_ptr",
  "physics_granular_mesh_vertices_len", "physics_granular_mesh_vertices_ptr",
  "physics_granular_new", "physics_granular_orbit", "physics_granular_pause",
  "physics_granular_preset", "physics_granular_readout", "physics_granular_reset",
  "physics_granular_seek", "physics_granular_set_material", "physics_granular_set_moisture",
  "physics_granular_walk", "physics_granular_zoom", "physics_hands_commands_ptr", "physics_hands_encode", "physics_hands_frame",
  "physics_hands_free", "physics_hands_idle", "physics_hands_mesh_count",
  "physics_hands_mesh_indices_len", "physics_hands_mesh_indices_ptr",
  "physics_hands_mesh_vertices_len", "physics_hands_mesh_vertices_ptr", "physics_hands_new",
  "physics_hands_pause", "physics_hands_pointer_down", "physics_hands_pointer_move",
  "physics_hands_pointer_up", "physics_hands_precision", "physics_hands_preset",
  "physics_hands_push", "physics_hands_readout", "physics_hands_tilt",
  "physics_last_error_len", "physics_last_error_ptr",
  "physics_mech_act", "physics_mech_commands_ptr", "physics_mech_encode", "physics_mech_frame",
  "physics_mech_free", "physics_mech_idle", "physics_mech_mesh_count",
  "physics_mech_mesh_indices_len", "physics_mech_mesh_indices_ptr",
  "physics_mech_mesh_vertices_len", "physics_mech_mesh_vertices_ptr", "physics_mech_new",
  "physics_mech_pause", "physics_mech_preset", "physics_mech_readout", "physics_mesh_count",
  "physics_mesh_indices_len", "physics_mesh_indices_ptr", "physics_mesh_surface_len",
  "physics_mesh_surface_ptr", "physics_mesh_vertices_len", "physics_mesh_vertices_ptr",
  "physics_momentum", "physics_new_ball_pit", "physics_new_binary",
  "physics_new_box_drop", "physics_new_chain", "physics_new_cloth", "physics_new_cloth_scene",
  "physics_new_cradle", "physics_new_double_pendulum", "physics_new_driven_oscillator",
  "physics_new_figure_eight", "physics_new_orbit", "physics_new_pendulum",
  "physics_new_projectile", "physics_new_rolling_ramp", "physics_new_sliding_block",
  "physics_new_spring_mass", "physics_new_tennis_racket", "physics_particle_count",
  "physics_positions_ptr", "physics_push", "physics_results_ptr", "physics_set_camera",
  "physics_set_driven_oscillator_c", "physics_set_driven_oscillator_omega", "physics_set_friction",
  "physics_set_integrator", "physics_set_restitution", "physics_set_time_scale",
  "physics_set_wind", "physics_smooth_commands_ptr", "physics_smooth_encode",
  "physics_smooth_frame", "physics_smooth_free", "physics_smooth_idle",
  "physics_smooth_mesh_count", "physics_smooth_mesh_indices_len",
  "physics_smooth_mesh_indices_ptr", "physics_smooth_mesh_vertices_len",
  "physics_smooth_mesh_vertices_ptr", "physics_smooth_new", "physics_smooth_readout",
  "physics_smooth_set", "physics_softbody_commands_ptr", "physics_softbody_encode",
  "physics_softbody_frame", "physics_softbody_free", "physics_softbody_hash_hi",
  "physics_softbody_hash_lo", "physics_softbody_idle", "physics_softbody_mesh_count",
  "physics_softbody_mesh_indices_len", "physics_softbody_mesh_indices_ptr",
  "physics_softbody_mesh_vertices_len", "physics_softbody_mesh_vertices_ptr",
  "physics_softbody_new", "physics_softbody_orbit", "physics_softbody_pause",
  "physics_softbody_preset", "physics_softbody_press", "physics_softbody_readout",
  "physics_softbody_zoom", "physics_step_time_ms", "physics_texture_count",
  "physics_texture_height", "physics_texture_pixels_len", "physics_texture_pixels_ptr",
  "physics_texture_srgb", "physics_texture_width", "physics_time",
]);

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Ready-made worlds, by name. Each maps to one `physics_new_*` export that
 * takes no arguments.
 */
export const PRESETS = Object.freeze({
  pendulum: "physics_new_pendulum",
  spring_mass: "physics_new_spring_mass",
  projectile: "physics_new_projectile",
  chain: "physics_new_chain",
  cradle: "physics_new_cradle",
  orbit: "physics_new_orbit",
  binary: "physics_new_binary",
  figure_eight: "physics_new_figure_eight",
  sliding_block: "physics_new_sliding_block",
  tennis_racket: "physics_new_tennis_racket",
  rolling_ramp: "physics_new_rolling_ramp",
  box_drop: "physics_new_box_drop",
});

/** Integrators accepted by `World.setIntegrator`, by the number Rust uses. */
export const Integrator = Object.freeze({ VELOCITY_VERLET: 0, SYMPLECTIC_EULER: 1, EXPLICIT_EULER: 2 });

/**
 * Fetches, instantiates and checks the physics bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 */
export async function loadPhysics(source) {
  return physicsApi(await loadBridge(source, SPEC));
}

/** The same API over exports you instantiated yourself. */
export function physicsFromExports(exports) {
  return physicsApi(bridgeFromExports(exports, SPEC));
}

function physicsApi(bridge) {
  const w = bridge.exports;
  const { check } = bridge;

  /** One physics world living inside WASM. Call `free()` when done with it. */
  class World {
    /** @param {number} handle a handle returned by a `physics_new_*` export */
    constructor(handle) {
      this.handle = handle;
    }

    /**
     * Builds a ready-made world by name (see `PRESETS`).
     * @param {keyof typeof PRESETS} preset
     */
    static create(preset) {
      const fn = PRESETS[preset];
      if (!fn) throw new Error(`unknown physics preset "${preset}"; try one of: ${Object.keys(PRESETS).join(", ")}`);
      return World.#fromHandle(w[fn]());
    }

    /** A pit of `count` balls. */
    static ballPit(count) {
      return World.#fromHandle(w.physics_new_ball_pit(count));
    }

    /** A cloth of `n × n` particles. */
    static cloth(n) {
      return World.#fromHandle(w.physics_new_cloth(n));
    }

    static #fromHandle(handle) {
      if (handle === 0) throw new Error(`physics: ${bridge.lastError()}`);
      return new World(handle);
    }

    /**
     * Advances the world by one step of `dt` seconds. Pass the same fixed
     * `dt` every time (1/60 is typical), never a measured frame time: equal
     * steps are what make two runs bit-identical.
     */
    step(dt) {
      check(w.physics_advance(this.handle, dt));
    }

    /** Pushes particle `index` with force (fx, fy, fz) newtons for the next step. */
    push(index, fx, fy, fz) {
      check(w.physics_push(this.handle, index, fx, fy, fz));
    }

    /** Simulated time, in seconds. */
    get time() {
      return w.physics_time(this.handle);
    }

    /** Total momentum magnitude, kg·m/s. */
    get momentum() {
      return w.physics_momentum(this.handle);
    }

    /** Wall-clock cost of the last `step`, in milliseconds. */
    get stepTimeMs() {
      return w.physics_step_time_ms(this.handle);
    }

    /** How many particles (bodies) the world holds. */
    get particleCount() {
      return check(w.physics_particle_count(this.handle));
    }

    /** Positions as [x0, y0, z0, x1, …] in metres (a fresh copy). */
    positions() {
      const n = this.particleCount;
      return Array.from(bridge.f64(w.physics_positions_ptr(this.handle), n * 3));
    }

    /**
     * Energy readouts in joules, summed over the world's particles (point
     * masses: pendulums, springs, orbits, cloth). Rigid bodies such as the
     * box drop's box are not counted.
     */
    energy() {
      const [kinetic, gravity, spring, total] = bridge.f64(w.physics_results_ptr(this.handle), 4);
      return { kinetic, gravity, spring, total };
    }

    setIntegrator(kind) {
      check(w.physics_set_integrator(this.handle, kind));
    }

    setRestitution(r) {
      check(w.physics_set_restitution(this.handle, r));
    }

    setFriction(mu) {
      check(w.physics_set_friction(this.handle, mu));
    }

    /** Points the view camera: yaw and pitch in degrees, distance in metres. */
    setCamera(yawDeg, pitchDeg, distance) {
      check(w.physics_set_camera(this.handle, yawDeg, pitchDeg, distance));
    }

    /** How many meshes the frame refers to (upload each once). */
    get meshCount() {
      return check(w.physics_mesh_count(this.handle));
    }

    /** Mesh `i`'s interleaved position+normal floats (view into WASM memory). */
    meshVertices(i) {
      return bridge.f32(w.physics_mesh_vertices_ptr(this.handle, i), check(w.physics_mesh_vertices_len(this.handle, i)));
    }

    /** Mesh `i`'s triangle indices (view into WASM memory). */
    meshIndices(i) {
      return bridge.u32(w.physics_mesh_indices_ptr(this.handle, i), check(w.physics_mesh_indices_len(this.handle, i)));
    }

    /**
     * Encodes the current frame as a draw-command buffer for a
     * `width × height` canvas, ready for `WebGL2Executor.execute`.
     */
    encode(width, height) {
      const len = check(w.physics_encode(this.handle, width, height));
      return bridge.u32(w.physics_commands_ptr(this.handle), len);
    }

    /** Releases the world. The handle is invalid afterwards. */
    free() {
      check(w.physics_free(this.handle));
      this.handle = 0;
    }
  }

  return { bridge, World };
}
