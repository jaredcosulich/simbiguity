// granular.js — JS wrapper over `physics_granular_*` exports in simbiguity-physics-wasm.

import { READOUT } from "./readouts.js";
import { MATERIAL, PRESET } from "./state.js";

/** Wraps raw WASM exports into a `Granular` handle class. */
export function granularApi(w) {
  const utf8 = new TextDecoder();
  function check(status) {
    if (status < 0) {
      const msg = utf8.decode(
        new Uint8Array(w.memory.buffer, w.physics_last_error_ptr(), w.physics_last_error_len()),
      );
      throw new Error(`Granular error: ${msg}`);
    }
    return status;
  }

  return class Granular {
    constructor() {
      this.handle = w.physics_granular_new();
      if (this.handle === 0) check(-3);
    }
    preset(name) { check(w.physics_granular_preset(this.handle, PRESET[name])); }
    setMaterial(name) { check(w.physics_granular_set_material(this.handle, MATERIAL[name])); }
    setMoisture(m) { check(w.physics_granular_set_moisture(this.handle, m)); }
    walk(fx, fz) { check(w.physics_granular_walk(this.handle, fx, fz)); }
    reset() { check(w.physics_granular_reset(this.handle)); }
    seek(steps) { check(w.physics_granular_seek(this.handle, steps >>> 0)); }
    frame(dt) { return check(w.physics_granular_frame(this.handle, dt)); }
    pause(on) { check(w.physics_granular_pause(this.handle, on ? 1 : 0)); }
    orbit(dyaw, dpitch) { check(w.physics_granular_orbit(this.handle, dyaw, dpitch)); }
    zoom(factor) { check(w.physics_granular_zoom(this.handle, factor)); }
    idle(width, height) { return check(w.physics_granular_idle(this.handle, width, height)) === 1; }
    meshes() {
      const out = [];
      const n = check(w.physics_granular_mesh_count(this.handle));
      for (let i = 0; i < n; i++) {
        const vl = w.physics_granular_mesh_vertices_len(this.handle, i);
        const il = w.physics_granular_mesh_indices_len(this.handle, i);
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.physics_granular_mesh_vertices_ptr(this.handle, i), vl),
          indices: new Uint32Array(w.memory.buffer, w.physics_granular_mesh_indices_ptr(this.handle, i), il),
        });
      }
      return out;
    }
    encode(width, height) {
      const len = check(w.physics_granular_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.physics_granular_commands_ptr(this.handle), len);
    }
    readouts() {
      const out = {};
      for (const [k, i] of Object.entries(READOUT)) out[k] = w.physics_granular_readout(this.handle, i);
      return out;
    }
    stateHash() {
      const lo = BigInt(w.physics_granular_hash_lo(this.handle) >>> 0);
      const hi = BigInt(w.physics_granular_hash_hi(this.handle) >>> 0);
      return (hi << 32n) | lo;
    }
    free() { check(w.physics_granular_free(this.handle)); }
  };
}
