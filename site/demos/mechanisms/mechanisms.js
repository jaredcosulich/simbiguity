// mechanisms.js — the Mechanisms demo's handle over simbiguity-physics-wasm's
// `physics_mech_*` exports (crates/simbiguity-physics-wasm/src/mechanisms.rs).
// Plain calls over shared memory; every decision is made in Rust.

import { READOUT } from "./readouts.js";
import { PRESET } from "./state.js";

/** Action numbers for `physics_mech_act`. */
export const ACTION = Object.freeze({
  door: 0,
  lock: 1,
  drawer: 2,
  lever: 3,
  lamp: 4,
  atwood: 5,
  sash: 6,
  "sash-break": 7,
  tackle: 8,
  crank: 9,
  wind: 10,
  "release-pawl": 11,
  "right-key": 12,
  "wrong-key": 13,
  "start-clock": 14,
});

/** Turns the raw exports into a `Mechanisms` class. */
export function mechanismsApi(w) {
  const utf8 = new TextDecoder();
  function check(status) {
    if (status < 0) {
      const msg = utf8.decode(new Uint8Array(w.memory.buffer, w.physics_last_error_ptr(), w.physics_last_error_len()));
      throw new Error(`Mechanisms error: ${msg}`);
    }
    return status;
  }
  return class Mechanisms {
    constructor() {
      this.handle = w.physics_mech_new();
      if (this.handle === 0) check(-1);
    }
    /** Banks `dt` seconds of real time; returns the fixed steps run. */
    frame(dt) { return check(w.physics_mech_frame(this.handle, dt)); }
    act(name) { check(w.physics_mech_act(this.handle, ACTION[name])); }
    preset(name) { check(w.physics_mech_preset(this.handle, PRESET[name])); }
    pause(on) { check(w.physics_mech_pause(this.handle, on ? 1 : 0)); }
    /** True when a frame at this size would repeat the last picture. */
    idle(width, height) { return check(w.physics_mech_idle(this.handle, width, height)) === 1; }
    meshes() {
      const out = [];
      const n = check(w.physics_mech_mesh_count(this.handle));
      for (let i = 0; i < n; i++) {
        const vl = w.physics_mech_mesh_vertices_len(this.handle, i);
        const il = w.physics_mech_mesh_indices_len(this.handle, i);
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.physics_mech_mesh_vertices_ptr(this.handle, i), vl),
          indices: new Uint32Array(w.memory.buffer, w.physics_mech_mesh_indices_ptr(this.handle, i), il),
        });
      }
      return out;
    }
    encode(width, height) {
      const len = check(w.physics_mech_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.physics_mech_commands_ptr(this.handle), len);
    }
    readouts() {
      const out = {};
      for (const [k, i] of Object.entries(READOUT)) out[k] = w.physics_mech_readout(this.handle, i);
      return out;
    }
    free() { check(w.physics_mech_free(this.handle)); }
  };
}
