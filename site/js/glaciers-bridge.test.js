import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { GlacierScene, SCENES } from "./glaciers-bridge.js";

function makeFakeWasm(overrides = {}) {
  const buf = new ArrayBuffer(4096);
  const u8 = new Uint8Array(buf);
  const f32 = new Float32Array(buf);
  const u32 = new Uint32Array(buf);
  const enc = new TextEncoder();

  const errMsg = enc.encode("bad glacier call");
  u8.set(errMsg, 16);

  const jsonMsg = enc.encode(JSON.stringify({ scene: "grow", maxThicknessM: 94.5 }));
  u8.set(jsonMsg, 128);

  f32.set([1, 2, 3, 0, 1, 0], 512 / 4);
  u32.set([0, 1, 2], 640 / 4);
  f32.set([0.25, 0.75, 1, 0, 0, 1], 768 / 4);
  u8.set([180, 215, 240, 255], 1024);
  u8.set([0x52, 0x57, 0x42, 0x53, 1, 0, 0, 0, 1, 0, 0, 0], 1280);

  const calls = [];
  return {
    memory: { buffer: buf },
    calls,
    glaciers_new: (code) => {
      calls.push(["new", code]);
      return code === 99 ? 0 : 9;
    },
    glaciers_last_error_ptr: () => 16,
    glaciers_last_error_len: () => errMsg.length,
    glaciers_advance: (h, yrs) => {
      calls.push(["advance", h, yrs]);
      return 0;
    },
    glaciers_set_climate: (h, ela, grad, warm) => {
      calls.push(["set_climate", h, ela, grad, warm]);
      return 0;
    },
    glaciers_set_hide_ice: (h, hide) => {
      calls.push(["set_hide_ice", h, hide]);
      return 0;
    },
    glaciers_orbit: (h, y, p) => {
      calls.push(["orbit", h, y, p]);
      return 0;
    },
    glaciers_zoom: (h, f) => {
      calls.push(["zoom", h, f]);
      return 0;
    },
    glaciers_mesh_version: () => 5,
    glaciers_fingerprint: () => 987654321n,
    glaciers_mesh_count: () => 2,
    glaciers_mesh_vertices_ptr: () => 512,
    glaciers_mesh_vertices_len: () => 6,
    glaciers_mesh_indices_ptr: () => 640,
    glaciers_mesh_indices_len: () => 3,
    glaciers_mesh_surface_ptr: () => 768,
    glaciers_mesh_surface_len: (_h, id) => (id === 0 ? 6 : 0),
    glaciers_texture_count: () => 1,
    glaciers_texture_width: () => 1,
    glaciers_texture_height: () => 1,
    glaciers_texture_srgb: () => 1,
    glaciers_texture_pixels_ptr: () => 1024,
    glaciers_texture_pixels_len: () => 4,
    glaciers_scene_wire: () => 12,
    glaciers_wire_ptr: () => 1280,
    glaciers_readouts: () => jsonMsg.length,
    glaciers_text_ptr: () => 128,
    glaciers_free: (h) => {
      calls.push(["free", h]);
    },
    ...overrides,
  };
}

function makeFakeFrameHost() {
  const calls = [];
  let nextHandle = 41;
  return {
    calls,
    create() {
      const h = nextHandle++;
      calls.push(["create", h]);
      return h;
    },
    apply(handle, wire) {
      calls.push(["apply", handle, Array.from(wire)]);
      return 0;
    },
    encode(handle, w, h) {
      calls.push(["encode", handle, w, h]);
      return new Uint32Array([11, 22, 33]);
    },
    free(handle) {
      calls.push(["free", handle]);
    },
  };
}

describe("GlacierScene", () => {
  // Exposes frozen SCENES constants and throws decoded lastError on null handle.
  it("exports scene codes and throws on null handle", () => {
    assert.deepEqual(SCENES, { grow: 0, retreat: 1, carve: 2 });
    const w = makeFakeWasm();
    assert.throws(() => new GlacierScene(w, 99), /bad glacier call/);
  });

  // Forwards advance, setClimate, setHideIce, orbit, zoom, meshVersion, fingerprint, and idempotent free.
  it("forwards climate hideIce orbit zoom and idempotent free calls", () => {
    const w = makeFakeWasm();
    const frameHost = makeFakeFrameHost();
    const scene = new GlacierScene(w, SCENES.retreat, frameHost);
    scene.advance(25);
    scene.setClimate(2750, 0.0065, 1.5);
    scene.setHideIce(true);
    scene.setHideIce(false);
    scene.orbit(0.15, -0.05);
    scene.zoom(0.85);
    assert.equal(scene.meshVersion(), 5);
    assert.equal(scene.fingerprint(), 987654321n);
    scene.free();
    scene.free();

    assert.deepEqual(w.calls, [
      ["new", 1],
      ["advance", 9, 25],
      ["set_climate", 9, 2750, 0.0065, 1.5],
      ["set_hide_ice", 9, 1],
      ["set_hide_ice", 9, 0],
      ["orbit", 9, 0.15, -0.05],
      ["zoom", 9, 0.85],
      ["free", 9],
    ]);
    assert.deepEqual(frameHost.calls, [
      ["create", 41],
      ["free", 41],
    ]);
  });

  // Copies meshes, textures, scene-wire bytes paired through frameHost, and JSON readouts out of linear memory.
  it("copies meshes textures paired frames and parsed readouts from WASM memory", () => {
    const w = makeFakeWasm();
    const frameHost = makeFakeFrameHost();
    const scene = new GlacierScene(w, SCENES.carve, frameHost);

    const meshes = scene.meshes();
    assert.equal(meshes.length, 2);
    assert.deepEqual(Array.from(meshes[0].vertices), [1, 2, 3, 0, 1, 0]);
    assert.deepEqual(Array.from(meshes[0].indices), [0, 1, 2]);
    assert.deepEqual(Array.from(meshes[0].surface), [0.25, 0.75, 1, 0, 0, 1]);
    assert.equal(meshes[1].surface, null);

    const textures = scene.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual(Array.from(textures[0].pixels), [180, 215, 240, 255]);

    assert.deepEqual(Array.from(scene.frame(640, 480)), [11, 22, 33]);
    assert.deepEqual(frameHost.calls, [
      ["create", 41],
      ["apply", 41, [0x52, 0x57, 0x42, 0x53, 1, 0, 0, 0, 1, 0, 0, 0]],
      ["encode", 41, 640, 480],
    ]);
    assert.deepEqual(scene.readouts(), { scene: "grow", maxThicknessM: 94.5 });
  });

  // Throws a descriptive error if frame is invoked without a paired shared frameHost.
  it("throws when frame is called without a frameHost", () => {
    const w = makeFakeWasm();
    const scene = new GlacierScene(w, SCENES.grow);
    assert.throws(() => scene.frame(640, 480), /frameHost/);
  });

  // Throws decoded WASM error text whenever any C-ABI call returns a negative status code.
  it("throws decoded error message when bridge call fails", () => {
    const w = makeFakeWasm({ glaciers_set_climate: () => -1 });
    const scene = new GlacierScene(w, SCENES.grow);
    assert.throws(() => scene.setClimate(Number.NaN, 0.006, 0), /bad glacier call/);
  });
});
