import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { NIGHT_MODES, NIGHT_READOUT_COUNT, nightClass, nightReadoutsFromArray } from "./night-bridge.js";

describe("nightReadoutsFromArray", () => {
  // Every slot gets its name, in the order night.rs writes them: the mode
  // number (named), the light on the chart, the eye's adaptation
  // luminance, the cones' share, the red patch's surviving colour, the
  // acuity, the simulated seconds and whether night vision is on.
  it("names every night readout slot", () => {
    assert.deepEqual(nightReadoutsFromArray([2, 0.1, 0.004, 0, 0, 5.3, 30, 1]), {
      mode: "hall",
      lux: 0.1,
      adaptation: 0.004,
      cones: 0,
      redColour: 0,
      acuity: 5.3,
      seconds: 30,
      vision: true,
    });
    assert.equal(nightReadoutsFromArray([1, 0, 0, 0, 0, 0, 0, 0]).mode, "lamp");
    assert.equal(nightReadoutsFromArray([1, 0, 0, 0, 0, 0, 0, 0]).vision, false);
  });

  // A mode number the page does not know reads as the chart rather than
  // as undefined.
  it("falls back to the chart for an unknown mode number", () => {
    assert.equal(nightReadoutsFromArray([9, 0, 0, 0, 0, 0, 0, 1]).mode, "chart");
  });

  // A short buffer means the page and the bridge disagree; it is reported
  // instead of being read as undefined.
  it("rejects a short night readout buffer", () => {
    assert.throws(() => nightReadoutsFromArray(new Float64Array(NIGHT_READOUT_COUNT - 1)), /need 8 numbers, got 7/);
  });

  // The modes are listed in the bridge's order and cannot be changed by
  // a page script.
  it("lists the three modes in bridge order, frozen", () => {
    assert.deepEqual(NIGHT_MODES, ["chart", "lamp", "hall"]);
    assert.ok(Object.isFrozen(NIGHT_MODES));
  });
});

/** Fake bridge exports: one view with one 3-vertex mesh. */
function fakeExports() {
  const memory = { buffer: new ArrayBuffer(1024) };
  new Float32Array(memory.buffer, 0, 9).set([0, 1, 2, 3, 4, 5, 6, 7, 8]);
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 256, 4).set([1, 2, 3, 4]);
  new Float64Array(memory.buffer, 512, 8).set([0, 500, 27, 1, 1, 47, 0, 1]);
  const calls = [];
  const w = {
    memory,
    render_night_new: (...a) => { calls.push(["new", ...a]); return 3; },
    render_night_mesh_count: () => 1,
    render_night_mesh_vertices_ptr: () => 0, render_night_mesh_vertices_len: () => 9,
    render_night_mesh_indices_ptr: () => 128, render_night_mesh_indices_len: () => 3,
    render_night_encode: (...a) => { calls.push(["encode", ...a]); return 4; },
    render_night_commands_ptr: () => 256,
    render_night_readouts: () => 8, render_night_readouts_ptr: () => 512,
    render_night_advance: (...a) => { calls.push(["advance", ...a]); return 0; },
    render_night_orbit: (...a) => { calls.push(["orbit", ...a]); return 0; },
    render_night_zoom: (...a) => { calls.push(["zoom", ...a]); return 0; },
    render_night_free: (h) => { calls.push(["free", h]); return -1; },
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("nightClass", () => {
  // Modes cross the bridge as their index in NIGHT_MODES and the lamp and
  // vision as 1 or 0; with no options the page opens on the chart by
  // moonlight, seen by an eye, and an unknown mode becomes 0 rather than -1.
  it("passes the mode as its number and switches as one or zero", () => {
    const { w, calls } = fakeExports();
    const Night = nightClass(w, check);
    assert.equal(new Night().handle, 3);
    new Night({ mode: "lamp", lux: 5, lamp: true, vision: false });
    new Night({ mode: "attic" });
    assert.deepEqual(calls, [["new", 0, 0.1, 0, 1], ["new", 1, 5, 1, 0], ["new", 0, 0.1, 0, 1]]);
  });

  // Meshes and frames are copied out of linear memory, so later wasm
  // calls that move or reuse that memory cannot change them.
  it("copies night meshes and frames out of linear memory", () => {
    const { w } = fakeExports();
    const view = new (nightClass(w, check))();
    const [m] = view.meshes();
    const frame = view.frame(320, 200);
    new Uint32Array(w.memory.buffer).fill(0);
    assert.deepEqual(Array.from(m.vertices), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert.deepEqual(Array.from(m.indices), [0, 1, 2]);
    assert.deepEqual(Array.from(frame), [1, 2, 3, 4]);
  });

  // Readouts come back named, straight from the buffer the bridge filled.
  it("reads named night readouts", () => {
    const { w } = fakeExports();
    const r = new (nightClass(w, check))().readouts();
    assert.equal(r.mode, "chart");
    assert.equal(r.lux, 500);
    assert.equal(r.cones, 1);
    assert.equal(r.vision, true);
  });

  // Advance (with its catch-up flag as 1 or 0), orbit and zoom forward to
  // the bridge with the handle; an error status (here from free) is
  // thrown by `check` instead of ignored.
  it("forwards advance, orbit and zoom and throws on error status", () => {
    const { w, calls } = fakeExports();
    const view = new (nightClass(w, check))();
    view.advance(0.25);
    view.advance(150, true);
    view.orbit(10, -5);
    view.zoom(0.8);
    assert.deepEqual(calls.slice(1), [
      ["advance", 3, 0.25, 0], ["advance", 3, 150, 1], ["orbit", 3, 10, -5], ["zoom", 3, 0.8],
    ]);
    assert.throws(() => view.free(), /status -1/);
  });
});
