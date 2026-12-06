import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { AIR_READOUT_COUNT, AIR_ROOMS, airClass, airReadoutsFromArray } from "./air-bridge.js";

describe("airReadoutsFromArray", () => {
  // Every slot gets its name, in the order air.rs writes them: the room
  // number (named), whether the air is on, the extinction per metre, the
  // light left after 10 m, the visibility in metres, the mote count and
  // the simulated seconds. Fog with σ = 0.1 per metre lets e^−1 through.
  it("names every air readout slot", () => {
    assert.deepEqual(airReadoutsFromArray([2, 1, 0.1, 0.3679, 39.12, 0, 0]), {
      room: "hallway",
      air: true,
      extinction: 0.1,
      through10m: 0.3679,
      visibility: 39.12,
      motes: 0,
      seconds: 0,
    });
    assert.equal(airReadoutsFromArray([1, 0, 0, 1, 0, 0, 0]).room, "study");
    assert.equal(airReadoutsFromArray([1, 0, 0, 1, 0, 0, 0]).air, false);
  });

  // A room number the page does not know reads as the default room rather
  // than as undefined.
  it("falls back to the sunbeam room for an unknown number", () => {
    assert.equal(airReadoutsFromArray([9, 1, 0, 0, 0, 0, 0]).room, "sunbeam");
  });

  // A short buffer means the page and the bridge disagree; it is reported
  // instead of being read as undefined.
  it("rejects a short air readout buffer", () => {
    assert.throws(() => airReadoutsFromArray(new Float64Array(AIR_READOUT_COUNT - 1)), /need 7 numbers, got 6/);
  });
});

/** Fake bridge exports: one view with one 3-vertex mesh. */
function fakeExports() {
  const memory = { buffer: new ArrayBuffer(1024) };
  new Float32Array(memory.buffer, 0, 9).set([0, 1, 2, 3, 4, 5, 6, 7, 8]);
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 256, 4).set([1, 2, 3, 4]);
  new Float64Array(memory.buffer, 512, 7).set([0, 1, 0.02, 0.8187, 195.6, 400, 4]);
  const calls = [];
  const w = {
    memory,
    render_air_new: (...a) => { calls.push(["new", ...a]); return 3; },
    render_air_mesh_count: () => 1,
    render_air_mesh_vertices_ptr: () => 0, render_air_mesh_vertices_len: () => 9,
    render_air_mesh_indices_ptr: () => 128, render_air_mesh_indices_len: () => 3,
    render_air_encode: (...a) => { calls.push(["encode", ...a]); return 4; },
    render_air_commands_ptr: () => 256,
    render_air_readouts: () => 7, render_air_readouts_ptr: () => 512,
    render_air_advance: (...a) => { calls.push(["advance", ...a]); return 0; },
    render_air_orbit: (...a) => { calls.push(["orbit", ...a]); return 0; },
    render_air_zoom: (...a) => { calls.push(["zoom", ...a]); return 0; },
    render_air_free: (h) => { calls.push(["free", h]); return -1; },
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("airClass", () => {
  // Rooms cross the bridge as their index in AIR_ROOMS and the air as 1
  // or 0; with no options the page opens on the sunbeam with its air on,
  // and an unknown room name becomes room 0 rather than -1.
  it("passes the room as its number and the air as one or zero", () => {
    const { w, calls } = fakeExports();
    const Air = airClass(w, check);
    assert.equal(new Air().handle, 3);
    new Air({ room: "hallway", air: false });
    new Air({ room: "attic" });
    assert.deepEqual(calls, [["new", 0, 1], ["new", AIR_ROOMS.indexOf("hallway"), 0], ["new", 0, 1]]);
  });

  // Meshes and frames are copied out of linear memory, so later wasm
  // calls that move or reuse that memory cannot change them.
  it("copies air meshes and frames out of linear memory", () => {
    const { w } = fakeExports();
    const view = new (airClass(w, check))();
    const [m] = view.meshes();
    const frame = view.frame(320, 200);
    new Uint32Array(w.memory.buffer).fill(0);
    assert.deepEqual(Array.from(m.vertices), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert.deepEqual(Array.from(m.indices), [0, 1, 2]);
    assert.deepEqual(Array.from(frame), [1, 2, 3, 4]);
  });

  // Readouts come back named, straight from the buffer the bridge filled.
  it("reads named air readouts", () => {
    const { w } = fakeExports();
    const r = new (airClass(w, check))().readouts();
    assert.equal(r.room, "sunbeam");
    assert.equal(r.motes, 400);
    assert.equal(r.seconds, 4);
  });

  // Advance, orbit and zoom forward to the bridge with the handle; an
  // error status (here from free) is thrown by `check` instead of ignored.
  it("forwards advance, orbit and zoom and throws on error status", () => {
    const { w, calls } = fakeExports();
    const view = new (airClass(w, check))();
    view.advance(0.25);
    view.orbit(10, -5);
    view.zoom(0.8);
    assert.deepEqual(calls.slice(1), [["advance", 3, 0.25], ["orbit", 3, 10, -5], ["zoom", 3, 0.8]]);
    assert.throws(() => view.free(), /status -1/);
  });
});
