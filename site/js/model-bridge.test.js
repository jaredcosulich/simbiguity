import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { ERR_BAD_MODEL, MDL_READOUT_COUNT, modelClass, modelReadoutsFromArray } from "./model-bridge.js";

describe("modelReadoutsFromArray", () => {
  // Every slot gets its name: part count, vertex count, triangle count and
  // the bounding box's width, height and depth in metres.
  it("names every model readout slot", () => {
    const r = modelReadoutsFromArray([3, 1200, 800, 0.45, 0.9, 0.5]);
    assert.deepEqual(r, { parts: 3, vertices: 1200, triangles: 800, size: [0.45, 0.9, 0.5] });
  });

  // A typed array from linear memory reads the same as a plain array.
  it("reads a Float64Array", () => {
    const r = modelReadoutsFromArray(new Float64Array([1, 24, 12, 1, 1, 1]));
    assert.equal(r.triangles, 12);
    assert.deepEqual(r.size, [1, 1, 1]);
  });

  // Extra numbers past the six named slots are ignored, not an error.
  it("ignores trailing numbers", () => {
    assert.equal(modelReadoutsFromArray([1, 2, 3, 4, 5, 6, 99]).parts, 1);
  });

  // A short buffer is a bridge mismatch, reported instead of read as zeros.
  it("rejects a short model readout buffer", () => {
    assert.throws(() => modelReadoutsFromArray(new Float64Array(MDL_READOUT_COUNT - 1)), /need 6 numbers, got 5/);
    assert.throws(() => modelReadoutsFromArray([]), RangeError);
  });
});

/** Fake bridge exports: a model with one 3-vertex mesh, plus a tiny allocator. */
function fakeExports({ newHandle = 1 } = {}) {
  const memory = { buffer: new ArrayBuffer(2048) };
  new Float32Array(memory.buffer, 0, 18).set(Array.from({ length: 18 }, (_, i) => i));
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Float64Array(memory.buffer, 256, 6).set([1, 3, 1, 2, 0.5, 0.25]);
  new Uint32Array(memory.buffer, 320, 2).set([7, 8]);
  const calls = [];
  const w = {
    memory,
    render_mem_alloc:(len) => { calls.push(["malloc", len]); return 1024; },
    render_mem_free:(ptr, len) => { calls.push(["free-bytes", ptr, len]); },
    render_model_new: (ptr, len) => {
      calls.push(["new", Array.from(new Uint8Array(memory.buffer, ptr, len))]);
      return newHandle;
    },
    render_model_mesh_count: () => 1,
    render_model_mesh_vertices_ptr: () => 0, render_model_mesh_vertices_len: () => 18,
    render_model_mesh_indices_ptr: () => 128, render_model_mesh_indices_len: () => 3,
    render_model_readouts: () => 6, render_model_readouts_ptr: () => 256,
    render_model_encode: () => 2, render_model_commands_ptr: () => 320,
    render_model_orbit: (h, y, p) => { calls.push(["orbit", h, y, p]); return 0; },
    render_model_zoom: (h, f) => { calls.push(["zoom", h, f]); return 0; },
    render_model_free: (h) => { calls.push(["free", h]); return 0; },
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("modelClass", () => {
  // fromBytes copies the file into linear memory, hands it to render_model_new, then
  // frees the copy: the decoded model lives on in Rust, the bytes do not.
  it("copies bytes in and frees them after decoding", () => {
    const { w, calls } = fakeExports();
    const Model = modelClass(w, check);
    const m = Model.fromBytes([83, 66, 77, 83]);
    assert.equal(m.handle, 1);
    assert.deepEqual(calls, [["malloc", 4], ["new", [83, 66, 77, 83]], ["free-bytes", 1024, 4]]);
  });

  // Handle 0 means the decoder refused the file: it throws with the
  // bad-model status instead of handing back a dead view, and still frees
  // the copied bytes.
  it("throws the bad-model status for a refused file", () => {
    const { w, calls } = fakeExports({ newHandle: 0 });
    const Model = modelClass(w, check);
    assert.throws(() => Model.fromBytes(new Uint8Array([1, 2, 3])), new RegExp(`status ${ERR_BAD_MODEL}`));
    assert.equal(calls.at(-1)[0], "free-bytes");
  });

  // Meshes are copied out of linear memory so they survive the memory growing.
  it("copies meshes out", () => {
    const { w } = fakeExports();
    const [m] = modelClass(w, check).fromBytes([0]).meshes();
    assert.equal(m.id, 0);
    assert.equal(m.vertices[17], 17);
    assert.deepEqual(Array.from(m.indices), [0, 1, 2]);
    assert.notEqual(m.vertices.buffer, w.memory.buffer);
  });

  // Readouts come back named; orbit, zoom, frame and free reach the bridge
  // with the model's handle.
  it("reads model readouts and forwards orbit, zoom, frame and free", () => {
    const { w, calls } = fakeExports();
    const m = modelClass(w, check).fromBytes([0]);
    assert.deepEqual(m.readouts(), { parts: 1, vertices: 3, triangles: 1, size: [2, 0.5, 0.25] });
    assert.deepEqual(Array.from(m.frame(640, 400)), [7, 8]);
    m.orbit(10, -5);
    m.zoom(1.1);
    m.free();
    assert.deepEqual(calls.slice(3), [["orbit", 1, 10, -5], ["zoom", 1, 1.1], ["free", 1]]);
  });

  // Procedural textures are copied out of linear memory when exported, and empty otherwise.
  it("copies procedural textures out", () => {
    const { w } = fakeExports();
    const m = modelClass(w, check).fromBytes([0]);
    assert.deepEqual(m.textures(), []);
    new Uint8Array(w.memory.buffer, 1200, 4).set([70, 80, 90, 255]);
    w.render_model_texture_count = () => 1;
    w.render_model_texture_width = () => 1;
    w.render_model_texture_height = () => 1;
    w.render_model_texture_srgb = () => 1;
    w.render_model_texture_pixels_ptr = () => 1200;
    w.render_model_texture_pixels_len = () => 4;
    const [t] = m.textures();
    assert.equal(t.id, 0);
    assert.equal(t.srgb, true);
    assert.deepEqual(Array.from(t.pixels), [70, 80, 90, 255]);
    assert.notEqual(t.pixels.buffer, w.memory.buffer);
  });
});
