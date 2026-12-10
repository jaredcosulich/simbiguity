import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  MAT_READOUT_COUNT,
  materialsClass,
  materialsReadoutsFromArray,
} from "./materials-bridge.js";

describe("materialsReadoutsFromArray", () => {
  // The five readout slots map to lights, lumens, candela, lux and EV100.
  it("names every materials readout slot", () => {
    assert.equal(MAT_READOUT_COUNT, 5);
    assert.deepEqual(materialsReadoutsFromArray([1, 800, 63.66, 63.66, 4]), {
      lights: 1,
      lumens: 800,
      candela: 63.66,
      lux: 63.66,
      ev100: 4,
    });
  });

  // A short buffer raises a RangeError instead of producing undefined fields.
  it("rejects a short materials readout buffer", () => {
    assert.throws(
      () => materialsReadoutsFromArray(new Float64Array(MAT_READOUT_COUNT - 1)),
      (e) => e instanceof RangeError && /need 5 numbers, got 4/.test(e.message),
    );
  });
});

/** Fake bridge exports for the materials demo and photo mode. */
function fakeExports() {
  const memory = { buffer: new ArrayBuffer(1024) };
  new Float32Array(memory.buffer, 0, 6).set([1, 2, 3, 0, 1, 0]);
  new Uint32Array(memory.buffer, 64, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 128, 4).set([10, 20, 30, 40]);
  new Float64Array(memory.buffer, 256, 5).set([1, 800, 63.66, 15.91, 4]);
  new Uint8ClampedArray(memory.buffer, 512, 8).set([10, 20, 30, 255, 40, 50, 60, 255]);
  new Float32Array(memory.buffer, 640, 6).set([0.25, 0.5, 1, 0, 0, 1]);
  new Uint8Array(memory.buffer, 768, 4).set([200, 200, 200, 255]);
  const calls = [];
  const rec = (name, ret = 0) => (...a) => { calls.push([name, ...a]); return ret; };
  const w = {
    memory,
    render_materials_new: rec("new", 7),
    render_materials_mesh_count: () => 1,
    render_materials_mesh_vertices_ptr: () => 0,
    render_materials_mesh_vertices_len: () => 6,
    render_materials_mesh_surface_ptr: () => 640,
    render_materials_mesh_surface_len: () => 6,
    render_materials_mesh_indices_ptr: () => 64,
    render_materials_mesh_indices_len: () => 3,
    render_materials_texture_count: () => 1,
    render_materials_texture_width: () => 1,
    render_materials_texture_height: () => 1,
    render_materials_texture_srgb: () => 0,
    render_materials_texture_pixels_ptr: () => 768,
    render_materials_texture_pixels_len: () => 4,
    render_materials_orbit: rec("orbit"),
    render_materials_zoom: rec("zoom"),
    render_materials_encode: rec("encode", 4),
    render_materials_commands_ptr: () => 128,
    render_materials_readouts: () => 5,
    render_materials_readouts_ptr: () => 256,
    render_materials_check_lights: (n) => (n <= 8 ? 0 : -6),
    render_materials_free: rec("free"),
    render_photo_scene: rec("photo_scene"),
    render_photo_begin: rec("photo_begin"),
    render_photo_step: rec("photo_step", 3),
    render_photo_progress: () => 2.5,
    render_photo_pixels_ptr: () => 512,
    render_photo_pixels_len: () => 8,
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("materialsClass", () => {
  // Constructor forwards distance and light count with sensible defaults.
  it("constructs with distance and light count", () => {
    const { w, calls } = fakeExports();
    const Materials = materialsClass(w, check);
    const v1 = new Materials();
    const v2 = new Materials({ distance: 2, lights: 8 });
    assert.equal(v1.handle, 7);
    assert.equal(v2.handle, 7);
    assert.deepEqual(calls, [["new", 1, 1], ["new", 2, 8]]);
  });

  // Photo controls forward scene preset, begin dimensions, budget, progress and copy RGBA pixels out of linear memory.
  it("forwards photo mode calls and copies pixels out of linear memory", () => {
    const { w, calls } = fakeExports();
    const view = new (materialsClass(w, check))();
    view.setPhotoScene(1);
    view.photoBegin(2, 1);
    assert.equal(view.photoStep(8), 3);
    assert.equal(view.photoProgress(), 2.5);
    const pixels = view.photoPixels();
    new Uint8Array(w.memory.buffer).fill(0);
    assert.deepEqual(Array.from(pixels), [10, 20, 30, 255, 40, 50, 60, 255]);
    assert.deepEqual(calls.slice(1), [
      ["photo_scene", 7, 1],
      ["photo_begin", 7, 2, 1],
      ["photo_step", 7, 8],
    ]);
  });

  // Meshes, frames and readouts are copied out of linear memory and survive subsequent memory overwrites.
  it("copies meshes frames and readouts out of linear memory", () => {
    const { w } = fakeExports();
    const view = new (materialsClass(w, check))();
    const [m] = view.meshes();
    const [t] = view.textures();
    const frame = view.frame(320, 200);
    const r = view.readouts();
    new Uint32Array(w.memory.buffer).fill(0);
    assert.deepEqual(Array.from(m.vertices), [1, 2, 3, 0, 1, 0]);
    assert.deepEqual(Array.from(m.surface), [0.25, 0.5, 1, 0, 0, 1]);
    assert.deepEqual(Array.from(m.indices), [0, 1, 2]);
    assert.deepEqual(Array.from(t.pixels), [200, 200, 200, 255]);
    assert.equal(t.srgb, false);
    assert.deepEqual(Array.from(frame), [10, 20, 30, 40]);
    assert.equal(r.lumens, 800);
    assert.equal(r.ev100, 4);
  });

  // checkLights returns null up to eight lights and the error message beyond eight.
  it("checks light counts and surfaces refusals", () => {
    const { w } = fakeExports();
    const Materials = materialsClass(w, check);
    assert.equal(Materials.checkLights(8), null);
    assert.equal(Materials.checkLights(9), "status -6");
  });

  // Error statuses from bridge exports throw through check instead of silently failing.
  it("throws on negative bridge status codes", () => {
    const { w } = fakeExports();
    w.render_photo_step = () => -4;
    const view = new (materialsClass(w, check))();
    assert.throws(() => view.photoStep(8), /status -4/);
  });
});
