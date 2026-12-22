import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { CAM_READOUT_COUNT, cameraClass, cameraReadoutsFromArray } from "./camera-bridge.js";

describe("cameraReadoutsFromArray", () => {
  // Every slot gets its name, in the order camera.rs writes them: EV, the
  // exposure multiplier, then each surface's luminance and exposed value.
  it("names every camera readout slot", () => {
    assert.deepEqual(cameraReadoutsFromArray([6.2, 0.013, 12665, 165, 0.02, 0.0003, 0.05]), {
      ev100: 6.2,
      exposure: 0.013,
      bulbNits: 12665,
      bulbValue: 165,
      windowNits: 0.02,
      windowValue: 0.0003,
      wallValue: 0.05,
    });
  });

  // A short buffer means the page and the bridge disagree; it is reported
  // instead of being read as undefined.
  it("rejects a short camera readout buffer", () => {
    assert.throws(() => cameraReadoutsFromArray(new Float64Array(CAM_READOUT_COUNT - 1)), /need 7 numbers, got 6/);
  });

  // A longer buffer is fine: only the first seven slots have names.
  it("ignores extra trailing numbers", () => {
    const r = cameraReadoutsFromArray([1, 2, 3, 4, 5, 6, 7, 99]);
    assert.equal(r.wallValue, 7);
    assert.equal(Object.keys(r).length, 7);
  });
});

/** Fake bridge exports: one view with one 3-vertex mesh. */
function fakeExports({ meshCount = 1 } = {}) {
  const memory = { buffer: new ArrayBuffer(1024) };
  new Float32Array(memory.buffer, 0, 9).set([0, 1, 2, 3, 4, 5, 6, 7, 8]);
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 256, 4).set([1, 2, 3, 4]);
  new Float64Array(memory.buffer, 512, 7).set([10, 0.5, 100, 50, 6000, 3000, 0.1]);
  const calls = [];
  const w = {
    memory,
    render_camera_new: (...a) => { calls.push(["new", ...a]); return 3; },
    render_camera_mesh_count: () => meshCount,
    render_camera_mesh_vertices_ptr: () => 0, render_camera_mesh_vertices_len: () => 9,
    render_camera_mesh_indices_ptr: () => 128, render_camera_mesh_indices_len: () => 3,
    render_camera_encode: (...a) => { calls.push(["encode", ...a]); return 4; },
    render_camera_commands_ptr: () => 256,
    render_camera_readouts: () => 7, render_camera_readouts_ptr: () => 512,
    render_camera_orbit: (...a) => { calls.push(["orbit", ...a]); return 0; },
    render_camera_zoom: (...a) => { calls.push(["zoom", ...a]); return 0; },
    render_camera_set_lens: (...a) => { calls.push(["set_lens", ...a]); return 0; },
    render_camera_step: (...a) => { calls.push(["step", ...a]); return 0; },
    render_camera_focus_m: (h) => { calls.push(["focus_m", h]); return 2.45; },
    render_camera_set_mode: (...a) => { calls.push(["set_mode", ...a]); return 0; },
    render_camera_set_blades: (...a) => { calls.push(["set_blades", ...a]); return 0; },
    render_mem_alloc: (size) => { calls.push(["alloc", size]); return 640; },
    render_mem_free: (ptr, size) => { calls.push(["free_mem", ptr, size]); },
    render_camera_metered: (h, ptr) => {
      calls.push(["metered", h, ptr]);
      new Float64Array(memory.buffer, ptr, 2).set([1 / 30, 1470]);
      return 0;
    },
    render_camera_free: (h) => { calls.push(["free", h]); return -1; },
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("cameraClass", () => {
  // With no options the camera starts at the page's "room" exposure
  // (f/2, 1/30 s, ISO 800) at night with bloom on; booleans cross the
  // bridge as 0 and 1.
  it("passes the dials through with room defaults", () => {
    const { w, calls } = fakeExports();
    const Camera = cameraClass(w, check);
    assert.equal(new Camera().handle, 3);
    new Camera({ aperture: 8, shutter: 1 / 250, iso: 100, daylight: true, bloom: false });
    assert.deepEqual(calls, [["new", 2, 1 / 30, 800, 0, 1], ["new", 8, 1 / 250, 100, 1, 0]]);
  });

  // Meshes and frames are copied out of linear memory, so later wasm
  // calls that move or reuse that memory cannot change them.
  it("copies meshes and frames out of linear memory", () => {
    const { w } = fakeExports();
    const view = new (cameraClass(w, check))();
    const [m] = view.meshes();
    const frame = view.frame(320, 200);
    new Uint32Array(w.memory.buffer).fill(0);
    assert.deepEqual(Array.from(m.vertices), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert.deepEqual(Array.from(m.indices), [0, 1, 2]);
    assert.deepEqual(Array.from(frame), [1, 2, 3, 4]);
  });

  // Readouts come back named, straight from the buffer the bridge filled.
  it("reads named readouts", () => {
    const { w } = fakeExports();
    const r = new (cameraClass(w, check))().readouts();
    assert.equal(r.ev100, 10);
    assert.equal(r.windowValue, 3000);
  });

  // Orbit and zoom forward to the bridge with the handle; an error status
  // (here from free) is thrown by `check` instead of ignored.
  it("forwards orbit and zoom and throws on error status", () => {
    const { w, calls } = fakeExports();
    const view = new (cameraClass(w, check))();
    view.orbit(10, -5);
    view.zoom(0.8);
    assert.deepEqual(calls.slice(1), [["orbit", 3, 10, -5], ["zoom", 3, 0.8]]);
    assert.throws(() => view.free(), /status -1/);
  });

  // setLens, step, and focusM forward physical-camera controls through the bridge exports.
  it("forwards setLens step and focusM to bridge exports", () => {
    const { w, calls } = fakeExports();
    const view = new (cameraClass(w, check))();
    view.setLens({ aperture: 1.8, shutter: 1 / 60, iso: 200, focus: 1.65, autofocus: true, grading: 1 });
    view.step(0.016);
    assert.equal(view.focusM(), 2.45);
    assert.deepEqual(calls.slice(1), [
      ["set_lens", 3, 1.8, 1 / 60, 200, 1.65, 1, 1],
      ["step", 3, 0.016],
      ["focus_m", 3],
    ]);
  });

  // setMode, setBlades, and metered forward exposure mode, blade count, and metered readout through linear memory.
  it("forwards setMode setBlades and metered through linear memory", () => {
    const { w, calls } = fakeExports();
    const view = new (cameraClass(w, check))();
    view.setMode(1);
    view.setBlades(6);
    const m = view.metered();
    assert.deepEqual(m, { shutterS: 1 / 30, iso: 1470 });
    assert.deepEqual(calls.slice(1), [
      ["set_mode", 3, 1],
      ["set_blades", 3, 6],
      ["alloc", 16],
      ["metered", 3, 640],
      ["free_mem", 640, 16],
    ]);
  });
});
