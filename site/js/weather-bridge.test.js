import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DEFAULT_SEED, SKIES, WX_READOUT_COUNT, weatherArgs, weatherClass, weatherReadoutsFromArray } from "./weather-bridge.js";

describe("weatherReadoutsFromArray", () => {
  // Every slot gets its name, in the order weather.rs writes them.
  it("names every weather readout slot", () => {
    const r = Array.from({ length: WX_READOUT_COUNT }, (_, i) => i);
    assert.deepEqual(weatherReadoutsFromArray(r), {
      cloud: 0, rain: 1, wind: 2, windFrom: 3, gust: 4, temperature: 5, dewPoint: 6, humidity: 7,
      feelsLike: 8, room: 9, heating: 10, solar: 11, daylight: 12, outdoorLux: 13, elevation: 14,
      dropSize: 15, dropSpeed: 16,
    });
  });

  // A short buffer means the page and the bridge disagree; it is reported
  // instead of being read as undefined.
  it("rejects a short weather readout buffer", () => {
    assert.throws(() => weatherReadoutsFromArray(new Float64Array(WX_READOUT_COUNT - 1)), /need 17 numbers, got 16/);
  });
});

describe("weatherArgs", () => {
  // Each choice becomes its index in the bridge's tables, in the order
  // render_weather_new takes them: place, date, hour, facing, sky, seed.
  it("turns a page state into bridge arguments", () => {
    assert.deepEqual(
      weatherArgs({ place: "tromso", date: "dec", hour: 21, facing: "s", sky: "storm", seed: 56 }),
      [3, 3, 21, 2, 3, 56],
    );
  });

  // Unknown choices fall back to the page's defaults (London, June, west,
  // seeded) and a bad seed to the default seed, never to -1 or NaN.
  it("falls back to the weather defaults for unknown choices", () => {
    assert.deepEqual(weatherArgs({ hour: "6", seed: -4 }), [0, 1, 6, 3, 0, DEFAULT_SEED]);
  });

  // The JS sky list matches the Rust SKIES table, and the default seed is
  // the one weather_scene.rs starts with.
  it("matches the bridge's sky table and seed", () => {
    assert.deepEqual(SKIES, ["seeded", "clear", "overcast", "storm"]);
    assert.equal(DEFAULT_SEED, 216);
  });
});

/** Fake bridge exports: one view with one 3-vertex mesh. */
function fakeExports() {
  const memory = { buffer: new ArrayBuffer(1024) };
  new Float32Array(memory.buffer, 0, 9).set([0, 1, 2, 3, 4, 5, 6, 7, 8]);
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 256, 4).set([1, 2, 3, 4]);
  new Float64Array(memory.buffer, 512, WX_READOUT_COUNT).set(Array.from({ length: WX_READOUT_COUNT }, (_, i) => i / 2));
  const calls = [];
  const w = {
    memory,
    render_weather_new: (...a) => { calls.push(["new", ...a]); return 7; },
    render_weather_set: (...a) => { calls.push(["set", ...a]); return 0; },
    render_weather_tick: (...a) => { calls.push(["tick", ...a]); return 0; },
    render_weather_mesh_count: () => 1,
    render_weather_mesh_vertices_ptr: () => 0, render_weather_mesh_vertices_len: () => 9,
    render_weather_mesh_indices_ptr: () => 128, render_weather_mesh_indices_len: () => 3,
    render_weather_encode: (...a) => { calls.push(["encode", ...a]); return 4; },
    render_weather_commands_ptr: () => 256,
    render_weather_readouts: () => WX_READOUT_COUNT, render_weather_readouts_ptr: () => 512,
    render_weather_orbit: (...a) => { calls.push(["orbit", ...a]); return 0; },
    render_weather_zoom: (...a) => { calls.push(["zoom", ...a]); return 0; },
    render_weather_free: (h) => { calls.push(["free", h]); return -1; },
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("weatherClass", () => {
  // The class passes the page state to the bridge as indices, ticks the
  // curtain, copies meshes, frames and readouts out of linear memory, and
  // forwards camera moves to the view's handle.
  it("drives the weather bridge exports for one view", () => {
    const { w, calls } = fakeExports();
    const Weather = weatherClass(w, check);
    const v = new Weather({ sky: "clear" });
    assert.deepEqual(calls[0], ["new", 0, 1, 9, 3, 1, 216]);
    v.set({ place: "quito", date: "mar", hour: 20, facing: "n", sky: "overcast", seed: 3 });
    assert.deepEqual(calls[1], ["set", 7, 1, 0, 20, 0, 2, 3]);
    v.tick(0.05);
    assert.deepEqual(calls[2], ["tick", 7, 0.05]);
    const [m] = v.meshes();
    assert.deepEqual([...m.vertices], [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert.deepEqual([...m.indices], [0, 1, 2]);
    assert.deepEqual([...v.frame(320, 200)], [1, 2, 3, 4]);
    assert.equal(v.readouts().rain, 0.5);
    v.orbit(10, 5);
    v.zoom(0.9);
    assert.deepEqual(calls.slice(-2), [["orbit", 7, 10, 5], ["zoom", 7, 0.9]]);
  });

  // A failing status from the bridge surfaces as a thrown error, so a
  // freed view is not silently reused.
  it("throws when the weather bridge refuses", () => {
    const { w } = fakeExports();
    const v = new (weatherClass(w, check))();
    assert.throws(() => v.free(), /status -1/);
  });
});
