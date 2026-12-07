import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { ROOMS, SH_READOUT_COUNT, shadowsClass, shadowsReadoutsFromArray } from "./shadows-bridge.js";

describe("shadowsReadoutsFromArray", () => {
  // Every slot gets its name, in the order shadows.rs writes them: the
  // room number (named), the light size, the seat penumbra in cm and how
  // far the seat is below the bulb.
  it("names every shadows readout slot", () => {
    assert.deepEqual(shadowsReadoutsFromArray([0, 0.05, 2.08, 1.13]), {
      room: "bulb",
      size: 0.05,
      penumbraCm: 2.08,
      seatDrop: 1.13,
    });
    assert.equal(shadowsReadoutsFromArray([1, 0.27, 0, 1.13]).room, "window");
    assert.equal(shadowsReadoutsFromArray([2, 0.05, 0, 1.13]).room, "lattice");
  });

  // A room number the page does not know reads as the default room rather
  // than as undefined.
  it("falls back to the bulb room for an unknown number", () => {
    assert.equal(shadowsReadoutsFromArray([7, 0, 0, 0]).room, "bulb");
  });

  // A short buffer means the page and the bridge disagree; it is reported
  // instead of being read as undefined.
  it("rejects a short shadows readout buffer", () => {
    assert.throws(() => shadowsReadoutsFromArray(new Float64Array(SH_READOUT_COUNT - 1)), /need 4 numbers, got 3/);
  });
});

/** Fake bridge exports: one view with one 3-vertex mesh. */
function fakeExports() {
  const memory = { buffer: new ArrayBuffer(1024) };
  new Float32Array(memory.buffer, 0, 9).set([0, 1, 2, 3, 4, 5, 6, 7, 8]);
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 256, 4).set([1, 2, 3, 4]);
  new Float64Array(memory.buffer, 512, 4).set([1, 0.27, 0, 1.13]);
  const calls = [];
  const w = {
    memory,
    render_shadows_new: (...a) => { calls.push(["new", ...a]); return 5; },
    render_shadows_mesh_count: () => 1,
    render_shadows_mesh_vertices_ptr: () => 0, render_shadows_mesh_vertices_len: () => 9,
    render_shadows_mesh_indices_ptr: () => 128, render_shadows_mesh_indices_len: () => 3,
    render_shadows_encode: (...a) => { calls.push(["encode", ...a]); return 4; },
    render_shadows_commands_ptr: () => 256,
    render_shadows_readouts: () => 4, render_shadows_readouts_ptr: () => 512,
    render_shadows_orbit: (...a) => { calls.push(["orbit", ...a]); return 0; },
    render_shadows_zoom: (...a) => { calls.push(["zoom", ...a]); return 0; },
    render_shadows_free: (h) => { calls.push(["free", h]); return -1; },
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("shadowsClass", () => {
  // Rooms cross the bridge as their index in ROOMS; with no options the
  // page opens on the bulb room at the medium size, and an unknown room
  // name becomes room 0 rather than -1.
  it("passes the room as its number and the size through", () => {
    const { w, calls } = fakeExports();
    const Shadows = shadowsClass(w, check);
    assert.equal(new Shadows().handle, 5);
    new Shadows({ room: "lattice", size: 0 });
    new Shadows({ room: "attic", size: 1 });
    assert.deepEqual(calls, [["new", 0, 2], ["new", ROOMS.indexOf("lattice"), 0], ["new", 0, 1]]);
  });

  // Meshes and frames are copied out of linear memory, so later wasm
  // calls that move or reuse that memory cannot change them.
  it("copies shadow meshes and frames out of linear memory", () => {
    const { w } = fakeExports();
    const view = new (shadowsClass(w, check))();
    const [m] = view.meshes();
    const frame = view.frame(320, 200);
    new Uint32Array(w.memory.buffer).fill(0);
    assert.deepEqual(Array.from(m.vertices), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert.deepEqual(Array.from(m.indices), [0, 1, 2]);
    assert.deepEqual(Array.from(frame), [1, 2, 3, 4]);
  });

  // Readouts come back named, straight from the buffer the bridge filled.
  it("reads named shadows readouts", () => {
    const { w } = fakeExports();
    const r = new (shadowsClass(w, check))().readouts();
    assert.equal(r.room, "window");
    assert.equal(r.size, 0.27);
  });

  // Orbit and zoom forward to the bridge with the handle; an error status
  // (here from free) is thrown by `check` instead of ignored.
  it("forwards shadow view orbit and zoom and throws on error status", () => {
    const { w, calls } = fakeExports();
    const view = new (shadowsClass(w, check))();
    view.orbit(10, -5);
    view.zoom(0.8);
    assert.deepEqual(calls.slice(1), [["orbit", 5, 10, -5], ["zoom", 5, 0.8]]);
    assert.throws(() => view.free(), /status -1/);
  });
});
