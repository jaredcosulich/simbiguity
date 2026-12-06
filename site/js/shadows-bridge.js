// shadows-bridge.js — the shadows demo's side of the 3D view bridge
// (crates/simbiguity-render-wasm/src/shadows.rs): three rooms whose lights
// cast soft shadows. `loadCircuit3D` builds the class with
// `shadowsClass(exports, check)` and returns it as `Shadows`.

/** `f64`s in the shadows readouts buffer (SH_READOUT_COUNT in shadows.rs). */
export const SH_READOUT_COUNT = 4;

/** The rooms, by the number the bridge takes. */
export const ROOMS = Object.freeze(["bulb", "window", "lattice"]);

/**
 * Names the slots of the buffer `render_shadows_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `SH_READOUT_COUNT` numbers
 * @returns {{ room: string, size: number, penumbraCm: number, seatDrop: number }}
 */
export function shadowsReadoutsFromArray(r) {
  if (r.length < SH_READOUT_COUNT) {
    throw new RangeError(`shadows readouts need ${SH_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return { room: ROOMS[r[0]] ?? "bulb", size: r[1], penumbraCm: r[2], seatDrop: r[3] };
}

/**
 * The `Shadows` class over instantiated bridge exports `w`; `check` turns a
 * negative status into a thrown error with the bridge's message.
 * @param {object} w the wasm instance's exports
 * @param {(code: number) => number} check
 */
export function shadowsClass(w, check) {
  return class Shadows {
    /** `room` one of ROOMS; `size` the light-size index 0..3. */
    constructor({ room = "bulb", size = 2 } = {}) {
      this.handle = check(w.render_shadows_new(Math.max(0, ROOMS.indexOf(room)), size));
    }

    /** Every mesh's vertex floats and indices, copied out for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.render_shadows_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const vlen = check(w.render_shadows_mesh_vertices_len(h, i));
        const ilen = check(w.render_shadows_mesh_indices_len(h, i));
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.render_shadows_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.render_shadows_mesh_indices_ptr(h, i), ilen).slice(),
        });
      }
      return out;
    }

    orbit(dYawDeg, dPitchDeg) { check(w.render_shadows_orbit(this.handle, dYawDeg, dPitchDeg)); }
    zoom(factor) { check(w.render_shadows_zoom(this.handle, factor)); }

    /** One frame's command words, copied out of linear memory. */
    frame(width, height) {
      const len = check(w.render_shadows_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.render_shadows_commands_ptr(this.handle), len).slice();
    }

    /** See `shadowsReadoutsFromArray`. */
    readouts() {
      const len = check(w.render_shadows_readouts(this.handle));
      return shadowsReadoutsFromArray(new Float64Array(w.memory.buffer, w.render_shadows_readouts_ptr(this.handle), len));
    }

    free() { check(w.render_shadows_free(this.handle)); }
  };
}
