// weather-bridge.js — the weather demo's side of the 3D view bridge
// (crates/simbiguity-render-wasm/src/weather.rs): the window room with a
// day of weather outside, a curtain in the wind and rain on the glass.
// `loadCircuit3D` builds the class with `weatherClass(exports, check)` and
// returns it as `Weather`.

import { DATES, FACINGS, PLACES } from "./sun-bridge.js";

/** `f64`s in the weather readouts buffer (WX_READOUT_COUNT in weather.rs). */
export const WX_READOUT_COUNT = 17;

/** The skies, by the index the bridge takes (SKIES in weather_scene.rs). */
export const SKIES = Object.freeze(["seeded", "clear", "overcast", "storm"]);

/** The seed the page starts with (DEFAULT_SEED in weather_scene.rs). */
export const DEFAULT_SEED = 216;

/**
 * Names the slots of the buffer `render_weather_readouts` fills. Pure.
 * @param {ArrayLike<number>} r at least `WX_READOUT_COUNT` numbers
 */
export function weatherReadoutsFromArray(r) {
  if (r.length < WX_READOUT_COUNT) {
    throw new RangeError(`weather readouts need ${WX_READOUT_COUNT} numbers, got ${r.length}`);
  }
  return {
    cloud: r[0],
    rain: r[1],
    wind: r[2],
    windFrom: r[3],
    gust: r[4],
    temperature: r[5],
    dewPoint: r[6],
    humidity: r[7],
    feelsLike: r[8],
    room: r[9],
    heating: r[10],
    solar: r[11],
    daylight: r[12],
    outdoorLux: r[13],
    elevation: r[14],
    dropSize: r[15],
    dropSpeed: r[16],
  };
}

/** The bridge's arguments for a page state. Pure. */
export function weatherArgs(s) {
  const idx = (list, v, d) => (list.indexOf(v) === -1 ? d : list.indexOf(v));
  const seed = Number.isInteger(s.seed) && s.seed >= 0 ? s.seed : DEFAULT_SEED;
  return [idx(PLACES, s.place, 0), idx(DATES, s.date, 1), Number(s.hour), idx(FACINGS, s.facing, 3), idx(SKIES, s.sky, 0), seed >>> 0];
}

/**
 * The `Weather` class over instantiated bridge exports `w`; `check` turns
 * a negative status into a thrown error with the bridge's message.
 */
export function weatherClass(w, check) {
  return class Weather {
    /** `state` as in site/demos/weather/state.js. */
    constructor(state = {}) {
      this.handle = check(w.render_weather_new(...weatherArgs({ hour: 9, ...state })));
    }

    /** Re-runs the day for `state`, keeping meshes, camera and curtain. */
    set(state) { check(w.render_weather_set(this.handle, ...weatherArgs(state))); }

    /** Moves the curtain and the rain on the glass on by `dt` seconds. */
    tick(dt) { check(w.render_weather_tick(this.handle, dt)); }

    /** Every mesh's vertex floats and indices, copied out for upload. */
    meshes() {
      const h = this.handle;
      const out = [];
      const count = check(w.render_weather_mesh_count(h));
      for (let i = 0; i < count; i++) {
        const vlen = check(w.render_weather_mesh_vertices_len(h, i));
        const ilen = check(w.render_weather_mesh_indices_len(h, i));
        out.push({
          id: i,
          vertices: new Float32Array(w.memory.buffer, w.render_weather_mesh_vertices_ptr(h, i), vlen).slice(),
          indices: new Uint32Array(w.memory.buffer, w.render_weather_mesh_indices_ptr(h, i), ilen).slice(),
        });
      }
      return out;
    }

    orbit(dYawDeg, dPitchDeg) { check(w.render_weather_orbit(this.handle, dYawDeg, dPitchDeg)); }
    zoom(factor) { check(w.render_weather_zoom(this.handle, factor)); }

    /** One frame's command words, copied out of linear memory. */
    frame(width, height) {
      const len = check(w.render_weather_encode(this.handle, width, height));
      return new Uint32Array(w.memory.buffer, w.render_weather_commands_ptr(this.handle), len).slice();
    }

    /** See `weatherReadoutsFromArray`. */
    readouts() {
      const len = check(w.render_weather_readouts(this.handle));
      return weatherReadoutsFromArray(new Float64Array(w.memory.buffer, w.render_weather_readouts_ptr(this.handle), len));
    }

    free() { check(w.render_weather_free(this.handle)); }
  };
}
