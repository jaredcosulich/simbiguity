// smooth.js — the Smoothness demo's handle over simbiguity-physics-wasm's
// `physics_smooth_*` exports (crates/simbiguity-physics-wasm/src/smooth.rs).
// Plain calls over shared memory; every decision is made in Rust.

/** Switch numbers for `physics_smooth_set`. */
export const SWITCH = Object.freeze({ interpolate: 0, taa: 1, drift: 2, heavy: 3, paused: 4 });

/** Readout slots for `physics_smooth_readout`. */
export const READOUT = Object.freeze({ time: 0, steps: 1, lastSteps: 2, alpha: 3, bobX: 4, bobY: 5, hashHi: 6, hashLo: 7 });

/** Turns the raw exports into a `Smooth` class. */
export function smoothApi(w) {
  const utf8 = new TextDecoder();
  function check(status) {
    if (status < 0) {
      const msg = utf8.decode(new Uint8Array(w.memory.buffer, w.physics_last_error_ptr(), w.physics_last_error_len()));
      throw new Error(`Smoothness error: ${msg}`);
    }
    return status;
  }
  return class Smooth {
    constructor() {
      this.handle = w.physics_smooth_new();
      if (this.handle === 0) check(-1);
    }
    /** Banks `dt` seconds of real time; returns the fixed steps run. */
    frame(dt) { return check(w.physics_smooth_frame(this.handle, dt)); }
    set(name, on) { check(w.physics_smooth_set(this.handle, SWITCH[name], on ? 1 : 0)); }
    /** Sets the internal dynamic render scale (`0.5..=1.0`) for temporal upscaling. */
    setRenderScale(scale) {
      if (typeof w.physics_smooth_set_render_scale === "function") {
        check(w.physics_smooth_set_render_scale(this.handle, scale));
      }
    }
    /** Advances Rust's `Look::step_resolution` governor and returns the next render scale. */
    stepResolution(costMs, intervalMs = null, gpuMs = null) {
      if (typeof w.physics_smooth_step_resolution !== "function") return 1;
      const iv = typeof intervalMs === "number" && Number.isFinite(intervalMs) ? intervalMs : -1;
      const g = typeof gpuMs === "number" && Number.isFinite(gpuMs) ? gpuMs : -1;
      const scale = w.physics_smooth_step_resolution(this.handle, costMs, iv, g);
      return Number.isFinite(scale) ? scale : 1;
    }
    /** Sets `[minScale, maxScale]` bounds on Rust's dynamic-resolution governor. */
    setResolutionBounds(minScale, maxScale) {
      if (typeof w.physics_smooth_set_resolution_bounds === "function") {
        check(w.physics_smooth_set_resolution_bounds(this.handle, minScale, maxScale));
      }
    }
    /** Current Rust dynamic internal render scale (`minScale..=maxScale`). */
    renderScale() {
      if (typeof w.physics_smooth_render_scale !== "function") return 1;
      const s = w.physics_smooth_render_scale(this.handle);
      return Number.isFinite(s) ? s : 1;
    }
    /** Sets the physical 35 mm-equivalent lens focal length and fixed EV100. */
    setLens(focal35mm, ev100) {
      if (typeof w.physics_smooth_set_lens === "function") {
        check(w.physics_smooth_set_lens(this.handle, focal35mm, ev100));
      }
    }
    /** True when a frame at this size would repeat the last picture. */
    idle(width, height) { return check(w.physics_smooth_idle(this.handle, width, height)) === 1; }
    meshes() {
      const out = [];
      const n = check(w.physics_smooth_mesh_count(this.handle));
      for (let i = 0; i < n; i++) {
        const vl = w.physics_smooth_mesh_vertices_len(this.handle, i);
        const il = w.physics_smooth_mesh_indices_len(this.handle, i);
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.physics_smooth_mesh_vertices_ptr(this.handle, i), vl),
          indices: new Uint32Array(w.memory.buffer, w.physics_smooth_mesh_indices_ptr(this.handle, i), il),
        });
      }
      return out;
    }
    encode(width, height) {
      const len = check(w.physics_smooth_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.physics_smooth_commands_ptr(this.handle), len);
    }
    readouts() {
      const r = (k) => w.physics_smooth_readout(this.handle, READOUT[k]);
      return {
        time: r("time"), steps: r("steps"), lastSteps: r("lastSteps"), alpha: r("alpha"),
        bob: [r("bobX"), r("bobY")], hash: hashHex(r("hashHi"), r("hashLo")),
      };
    }
    free() { check(w.physics_smooth_free(this.handle)); }
  };
}

/**
 * The 64-bit state hash as 16 hex digits, from its two 32-bit halves
 * (each exact in an f64, which a whole 64-bit value would not be).
 */
export function hashHex(hi, lo) {
  const hex = (v) => (v >>> 0).toString(16).padStart(8, "0");
  return hex(hi) + hex(lo);
}
