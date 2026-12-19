import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  LANDSCAPE_READOUT_COUNT,
  LANDSCAPE_VIEWS,
  LANDSCAPE_WORLDS,
  landscapeClass,
  landscapeReadoutsFromArray,
} from "./landscape-bridge.js";

describe("landscapeReadoutsFromArray", () => {
  // Names every slot in the exact order landscape.rs writes them.
  it("names every landscape readout slot", () => {
    const raw = [
      10.5, 62.2, -30.0, 60.5,
      12.0, 45.0, 2.0, 0.874,
      0.95, 0.90, 0.78,
      7, 16807, 15, 80, 900,
    ];
    assert.deepEqual(landscapeReadoutsFromArray(raw), {
      eye: { x: 10.5, y: 62.2, z: -30.0 },
      groundY: 60.5,
      hour: 12.0,
      sunElevationDeg: 45.0,
      turbidity: 2.0,
      transmittance10kmG: 0.874,
      transmittance4km: [0.95, 0.90, 0.78],
      clipmapRings: 7,
      clipmapVertices: 16807,
      lod0Count: 15,
      lodCoarseCount: 80,
      impostorCount: 900,
    });
  });

  // Rejects a short readout array instead of returning undefined fields.
  it("rejects a short landscape readout buffer", () => {
    assert.throws(
      () => landscapeReadoutsFromArray(new Float64Array(LANDSCAPE_READOUT_COUNT - 1)),
      /need 16 numbers, got 15/,
    );
  });
});

function fakeExports() {
  const memory = { buffer: new ArrayBuffer(2048) };
  new Float32Array(memory.buffer, 0, 6).set([1, 2, 3, 0, 1, 0]);
  new Float32Array(memory.buffer, 64, 6).set([0, 0, 1, 0, 0, 1]);
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Uint8Array(memory.buffer, 256, 4).set([200, 180, 160, 255]);
  new Uint32Array(memory.buffer, 384, 4).set([10, 20, 30, 40]);
  new Float64Array(memory.buffer, 512, 16).set([
    0, 58, 0, 56,
    17.75, 2.5, 2.0, 0.88,
    0.96, 0.91, 0.80,
    7, 16807, 10, 20, 300,
  ]);
  const calls = [];
  const w = {
    memory,
    render_landscape_new: (...a) => { calls.push(["new", ...a]); return 5; },
    render_landscape_mesh_count: () => 2,
    render_landscape_mesh_vertices_len: () => 6,
    render_landscape_mesh_vertices_ptr: () => 0,
    render_landscape_mesh_indices_len: () => 3,
    render_landscape_mesh_indices_ptr: () => 128,
    render_landscape_mesh_surface_len: (_, i) => (i === 1 ? 6 : 0),
    render_landscape_mesh_surface_ptr: () => 64,
    render_landscape_texture_count: () => 1,
    render_landscape_texture_width: () => 1,
    render_landscape_texture_height: () => 1,
    render_landscape_texture_srgb: () => 1,
    render_landscape_texture_pixels_len: () => 4,
    render_landscape_texture_pixels_ptr: () => 256,
    render_landscape_set_sky: (...a) => { calls.push(["setSky", ...a]); return 0; },
    render_landscape_set_rain: (...a) => { calls.push(["setRain", ...a]); return 0; },
    render_landscape_set_view: (...a) => { calls.push(["setView", ...a]); return 0; },
    render_landscape_set_world: (...a) => { calls.push(["setWorld", ...a]); return 0; },
    render_landscape_set_debug_rings: (...a) => { calls.push(["setRings", ...a]); return 0; },
    render_landscape_look: (...a) => { calls.push(["look", ...a]); return 0; },
    render_landscape_step: (...a) => { calls.push(["step", ...a]); return 0; },
    render_landscape_reset: (...a) => { calls.push(["reset", ...a]); return 0; },
    render_landscape_encode: (...a) => { calls.push(["encode", ...a]); return 4; },
    render_landscape_commands_ptr: () => 384,
    render_landscape_readouts: () => 16,
    render_landscape_readouts_ptr: () => 512,
    render_landscape_free: (h) => { calls.push(["free", h]); return -1; },
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("landscapeClass", () => {
  // Passes default and explicit options across the bridge with enum codes and rain.
  it("constructs with mapped view and world enum codes", () => {
    const { w, calls } = fakeExports();
    const Landscape = landscapeClass(w, check);
    const v = new Landscape({ hour: 17.75, turbidity: 3.0, view: "wet-valley", world: "empty", rings: true, rain: 0.95 });
    assert.equal(v.handle, 5);
    assert.equal(LANDSCAPE_VIEWS.path, 2);
    assert.equal(LANDSCAPE_VIEWS.cliff, 3);
    assert.equal(LANDSCAPE_VIEWS["wet-valley"], 4);
    assert.equal(LANDSCAPE_VIEWS["fly-2km"], 5);
    assert.deepEqual(calls, [
      ["new", 17.75, 3.0, LANDSCAPE_VIEWS["wet-valley"], LANDSCAPE_WORLDS.empty, 1],
      ["setRain", 5, 0.95],
    ]);
  });

  // Copies meshes, optional surface buffers, textures and frames out of WASM linear memory.
  it("copies meshes, textures and frames out of linear memory", () => {
    const { w } = fakeExports();
    const view = new (landscapeClass(w, check))();
    const meshes = view.meshes();
    const textures = view.textures();
    const frame = view.frame(640, 400);
    new Uint8Array(w.memory.buffer).fill(0);

    assert.equal(meshes.length, 2);
    assert.equal(meshes[0].surface, null);
    assert.deepEqual(Array.from(meshes[1].surface), [0, 0, 1, 0, 0, 1]);
    assert.deepEqual(Array.from(meshes[0].vertices), [1, 2, 3, 0, 1, 0]);
    assert.deepEqual(Array.from(meshes[0].indices), [0, 1, 2]);
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual(Array.from(textures[0].pixels), [200, 180, 160, 255]);
    assert.deepEqual(Array.from(frame), [10, 20, 30, 40]);
  });

  // Forwards state mutators, camera motion, readouts and throws on error status.
  it("forwards controls, camera calls, readouts and error statuses", () => {
    const { w, calls } = fakeExports();
    const view = new (landscapeClass(w, check))();
    view.setSky(6.3, 2.2);
    view.setRain(0.85);
    view.setView("fly-2km");
    view.setWorld("empty");
    view.setDebugRings(true);
    view.look(0.1, -0.05);
    view.step(1, -1, 0.016);
    view.reset();
    const r = view.readouts();
    assert.equal(r.hour, 17.75);
    assert.equal(r.impostorCount, 300);
    assert.deepEqual(calls.slice(1), [
      ["setSky", 5, 6.3, 2.2],
      ["setRain", 5, 0.85],
      ["setView", 5, 5],
      ["setWorld", 5, 1],
      ["setRings", 5, 1],
      ["look", 5, 0.1, -0.05],
      ["step", 5, 1, -1, 0.016],
      ["reset", 5],
    ]);
    assert.throws(() => view.free(), /status -1/);
  });

  // Forwards camera setPose and uploads scanned rock .sbmesh bytes with linear-memory alloc/free.
  it("forwards setPose and loadRock with linear memory allocation", () => {
    const { w, calls } = fakeExports();
    let copied = null;
    w.render_landscape_set_pose = (...a) => {
      calls.push(["setPose", ...a]);
      return 0;
    };
    w.render_mem_alloc = (len) => {
      calls.push(["alloc", len]);
      return 1024;
    };
    w.render_mem_free = (ptr, len) => {
      calls.push(["freeMem", ptr, len]);
    };
    w.render_landscape_load_rock = (h, slot, ptr, len) => {
      copied = [...new Uint8Array(w.memory.buffer, ptr, len)];
      calls.push(["loadRock", h, slot, len]);
      return 0;
    };

    const view = new (landscapeClass(w, check))();
    view.setPose(-0.2, -3.2, 6, -11);
    view.loadRock(0, new Uint8Array([83, 66, 77, 83]));
    view.loadRock(1, new Uint8Array(0));
    assert.deepEqual(copied, [83, 66, 77, 83]);
    assert.deepEqual(calls.slice(1), [
      ["setPose", 5, -0.2, -3.2, 6, -11],
      ["alloc", 4],
      ["loadRock", 5, 0, 4],
      ["freeMem", 1024, 4],
    ]);
  });
});
