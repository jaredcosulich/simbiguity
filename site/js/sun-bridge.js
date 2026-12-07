// sun-bridge.js — the sun demo's side of the 3D view bridge
// (crates/simbiguity-render-wasm/src/sun.rs): one room lit by the real sun
// for a place, date and time. `loadCircuit3D` builds the class with
// `sunClass(exports, check)` and returns it as `Sun`.

/** `f64`s in the sun readouts buffer (SU_READOUT_COUNT in sun.rs). */
export const SU_READOUT_COUNT = 22;

/** The choices, by the index the bridge takes (tables in sun_scene.rs). */
export const PLACES = Object.freeze(["london", "quito", "sydney", "tromso"]);
export const DATES = Object.freeze(["mar", "jun", "sep", "dec", "fullmoon", "newmoon", "crescent"]);

/** Moon phase names, by the number the bridge reports (PhaseName in moon.rs). */
export const PHASES = Object.freeze([
  "New", "Waxing crescent", "First quarter", "Waxing gibbous", "Full", "Waning gibbous", "Last quarter", "Waning crescent",
]);
export const HAZES = Object.freeze(["crisp", "clear", "hazy"]);
export const FACINGS = Object.freeze(["n", "e", "s", "w"]);

/**
 * Names the slots of the buffer `render_sun_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `SU_READOUT_COUNT` numbers
 */
export function sunReadoutsFromArray(r) {
  if (r.length < SU_READOUT_COUNT) {
    throw new RangeError(`sun readouts need ${SU_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return {
    elevation: r[0],
    azimuth: r[1],
    sunLux: r[2],
    skyLux: r[3],
    sunrise: r[4],
    noon: r[5],
    sunset: r[6],
    dayLength: r[7],
    declination: r[8],
    airMass: r[9],
    color: [r[10], r[11], r[12]],
    moonAltitude: r[13],
    moonAzimuth: r[14],
    moonLit: r[15],
    moonPhase: PHASES[r[16]] ?? "—",
    moonLux: r[17],
    moonLuxLevel: r[18],
    moonrise: r[19],
    moonset: r[20],
    glowLux: r[21],
  };
}

/** The bridge's indices for a page state. Pure. */
export function sunArgs(s) {
  const idx = (list, v, d) => Math.max(0, list.indexOf(v) === -1 ? d : list.indexOf(v));
  return [idx(PLACES, s.place, 0), idx(DATES, s.date, 1), Number(s.hour), idx(HAZES, s.haze, 1), idx(FACINGS, s.facing, 3)];
}

/**
 * The `Sun` class over instantiated bridge exports `w`; `check` turns a
 * negative status into a thrown error with the bridge's message.
 */
export function sunClass(w, check) {
  return class Sun {
    /** `state` as in site/demos/sun/state.js. */
    constructor(state = {}) {
      this.handle = check(w.render_sun_new(...sunArgs({ hour: 17, ...state })));
    }

    /** Relights the room for `state`, keeping meshes and camera. */
    set(state) { check(w.render_sun_set(this.handle, ...sunArgs(state))); }

    /** Every mesh's vertex floats and indices, copied out for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.render_sun_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const vlen = check(w.render_sun_mesh_vertices_len(h, i));
        const ilen = check(w.render_sun_mesh_indices_len(h, i));
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.render_sun_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.render_sun_mesh_indices_ptr(h, i), ilen).slice(),
        });
      }
      return out;
    }

    orbit(dYawDeg, dPitchDeg) { check(w.render_sun_orbit(this.handle, dYawDeg, dPitchDeg)); }
    zoom(factor) { check(w.render_sun_zoom(this.handle, factor)); }

    /** One frame's command words, copied out of linear memory. */
    frame(width, height) {
      const len = check(w.render_sun_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.render_sun_commands_ptr(this.handle), len).slice();
    }

    /** See `sunReadoutsFromArray`. */
    readouts() {
      const len = check(w.render_sun_readouts(this.handle));
      return sunReadoutsFromArray(new Float64Array(w.memory.buffer, w.render_sun_readouts_ptr(this.handle), len));
    }

    free() { check(w.render_sun_free(this.handle)); }
  };
}
