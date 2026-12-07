// night-bridge.js — the "night vision" demo's side of the 3D view bridge
// (crates/simbiguity-render-wasm/src/night.rs): a moonlit room seen through
// a human eye. `loadCircuit3D` builds the class with `nightClass(exports,
// check)` and returns it as `Night`.

/** `f64`s in the night readouts buffer (NIGHT_READOUT_COUNT in night.rs). */
export const NIGHT_READOUT_COUNT = 8;

/** The modes, by the number the bridge takes. */
export const NIGHT_MODES = Object.freeze(["chart", "lamp", "hall"]);

/**
 * Names the slots of the buffer `render_night_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `NIGHT_READOUT_COUNT` numbers
 * @returns {{ mode: string, lux: number, adaptation: number, cones: number, redColour: number, acuity: number, seconds: number, vision: boolean }}
 */
export function nightReadoutsFromArray(r) {
  if (r.length < NIGHT_READOUT_COUNT) {
    throw new RangeError(`night readouts need ${NIGHT_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return {
    mode: NIGHT_MODES[r[0]] ?? "chart",
    lux: r[1],
    adaptation: r[2],
    cones: r[3],
    redColour: r[4],
    acuity: r[5],
    seconds: r[6],
    vision: r[7] === 1,
  };
}

/**
 * The `Night` class over instantiated bridge exports `w`; `check` turns a
 * negative status into a thrown error with the bridge's message.
 * @param {object} w the wasm instance's exports
 * @param {(code: number) => number} check
 */
export function nightClass(w, check) {
  return class Night {
    /** `mode` one of NIGHT_MODES; `lux` the chart's light; `lamp`, `vision` on/off. */
    constructor({ mode = "chart", lux = 0.1, lamp = false, vision = true } = {}) {
      const m = Math.max(0, NIGHT_MODES.indexOf(mode));
      this.handle = check(w.render_night_new(m, lux, lamp ? 1 : 0, vision ? 1 : 0));
    }

    /** Every mesh's vertex floats and indices, copied out for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.render_night_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const vlen = check(w.render_night_mesh_vertices_len(h, i));
        const ilen = check(w.render_night_mesh_indices_len(h, i));
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.render_night_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.render_night_mesh_indices_ptr(h, i), ilen).slice(),
        });
      }
      return out;
    }

    /** Advances the eye by wall-clock seconds (fixed steps); `catchUp` jumps to a held time. */
    advance(seconds, catchUp = false) { check(w.render_night_advance(this.handle, seconds, catchUp ? 1 : 0)); }
    orbit(dYawDeg, dPitchDeg) { check(w.render_night_orbit(this.handle, dYawDeg, dPitchDeg)); }
    zoom(factor) { check(w.render_night_zoom(this.handle, factor)); }

    /** One frame's command words, copied out of linear memory. */
    frame(width, height) {
      const len = check(w.render_night_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.render_night_commands_ptr(this.handle), len).slice();
    }

    /** See `nightReadoutsFromArray`. */
    readouts() {
      const len = check(w.render_night_readouts(this.handle));
      return nightReadoutsFromArray(new Float64Array(w.memory.buffer, w.render_night_readouts_ptr(this.handle), len));
    }

    free() { check(w.render_night_free(this.handle)); }
  };
}
