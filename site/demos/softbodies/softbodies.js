// softbodies.js — JS wrapper over `physics_softbody_*` exports in simbiguity-physics-wasm.

import { READOUT } from "./readouts.js";
import { PRESET } from "./state.js";

/** Wraps raw WASM exports into a `SoftBodies` handle class. */
export function softBodiesApi(w) {
  const utf8 = new TextDecoder();
  function check(status) {
    if (status < 0) {
      const msg = utf8.decode(
        new Uint8Array(w.memory.buffer, w.physics_last_error_ptr(), w.physics_last_error_len()),
      );
      throw new Error(`SoftBodies error: ${msg}`);
    }
    return status;
  }

  return class SoftBodies {
    constructor() {
      this.handle = w.physics_softbody_new();
      if (this.handle === 0) check(-3);
    }
    preset(name) { check(w.physics_softbody_preset(this.handle, PRESET[name])); }
    frame(dt) { return check(w.physics_softbody_frame(this.handle, dt)); }
    pause(on) { check(w.physics_softbody_pause(this.handle, on ? 1 : 0)); }
    press(on) { check(w.physics_softbody_press(this.handle, on ? 1 : 0)); }
    orbit(dyaw, dpitch) { check(w.physics_softbody_orbit(this.handle, dyaw, dpitch)); }
    zoom(factor) { check(w.physics_softbody_zoom(this.handle, factor)); }
    idle(width, height) { return check(w.physics_softbody_idle(this.handle, width, height)) === 1; }
    meshes() {
      const out = [];
      const n = check(w.physics_softbody_mesh_count(this.handle));
      for (let i = 0; i < n; i++) {
        const vl = w.physics_softbody_mesh_vertices_len(this.handle, i);
        const il = w.physics_softbody_mesh_indices_len(this.handle, i);
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.physics_softbody_mesh_vertices_ptr(this.handle, i), vl),
          indices: new Uint32Array(w.memory.buffer, w.physics_softbody_mesh_indices_ptr(this.handle, i), il),
        });
      }
      return out;
    }
    encode(width, height) {
      const len = check(w.physics_softbody_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.physics_softbody_commands_ptr(this.handle), len);
    }
    readouts() {
      const out = {};
      for (const [k, i] of Object.entries(READOUT)) out[k] = w.physics_softbody_readout(this.handle, i);
      return out;
    }
    stateHash() {
      const lo = BigInt(w.physics_softbody_hash_lo(this.handle) >>> 0);
      const hi = BigInt(w.physics_softbody_hash_hi(this.handle) >>> 0);
      return (hi << 32n) | lo;
    }
    free() { check(w.physics_softbody_free(this.handle)); }
  };
}
