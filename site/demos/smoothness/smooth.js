// smooth.js — the Smoothness demo's handle over simbiguity-physics-wasm's
// `smooth_*` exports (crates/simbiguity-physics-wasm/src/smooth.rs).
// Plain calls over shared memory; every decision is made in Rust.

/** Switch numbers for `smooth_set`. */
export const SWITCH = Object.freeze({ interpolate: 0, taa: 1, drift: 2, heavy: 3, paused: 4 });

/** Readout slots for `smooth_readout`. */
export const READOUT = Object.freeze({ time: 0, steps: 1, lastSteps: 2, alpha: 3, bobX: 4, bobY: 5, hashHi: 6, hashLo: 7 });

/** Turns the raw exports into a `Smooth` class. */
export function smoothApi(w) {
  const utf8 = new TextDecoder();
  function check(status) {
    if (status < 0) {
      const msg = utf8.decode(new Uint8Array(w.memory.buffer, w.sb_last_error_ptr(), w.sb_last_error_len()));
      throw new Error(`Smoothness error: ${msg}`);
    }
    return status;
  }
  return class Smooth {
    constructor() {
      this.handle = w.smooth_new();
      if (this.handle === 0) check(-1);
    }
    /** Banks `dt` seconds of real time; returns the fixed steps run. */
    frame(dt) { return check(w.smooth_frame(this.handle, dt)); }
    set(name, on) { check(w.smooth_set(this.handle, SWITCH[name], on ? 1 : 0)); }
    /** True when a frame at this size would repeat the last picture. */
    idle(width, height) { return check(w.smooth_idle(this.handle, width, height)) === 1; }
    meshes() {
      const out = [];
      const n = check(w.smooth_mesh_count(this.handle));
      for (let i = 0; i < n; i++) {
        const vl = w.smooth_mesh_vertices_len(this.handle, i);
        const il = w.smooth_mesh_indices_len(this.handle, i);
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.smooth_mesh_vertices_ptr(this.handle, i), vl),
          indices: new Uint32Array(w.memory.buffer, w.smooth_mesh_indices_ptr(this.handle, i), il),
        });
      }
      return out;
    }
    encode(width, height) {
      const len = check(w.smooth_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.smooth_commands_ptr(this.handle), len);
    }
    readouts() {
      const r = (k) => w.smooth_readout(this.handle, READOUT[k]);
      return {
        time: r("time"), steps: r("steps"), lastSteps: r("lastSteps"), alpha: r("alpha"),
        bob: [r("bobX"), r("bobY")], hash: hashHex(r("hashHi"), r("hashLo")),
      };
    }
    free() { check(w.smooth_free(this.handle)); }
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
