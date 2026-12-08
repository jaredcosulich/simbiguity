// breakage.js — JS wrapper over `physics_breakage_*` exports in simbiguity-physics-wasm.

import { READOUT } from "./readouts.js";
import { FLOOR, PRESET } from "./state.js";

/** Wraps raw WASM exports into a `Breakage` handle class. */
export function breakageApi(w) {
  const utf8 = new TextDecoder();
  function check(status) {
    if (status < 0) {
      const msg = utf8.decode(
        new Uint8Array(w.memory.buffer, w.physics_last_error_ptr(), w.physics_last_error_len()),
      );
      throw new Error(`Breakage error: ${msg}`);
    }
    return status;
  }

  return class Breakage {
    constructor() {
      this.handle = w.physics_breakage_new();
      if (this.handle === 0) check(-3);
    }
    preset(name) { check(w.physics_breakage_preset(this.handle, PRESET[name])); }
    setHeight(heightM) { check(w.physics_breakage_set_height(this.handle, heightM)); }
    setFloor(name) { check(w.physics_breakage_set_floor(this.handle, FLOOR[name])); }
    setSeed(seed) { check(w.physics_breakage_set_seed(this.handle, seed >>> 0)); }
    drop() { check(w.physics_breakage_drop(this.handle)); }
    seek(steps) { check(w.physics_breakage_seek(this.handle, steps >>> 0)); }
    frame(dt) { return check(w.physics_breakage_frame(this.handle, dt)); }
    pause(on) { check(w.physics_breakage_pause(this.handle, on ? 1 : 0)); }
    orbit(dyaw, dpitch) { check(w.physics_breakage_orbit(this.handle, dyaw, dpitch)); }
    zoom(factor) { check(w.physics_breakage_zoom(this.handle, factor)); }
    idle(width, height) { return check(w.physics_breakage_idle(this.handle, width, height)) === 1; }
    meshes() {
      const out = [];
      const n = check(w.physics_breakage_mesh_count(this.handle));
      for (let i = 0; i < n; i++) {
        const vl = w.physics_breakage_mesh_vertices_len(this.handle, i);
        const il = w.physics_breakage_mesh_indices_len(this.handle, i);
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.physics_breakage_mesh_vertices_ptr(this.handle, i), vl),
          indices: new Uint32Array(w.memory.buffer, w.physics_breakage_mesh_indices_ptr(this.handle, i), il),
        });
      }
      return out;
    }
    encode(width, height) {
      const len = check(w.physics_breakage_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.physics_breakage_commands_ptr(this.handle), len);
    }
    readouts() {
      const out = {};
      for (const [k, i] of Object.entries(READOUT)) out[k] = w.physics_breakage_readout(this.handle, i);
      return out;
    }
    stateHash() {
      const lo = BigInt(w.physics_breakage_hash_lo(this.handle) >>> 0);
      const hi = BigInt(w.physics_breakage_hash_hi(this.handle) >>> 0);
      return (hi << 32n) | lo;
    }
    free() { check(w.physics_breakage_free(this.handle)); }
  };
}
