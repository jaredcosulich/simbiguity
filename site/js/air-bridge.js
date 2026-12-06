// air-bridge.js — the "light in the air" demo's side of the 3D view bridge
// (crates/simbiguity-render-wasm/src/air.rs): three rooms filled with dust,
// smoke or fog. `loadCircuit3D` builds the class with `airClass(exports,
// check)` and returns it as `Air`.

/** `f64`s in the air readouts buffer (AIR_READOUT_COUNT in air.rs). */
export const AIR_READOUT_COUNT = 7;

/** The rooms, by the number the bridge takes. */
export const AIR_ROOMS = Object.freeze(["sunbeam", "study", "hallway"]);

/**
 * Names the slots of the buffer `render_air_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `AIR_READOUT_COUNT` numbers
 * @returns {{ room: string, air: boolean, extinction: number, through10m: number, visibility: number, motes: number, seconds: number }}
 */
export function airReadoutsFromArray(r) {
  if (r.length < AIR_READOUT_COUNT) {
    throw new RangeError(`air readouts need ${AIR_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return {
    room: AIR_ROOMS[r[0]] ?? "sunbeam",
    air: r[1] === 1,
    extinction: r[2],
    through10m: r[3],
    visibility: r[4],
    motes: r[5],
    seconds: r[6],
  };
}

/**
 * The `Air` class over instantiated bridge exports `w`; `check` turns a
 * negative status into a thrown error with the bridge's message.
 * @param {object} w the wasm instance's exports
 * @param {(code: number) => number} check
 */
export function airClass(w, check) {
  return class Air {
    /** `room` one of AIR_ROOMS; `air` whether the medium is on. */
    constructor({ room = "sunbeam", air = true } = {}) {
      this.handle = check(w.render_air_new(Math.max(0, AIR_ROOMS.indexOf(room)), air ? 1 : 0));
    }

    /** Every mesh's vertex floats and indices, copied out for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.render_air_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const vlen = check(w.render_air_mesh_vertices_len(h, i));
        const ilen = check(w.render_air_mesh_indices_len(h, i));
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.render_air_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.render_air_mesh_indices_ptr(h, i), ilen).slice(),
        });
      }
      return out;
    }

    /** Advances the dust motes by wall-clock seconds (fixed internal steps). */
    advance(seconds) { check(w.render_air_advance(this.handle, seconds)); }
    orbit(dYawDeg, dPitchDeg) { check(w.render_air_orbit(this.handle, dYawDeg, dPitchDeg)); }
    zoom(factor) { check(w.render_air_zoom(this.handle, factor)); }

    /** One frame's command words, copied out of linear memory. */
    frame(width, height) {
      const len = check(w.render_air_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.render_air_commands_ptr(this.handle), len).slice();
    }

    /** See `airReadoutsFromArray`. */
    readouts() {
      const len = check(w.render_air_readouts(this.handle));
      return airReadoutsFromArray(new Float64Array(w.memory.buffer, w.render_air_readouts_ptr(this.handle), len));
    }

    free() { check(w.render_air_free(this.handle)); }
  };
}
