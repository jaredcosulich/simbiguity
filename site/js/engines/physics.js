// physics.js — the browser API for simbiguity's physics engine.
//
//   const physics = await loadPhysics("./simbiguity_physics_wasm.wasm");
//   const world = physics.World.create("box_drop");
//   world.step(1 / 60);              // one fixed step, in seconds
//   const words = world.encode(800, 600);  // a frame for WebGL2Executor
//   world.free();
//
// Everything is computed in Rust (crates/simbiguity-physics-wasm). This file
// only names the calls; see site/docs/browser-api.md for the conventions.

import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./physics.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "physics";

/** The browser API version this module speaks (`physics_abi_version`). */
export const ABI_VERSION = 1;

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

/** Cloth and rope presets, by the scene number `physics_new_cloth_scene` takes. */
export const CLOTH_SCENES = Object.freeze({ curtain: 0, rope: 1, tablecloth: 2, flag: 3, hanging_chain: 4 });

/** Integrators accepted by `World.setIntegrator`, by the number Rust uses. */
export const Integrator = Object.freeze({ VELOCITY_VERLET: 0, SYMPLECTIC_EULER: 1, EXPLICIT_EULER: 2 });

/**
 * Fetches, instantiates and checks the physics bridge.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean }} [options]
 */
export async function loadPhysics(source, options) {
  return physicsApi(await loadBridge(source, SPEC, options));
}

/** The same API over exports you instantiated yourself. */
export function physicsFromExports(exports) {
  return physicsApi(bridgeFromExports(exports, SPEC));
}

/** Resolves a preset name in `PRESETS` to its `physics_new_*` export name. */
export function resolvePresetExport(preset) {
  const fn = PRESETS[preset];
  if (!fn) {
    throw new Error(`unknown physics preset "${preset}"; try one of: ${Object.keys(PRESETS).join(", ")}`);
  }
  return fn;
}

/** Resolves a cloth scene name (`CLOTH_SCENES`) or numeric code to its WASM scene id. */
export function resolveClothSceneCode(scene) {
  const code = typeof scene === "number" ? scene : CLOTH_SCENES[scene];
  if (code === undefined) {
    throw new Error(`unknown cloth scene "${scene}"; try one of: ${Object.keys(CLOTH_SCENES).join(", ")}`);
  }
  return code;
}

/** Reads mesh `i`'s UV+tangent surface buffer from WASM memory, or `null` when absent. */
export function readWorldMeshSurface(bridge, handle, i) {
  const w = bridge.exports;
  const len = bridge.check(w.physics_mesh_surface_len(handle, i));
  return len > 0 ? bridge.f32(w.physics_mesh_surface_ptr(handle, i), len) : null;
}

/** Copies procedural texture `i` out of WASM memory for GPU upload. */
export function readWorldTexture(bridge, handle, i) {
  const w = bridge.exports;
  const width = bridge.check(w.physics_texture_width(handle, i));
  const height = bridge.check(w.physics_texture_height(handle, i));
  const srgb = bridge.check(w.physics_texture_srgb(handle, i)) !== 0;
  const len = bridge.check(w.physics_texture_pixels_len(handle, i));
  return {
    id: i,
    width,
    height,
    srgb,
    pixels: bridge.u8(w.physics_texture_pixels_ptr(handle, i), len).slice(),
  };
}

/** One physics world living inside WASM. Call `free()` when done with it. */
export class PhysicsWorld {
  constructor(bridge, handle) {
    this.bridge = bridge;
    this.handle = handle;
  }

  /** Advances the world by one fixed step of `dt` seconds. */
  step(dt) { this.bridge.check(this.bridge.exports.physics_advance(this.handle, dt)); }

  /** Pushes particle `index` with force (fx, fy, fz) newtons for the next step. */
  push(index, fx, fy, fz) { this.bridge.check(this.bridge.exports.physics_push(this.handle, index, fx, fy, fz)); }

  /** Simulated time, in seconds. */
  get time() { return this.bridge.exports.physics_time(this.handle); }

  /** Total momentum magnitude, kg·m/s. */
  get momentum() { return this.bridge.exports.physics_momentum(this.handle); }

  /** Wall-clock cost of the last `step`, in milliseconds. */
  get stepTimeMs() { return this.bridge.exports.physics_step_time_ms(this.handle); }

  /** How many particles (bodies) the world holds. */
  get particleCount() { return this.bridge.check(this.bridge.exports.physics_particle_count(this.handle)); }

  /** Positions as [x0, y0, z0, x1, …] in metres (a fresh copy). */
  positions() {
    const n = this.particleCount;
    return Array.from(this.bridge.f64(this.bridge.exports.physics_positions_ptr(this.handle), n * 3));
  }

  /**
   * Strongest impacts recorded during the most recent `step`, each
   * `{ impulse, speed, x, y, kind }` where `kind` is `0` (ball–ball) or `1` (ball–floor).
   */
  impacts() {
    const w = this.bridge.exports;
    const len = this.bridge.check(w.physics_impacts_len(this.handle));
    if (len <= 0) return [];
    const raw = this.bridge.f64(w.physics_impacts_ptr(this.handle), len);
    const out = [];
    for (let i = 0; i + 4 < raw.length; i += 5) {
      out.push({
        impulse: raw[i],
        speed: raw[i + 1],
        x: raw[i + 2],
        y: raw[i + 3],
        kind: raw[i + 4],
      });
    }
    return out;
  }

  /** Energy readouts in joules, summed over the world's particles. */
  energy() {
    const [kinetic, gravity, spring, total] = this.bridge.f64(this.bridge.exports.physics_results_ptr(this.handle), 4);
    return { kinetic, gravity, spring, total };
  }

  /** Tennis-racket flip interval readout: `{ live, landau }` in seconds (`null` when unavailable). */
  tennisRacketFlipInterval() {
    const live = this.bridge.exports.physics_tennis_racket_readout(this.handle, 0);
    const landau = this.bridge.exports.physics_tennis_racket_readout(this.handle, 1);
    return {
      live: Number.isFinite(live) ? live : null,
      landau: Number.isFinite(landau) ? landau : null,
    };
  }

  /** Hanging-chain period readout: `{ live, bernoulli }` in seconds (`null` when unavailable). */
  hangingChainPeriod() {
    const live = this.bridge.exports.physics_hanging_chain_readout(this.handle, 0);
    const bernoulli = this.bridge.exports.physics_hanging_chain_readout(this.handle, 1);
    return {
      live: Number.isFinite(live) ? live : null,
      bernoulli: Number.isFinite(bernoulli) ? bernoulli : null,
    };
  }

  setIntegrator(kind) { this.bridge.check(this.bridge.exports.physics_set_integrator(this.handle, kind)); }
  setDrivenOscillatorOmega(omega) { this.bridge.check(this.bridge.exports.physics_set_driven_oscillator_omega(this.handle, omega)); }
  setDrivenOscillatorC(c) { this.bridge.check(this.bridge.exports.physics_set_driven_oscillator_c(this.handle, c)); }
  setPendulumAngle(angleDeg) { this.bridge.check(this.bridge.exports.physics_set_pendulum_angle(this.handle, angleDeg)); }
  setCradleSpeed(speed) { this.bridge.check(this.bridge.exports.physics_set_cradle_speed(this.handle, speed)); }
  setTimeScale(scale) { this.bridge.check(this.bridge.exports.physics_set_time_scale(this.handle, scale)); }

  /** Sets a breeze of `speed` m/s along +z through any cloth in the world. */
  setWind(speed) { this.bridge.check(this.bridge.exports.physics_set_wind(this.handle, speed)); }

  setRestitution(r) { this.bridge.check(this.bridge.exports.physics_set_restitution(this.handle, r)); }
  setFriction(mu) { this.bridge.check(this.bridge.exports.physics_set_friction(this.handle, mu)); }

  /** Points the view camera: yaw and pitch in degrees, distance in metres. */
  setCamera(yawDeg, pitchDeg, distance) {
    this.bridge.check(this.bridge.exports.physics_set_camera(this.handle, yawDeg, pitchDeg, distance));
  }

  /** How many meshes the frame refers to (upload each once). */
  get meshCount() { return this.bridge.check(this.bridge.exports.physics_mesh_count(this.handle)); }

  /** Mesh `i`'s interleaved position+normal floats (view into WASM memory). */
  meshVertices(i) {
    const w = this.bridge.exports;
    return this.bridge.f32(w.physics_mesh_vertices_ptr(this.handle, i), this.bridge.check(w.physics_mesh_vertices_len(this.handle, i)));
  }

  /** Mesh `i`'s triangle indices (view into WASM memory). */
  meshIndices(i) {
    const w = this.bridge.exports;
    return this.bridge.u32(w.physics_mesh_indices_ptr(this.handle, i), this.bridge.check(w.physics_mesh_indices_len(this.handle, i)));
  }

  /** Mesh `i`'s UV+tangent surface floats (view into WASM memory), or `null`. */
  meshSurface(i) { return readWorldMeshSurface(this.bridge, this.handle, i); }

  /** How many procedural textures the world holds (upload each once). */
  get textureCount() { return this.bridge.check(this.bridge.exports.physics_texture_count(this.handle)); }

  /** Texture `i` copied out of WASM memory for upload: `{ id, width, height, srgb, pixels }`. */
  texture(i) { return readWorldTexture(this.bridge, this.handle, i); }

  /** Encodes the current frame as a draw-command buffer for `WebGL2Executor.execute`. */
  encode(width, height) {
    const w = this.bridge.exports;
    const len = this.bridge.check(w.physics_encode(this.handle, width, height));
    return this.bridge.u32(w.physics_commands_ptr(this.handle), len);
  }

  /** Releases the world. The handle is invalid afterwards. */
  free() {
    this.bridge.check(this.bridge.exports.physics_free(this.handle));
    this.handle = 0;
  }
}

function physicsApi(bridge) {
  const w = bridge.exports;

  class World extends PhysicsWorld {
    /** @param {number} handle a handle returned by a `physics_new_*` export */
    constructor(handle) { super(bridge, handle); }

    /** Builds a ready-made world by name (see `PRESETS`). */
    static create(preset) { return World.#fromHandle(w[resolvePresetExport(preset)]()); }

    /** A pit of `count` balls. */
    static ballPit(count) { return World.#fromHandle(w.physics_new_ball_pit(count)); }

    /** A cloth of `n × n` particles. */
    static cloth(n) { return World.#fromHandle(w.physics_new_cloth(n)); }

    /** A ready-made cloth or rope scene by name (`CLOTH_SCENES`) or numeric code. */
    static clothScene(scene) { return World.#fromHandle(w.physics_new_cloth_scene(resolveClothSceneCode(scene))); }

    /** Two double pendulums separated by `offset` radians to show chaos. */
    static doublePendulum(offset = 1e-9) { return World.#fromHandle(w.physics_new_double_pendulum(offset)); }

    /** A damped, harmonically driven mass-spring oscillator. */
    static drivenOscillator(m = 1, k = 100, c = 0.2, f0 = 1, omega = 10) {
      return World.#fromHandle(w.physics_new_driven_oscillator(m, k, c, f0, omega));
    }

    static #fromHandle(handle) {
      if (handle <= 0) throw new Error(`physics: ${bridge.lastError()}`);
      return new World(handle);
    }
  }

  return { bridge, World };
}
