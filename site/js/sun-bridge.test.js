import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DATES, FACINGS, HAZES, PHASES, PLACES, SU_READOUT_COUNT, sunArgs, sunClass, sunReadoutsFromArray } from "./sun-bridge.js";

describe("sunReadoutsFromArray", () => {
  // Every slot gets its name, in the order sun.rs writes them: the sun's
  // thirteen (the sun's colour gathered from three), then the moon's nine,
  // with the phase number turned into its name.
  it("names every sun and moon readout slot", () => {
    const r = [61.9, 180, 95000, 18000, 3.8, 12, 20.2, 16.4, 23.44, 1.13, 1, 0.9, 0.8,
      58.2, 131, 0.99, 4, 0.26, 0.22, 14.9, 7.6, 0.001];
    assert.deepEqual(sunReadoutsFromArray(r), {
      elevation: 61.9, azimuth: 180, sunLux: 95000, skyLux: 18000,
      sunrise: 3.8, noon: 12, sunset: 20.2, dayLength: 16.4,
      declination: 23.44, airMass: 1.13, color: [1, 0.9, 0.8],
      moonAltitude: 58.2, moonAzimuth: 131, moonLit: 0.99, moonPhase: "Full",
      moonLux: 0.26, moonLuxLevel: 0.22, moonrise: 14.9, moonset: 7.6, glowLux: 0.001,
    });
  });

  // A phase number the page does not know shows as a dash, not "undefined".
  it("shows an unknown moon phase as a dash", () => {
    const r = new Array(SU_READOUT_COUNT).fill(0);
    r[16] = 9;
    assert.equal(sunReadoutsFromArray(r).moonPhase, "—");
    r[16] = 0;
    assert.equal(sunReadoutsFromArray(r).moonPhase, "New");
  });

  // A short buffer means the page and the bridge disagree; it is reported
  // instead of being read as undefined.
  it("rejects a short sun readout buffer", () => {
    assert.throws(() => sunReadoutsFromArray(new Float64Array(SU_READOUT_COUNT - 1)), /need 22 numbers, got 21/);
  });
});

describe("PHASES", () => {
  // The eight phase names, in PhaseName's order in moon.rs.
  it("lists the eight phases from new to waning crescent", () => {
    assert.equal(PHASES.length, 8);
    assert.deepEqual([PHASES[0], PHASES[4], PHASES[7]], ["New", "Full", "Waning crescent"]);
  });
});

describe("sunArgs", () => {
  // Each choice becomes its index in the bridge's tables, in the order
  // render_sun_new takes them: place, date, hour, haze, facing.
  it("turns a page state into bridge indices", () => {
    assert.deepEqual(sunArgs({ place: "tromso", date: "dec", hour: 9.5, haze: "hazy", facing: "s" }), [3, 3, 9.5, 2, 2]);
  });

  // An unknown choice falls back to the page's default (London, June,
  // clear, west) rather than becoming -1.
  it("falls back to defaults for unknown choices", () => {
    assert.deepEqual(sunArgs({ hour: "6" }), [0, 1, 6, 1, 3]);
  });

  // The JS lists match the Rust tables entry for entry.
  it("offers as many choices as the bridge tables", () => {
    assert.deepEqual([PLACES.length, DATES.length, HAZES.length, FACINGS.length], [4, 7, 3, 4]);
  });

  // The three moon nights follow the four seasons, as in DATES in
  // sun_scene.rs.
  it("puts the moon nights after the seasons", () => {
    assert.deepEqual(sunArgs({ date: "fullmoon" }).slice(0, 2), [0, 4]);
    assert.deepEqual(sunArgs({ date: "crescent" }).slice(0, 2), [0, 6]);
  });
});

/** Fake bridge exports: one view with one 3-vertex mesh. */
function fakeExports() {
  const memory = { buffer: new ArrayBuffer(1024) };
  new Float32Array(memory.buffer, 0, 9).set([0, 1, 2, 3, 4, 5, 6, 7, 8]);
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 256, 4).set([1, 2, 3, 4]);
  new Float64Array(memory.buffer, 512, 22).set([10, 250, 1, 2, 3, 12, 21, 18, 23.4, 5.6, 1, 0.5, 0.2,
    -12, 40, 0.1, 7, 0, 0, 3.5, 15.2, 0.001]);
  const calls = [];
  const w = {
    memory,
    render_sun_new: (...a) => { calls.push(["new", ...a]); return 5; },
    render_sun_set: (...a) => { calls.push(["set", ...a]); return 0; },
    render_sun_mesh_count: () => 1,
    render_sun_mesh_vertices_ptr: () => 0, render_sun_mesh_vertices_len: () => 9,
    render_sun_mesh_indices_ptr: () => 128, render_sun_mesh_indices_len: () => 3,
    render_sun_encode: (...a) => { calls.push(["encode", ...a]); return 4; },
    render_sun_commands_ptr: () => 256,
    render_sun_readouts: () => 22, render_sun_readouts_ptr: () => 512,
    render_sun_orbit: (...a) => { calls.push(["orbit", ...a]); return 0; },
    render_sun_zoom: (...a) => { calls.push(["zoom", ...a]); return 0; },
    render_sun_free: (h) => { calls.push(["free", h]); return -1; },
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("sunClass", () => {
  // The class passes the page state to the bridge as indices, copies
  // meshes, frames and readouts out of linear memory, and forwards camera
  // moves to the view's handle.
  it("drives the bridge exports for one view", () => {
    const { w, calls } = fakeExports();
    const Sun = sunClass(w, check);
    const v = new Sun({ place: "quito" });
    assert.deepEqual(calls[0], ["new", 1, 1, 17, 1, 3]);
    v.set({ place: "sydney", date: "sep", hour: 8, haze: "crisp", facing: "n" });
    assert.deepEqual(calls[1], ["set", 5, 2, 2, 8, 0, 0]);
    const [m] = v.meshes();
    assert.deepEqual([...m.vertices], [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert.deepEqual([...m.indices], [0, 1, 2]);
    assert.deepEqual([...v.frame(320, 200)], [1, 2, 3, 4]);
    assert.equal(v.readouts().azimuth, 250);
    assert.equal(v.readouts().moonPhase, "Waning crescent");
    v.orbit(10, 5);
    v.zoom(0.9);
    assert.deepEqual(calls.slice(-2), [["orbit", 5, 10, 5], ["zoom", 5, 0.9]]);
  });

  // A failing status from the bridge surfaces as a thrown error, so a
  // freed view is not silently reused.
  it("throws when the bridge refuses", () => {
    const { w } = fakeExports();
    const v = new (sunClass(w, check))();
    assert.throws(() => v.free(), /status -1/);
  });
});
