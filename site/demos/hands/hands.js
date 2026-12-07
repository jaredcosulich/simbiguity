// hands.js — the Hands demo's handle over simbiguity-physics-wasm's
// `physics_hands_*` exports (crates/simbiguity-physics-wasm/src/hands.rs).
// Plain calls over shared memory; every decision is made in Rust.

import { READOUT } from "./readouts.js";
import { PRESET } from "./state.js";

/** Turns the raw exports into a `Hands` class. */
export function handsApi(w) {
  const utf8 = new TextDecoder();
  function check(status) {
    if (status < 0) {
      const msg = utf8.decode(new Uint8Array(w.memory.buffer, w.physics_last_error_ptr(), w.physics_last_error_len()));
      throw new Error(`Hands error: ${msg}`);
    }
    return status;
  }
  return class Hands {
    constructor() {
      this.handle = w.physics_hands_new();
      if (this.handle === 0) check(-3);
    }
    /** Banks `dt` seconds of real time; returns the fixed steps run. */
    frame(dt) { return check(w.physics_hands_frame(this.handle, dt)); }
    /** Takes hold under pixel (x, y); returns the body held, or -1 for nothing. */
    down(x, y, width, height) { return check(w.physics_hands_pointer_down(this.handle, x, y, width, height)) - 1; }
    move(x, y, width, height) { check(w.physics_hands_pointer_move(this.handle, x, y, width, height)); }
    up() { check(w.physics_hands_pointer_up(this.handle)); }
    push(metres) { check(w.physics_hands_push(this.handle, metres)); }
    tilt(radians) { check(w.physics_hands_tilt(this.handle, radians)); }
    precision(on) { check(w.physics_hands_precision(this.handle, on ? 1 : 0)); }
    preset(name) { check(w.physics_hands_preset(this.handle, PRESET[name])); }
    pause(on) { check(w.physics_hands_pause(this.handle, on ? 1 : 0)); }
    /** True when a frame at this size would repeat the last picture. */
    idle(width, height) { return check(w.physics_hands_idle(this.handle, width, height)) === 1; }
    meshes() {
      const out = [];
      const n = check(w.physics_hands_mesh_count(this.handle));
      for (let i = 0; i < n; i++) {
        const vl = w.physics_hands_mesh_vertices_len(this.handle, i);
        const il = w.physics_hands_mesh_indices_len(this.handle, i);
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.physics_hands_mesh_vertices_ptr(this.handle, i), vl),
          indices: new Uint32Array(w.memory.buffer, w.physics_hands_mesh_indices_ptr(this.handle, i), il),
        });
      }
      return out;
    }
    encode(width, height) {
      const len = check(w.physics_hands_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.physics_hands_commands_ptr(this.handle), len);
    }
    readouts() {
      const out = {};
      for (const [k, i] of Object.entries(READOUT)) out[k] = w.physics_hands_readout(this.handle, i);
      return out;
    }
    free() { check(w.physics_hands_free(this.handle)); }
  };
}
