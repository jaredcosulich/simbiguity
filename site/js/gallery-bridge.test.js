import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { GAL_READOUT_COUNT, galleryClass, galleryReadoutsFromArray, hexHash } from "./gallery-bridge.js";

describe("hexHash", () => {
  // The two halves join high-then-low into 16 hex digits, zero-padded, so
  // 0x1 and 0xabcdef read 00000001 00abcdef.
  it("joins halves high then low", () => {
    assert.equal(hexHash(1, 0xabcdef), "0000000100abcdef");
    assert.equal(hexHash(0xffffffff, 0xffffffff), "ffffffffffffffff");
    assert.equal(hexHash(0, 0), "0000000000000000");
  });
});

describe("galleryReadoutsFromArray", () => {
  // Every slot gets its name: view mode, texture count, the bulb's xyz and
  // the two albedo hashes.
  it("names every gallery readout slot", () => {
    const r = galleryReadoutsFromArray([2, 6, 0.5, 1.25, -0.2, 0xcafe, 0xbabe, 0, 1]);
    assert.deepEqual(r, {
      mode: 2,
      textures: 6,
      bulb: [0.5, 1.25, -0.2],
      hashes: ["0000cafe0000babe", "0000000000000001"],
    });
  });

  // A short buffer is a bridge mismatch, reported instead of read as zeros.
  it("rejects a short gallery readout buffer", () => {
    assert.throws(() => galleryReadoutsFromArray(new Float64Array(GAL_READOUT_COUNT - 1)), /need 9 numbers, got 8/);
  });
});

/** Fake bridge exports: one view with one 3-vertex mesh and one 1×1 texture. */
function fakeExports({ newHandle = 1 } = {}) {
  const memory = { buffer: new ArrayBuffer(1024) };
  const f32 = new Float32Array(memory.buffer, 0, 18);
  f32.set(Array.from({ length: 18 }, (_, i) => i));
  const surf = new Float32Array(memory.buffer, 128, 18);
  surf.fill(0.5);
  new Uint32Array(memory.buffer, 256, 3).set([0, 1, 2]);
  new Uint8Array(memory.buffer, 300, 4).set([10, 20, 30, 255]);
  new Float64Array(memory.buffer, 512, 9).set([1, 3, 0, 0.4, 0.12, 0, 7, 0, 0]);
  const calls = [];
  const w = {
    memory,
    render_gallery_new: (...a) => { calls.push(["new", ...a]); return newHandle; },
    render_gallery_new_weathered: (...a) => { calls.push(["new_weathered", ...a]); return newHandle; },
    render_gallery_mesh_count: () => 1,
    render_gallery_mesh_vertices_ptr: () => 0, render_gallery_mesh_vertices_len: () => 18,
    render_gallery_mesh_surface_ptr: () => 128, render_gallery_mesh_surface_len: () => 18,
    render_gallery_mesh_indices_ptr: () => 256, render_gallery_mesh_indices_len: () => 3,
    render_gallery_texture_count: () => 1,
    render_gallery_texture_width: () => 1, render_gallery_texture_height: () => 1, render_gallery_texture_srgb: () => 1,
    render_gallery_texture_pixels_ptr: () => 300, render_gallery_texture_pixels_len: () => 4,
    render_gallery_readouts: () => 9, render_gallery_readouts_ptr: () => 512,
    render_gallery_set_time: (h, t) => { calls.push(["time", h, t]); return 0; },
    render_gallery_free: (h) => { calls.push(["free", h]); return 0; },
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("galleryClass", () => {
  // The constructor passes mode, material, seed and texture size through,
  // with defaults for any left out (gallery, plaster, seed 1, 256 texels).
  it("passes its options to render_gallery_new", () => {
    const { w, calls } = fakeExports();
    const Gallery = galleryClass(w, check);
    new Gallery({ mode: 1, material: 2 });
    assert.deepEqual(calls[0], ["new", 1, 2, 1, 256]);
  });

  // Aging and parallax modes (or explicit age/env/focus options) dispatch to
  // render_gallery_new_weathered with defaulted age 25, env 0 and focus 0.
  it("dispatches aging and parallax modes to render_gallery_new_weathered", () => {
    const { w, calls } = fakeExports();
    const Gallery = galleryClass(w, check);
    new Gallery({ mode: 3, material: 3, seed: 5, age: 80, env: 1, focus: 3 });
    new Gallery({ mode: 4, material: 7, seed: 2 });
    assert.deepEqual(calls[0], ["new_weathered", 3, 3, 5, 256, 80, 1, 3]);
    assert.deepEqual(calls[1], ["new_weathered", 4, 7, 2, 256, 25, 0, 0]);
  });

  // Handle 0 means the bridge refused to bake (a bad size): it throws with
  // the texture-size status instead of handing back a dead view.
  it("throws when the bridge refuses to bake", () => {
    const { w } = fakeExports({ newHandle: 0 });
    const Gallery = galleryClass(w, check);
    assert.throws(() => new Gallery(), /status -7/);
  });

  // Meshes and textures are copied out of linear memory (so they survive
  // the memory growing), with the mesh's UV + tangent floats alongside.
  it("copies meshes, surfaces and textures out", () => {
    const { w } = fakeExports();
    const view = new (galleryClass(w, check))();
    const [m] = view.meshes();
    assert.equal(m.vertices[17], 17);
    assert.equal(m.surface.length, 18);
    assert.deepEqual(Array.from(m.indices), [0, 1, 2]);
    assert.notEqual(m.vertices.buffer, w.memory.buffer);
    const [t] = view.textures();
    assert.deepEqual({ id: t.id, width: t.width, height: t.height, srgb: t.srgb }, { id: 0, width: 1, height: 1, srgb: true });
    assert.deepEqual(Array.from(t.pixels), [10, 20, 30, 255]);
  });

  // Readouts come back named, and setTime / free reach the bridge with the
  // view's handle.
  it("reads readouts and forwards calls", () => {
    const { w, calls } = fakeExports();
    const view = new (galleryClass(w, check))();
    const r = view.readouts();
    assert.equal(r.textures, 3);
    assert.deepEqual(r.bulb, [0, 0.4, 0.12]);
    assert.equal(r.hashes[0], "0000000000000007");
    view.setTime(2.5);
    view.free();
    assert.deepEqual(calls.slice(1), [["time", 1, 2.5], ["free", 1]]);
  });
});
