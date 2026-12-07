// obscura-bridge.js — the "camera obscura" demo's side of the 3D view
// bridge (crates/simbiguity-render-wasm/src/obscura.rs): a dark room with
// a hole in the wall, painting the garden upside down on a screen.
// `loadCircuit3D` builds the class with `obscuraClass(exports, check)` and
// returns it as `Obscura`.

/** `f64`s in the obscura readouts buffer (OBSCURA_READOUT_COUNT in obscura.rs). */
export const OBSCURA_READOUT_COUNT = 10;

/** The skies, by the number the bridge takes. */
export const OBSCURA_SKIES = Object.freeze(["sunny", "overcast", "dusk", "moonlight"]);

/**
 * Names the slots of the buffer `render_obscura_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `OBSCURA_READOUT_COUNT` numbers
 * @returns {{ holeMm: number, screenM: number, sky: string, lux: number, blurMm: number, bestHoleMm: number, fNumber: number, screenNits: number, magnification: number, adjusted: boolean }}
 */
export function obscuraReadoutsFromArray(r) {
  if (r.length < OBSCURA_READOUT_COUNT) {
    throw new RangeError(`obscura readouts need ${OBSCURA_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return {
    holeMm: r[0],
    screenM: r[1],
    sky: OBSCURA_SKIES[r[2]] ?? "sunny",
    lux: r[3],
    blurMm: r[4],
    bestHoleMm: r[5],
    fNumber: r[6],
    screenNits: r[7],
    magnification: r[8],
    adjusted: r[9] === 1,
  };
}

/**
 * The `Obscura` class over instantiated bridge exports `w`; `check` turns
 * a negative status into a thrown error with the bridge's message.
 * @param {object} w the wasm instance's exports
 * @param {(code: number) => number} check
 */
export function obscuraClass(w, check) {
  return class Obscura {
    /**
     * `holeMm` the hole's diameter, `screenM` the screen's distance, `sky`
     * one of OBSCURA_SKIES, `adjusted` eyes adjusted to the dark.
     */
    constructor({ holeMm = 2.44, screenM = 3, sky = "sunny", adjusted = false } = {}) {
      const s = Math.max(0, OBSCURA_SKIES.indexOf(sky));
      this.handle = check(w.render_obscura_new(holeMm, screenM, s, adjusted ? 1 : 0));
    }

    /** Every mesh's vertex floats and indices, copied out for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.render_obscura_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const vlen = check(w.render_obscura_mesh_vertices_len(h, i));
        const ilen = check(w.render_obscura_mesh_indices_len(h, i));
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.render_obscura_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.render_obscura_mesh_indices_ptr(h, i), ilen).slice(),
        });
      }
      return out;
    }

    /** Every texture (the garden picture): `{ id, width, height, srgb, pixels }`. */
    textures() {
      const h = this.handle;
      const out = [];
      const count = check(w.render_obscura_texture_count(h));
      for (let i = 0; i < count; i++) {
        const len = check(w.render_obscura_texture_pixels_len(h, i));
        out.push({
          id: i,
          width: check(w.render_obscura_texture_width(h, i)),
          height: check(w.render_obscura_texture_height(h, i)),
          srgb: check(w.render_obscura_texture_srgb(h, i)) === 1,
          pixels: new Uint8Array(w.memory.buffer, w.render_obscura_texture_pixels_ptr(h, i), len).slice(),
        });
      }
      return out;
    }

    orbit(dYawDeg, dPitchDeg) { check(w.render_obscura_orbit(this.handle, dYawDeg, dPitchDeg)); }
    zoom(factor) { check(w.render_obscura_zoom(this.handle, factor)); }

    /** One frame's command words, copied out of linear memory. */
    frame(width, height) {
      const len = check(w.render_obscura_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.render_obscura_commands_ptr(this.handle), len).slice();
    }

    /** See `obscuraReadoutsFromArray`. */
    readouts() {
      const len = check(w.render_obscura_readouts(this.handle));
      return obscuraReadoutsFromArray(new Float64Array(w.memory.buffer, w.render_obscura_readouts_ptr(this.handle), len));
    }

    free() { check(w.render_obscura_free(this.handle)); }
  };
}
