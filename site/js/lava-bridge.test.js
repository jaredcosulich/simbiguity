import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { LAVA_KINDS, LavaScene, SCENES } from "./lava-bridge.js";

function makeFakeWasm(overrides = {}) {
  const buf = new ArrayBuffer(4096);
  const u8 = new Uint8Array(buf);
  const f32 = new Float32Array(buf);
  const u32 = new Uint32Array(buf);
  const enc = new TextEncoder();

  const errMsg = enc.encode("bad lava call");
  u8.set(errMsg, 16);

  const jsonMsg = enc.encode(JSON.stringify({ scene: "channel", runout_m: 120.5 }));
  u8.set(jsonMsg, 128);

  // Mesh vertices (6 floats at byte 512), indices (3 u32 at byte 640), surface (6 floats at byte 768)
  f32.set([1, 2, 3, 0, 1, 0], 512 / 4);
  u32.set([0, 1, 2], 640 / 4);
  f32.set([0.5, 0.5, 1, 0, 0, 1], 768 / 4);

  // Texture RGBA pixels at byte 1024 (4 bytes)
  u8.set([255, 128, 32, 255], 1024);

  // Command buffer at byte 1280 (2 u32 words)
  u32.set([42, 99], 1280 / 4);

  const calls = [];
  const w = {
    memory: { buffer: buf },
    calls,
    lava_new: (code) => {
      calls.push(["new", code]);
      return code === 99 ? 0 : 7;
    },
    lava_last_error_ptr: () => 16,
    lava_last_error_len: () => errMsg.length,
    lava_advance: (h, s) => {
      calls.push(["advance", h, s]);
      return 0;
    },
    lava_set_vent: (h, q, t) => {
      calls.push(["set_vent", h, q, t]);
      return 0;
    },
    lava_set_kind: (h, k) => {
      calls.push(["set_kind", h, k]);
      return 0;
    },
    lava_orbit: (h, y, p) => {
      calls.push(["orbit", h, y, p]);
      return 0;
    },
    lava_zoom: (h, f) => {
      calls.push(["zoom", h, f]);
      return 0;
    },
    lava_mesh_version: () => 3,
    lava_texture_version: () => 4,
    lava_fingerprint: () => 123456n,
    lava_mesh_count: () => 2,
    lava_mesh_vertices_ptr: () => 512,
    lava_mesh_vertices_len: () => 6,
    lava_mesh_indices_ptr: () => 640,
    lava_mesh_indices_len: () => 3,
    lava_mesh_surface_ptr: () => 768,
    lava_mesh_surface_len: (_h, id) => (id === 0 ? 6 : 0),
    lava_texture_count: () => 1,
    lava_texture_width: () => 1,
    lava_texture_height: () => 1,
    lava_texture_srgb: () => 1,
    lava_texture_pixels_ptr: () => 1024,
    lava_texture_pixels_len: () => 4,
    lava_encode: () => 2,
    lava_commands_ptr: () => 1280,
    lava_readouts: () => jsonMsg.length,
    lava_text_ptr: () => 128,
    lava_free: (h) => {
      calls.push(["free", h]);
    },
    ...overrides,
  };
  return w;
}

describe("LavaScene", () => {
  // Exposes frozen SCENES and LAVA_KINDS tables and throws lastError when lava_new returns 0.
  it("exports scene and magma constants and throws on null handle", () => {
    assert.deepEqual(SCENES, { channel: 0, stall: 1, compare: 2 });
    assert.deepEqual(LAVA_KINDS, { basalt: 0, andesite: 1 });
    const w = makeFakeWasm();
    assert.throws(() => new LavaScene(w, 99), /bad lava call/);
  });

  // Forwards advance, setVent, setKind, orbit, zoom, meshVersion, fingerprint, and idempotent free.
  it("forwards control calls and resolves lava kinds cleanly", () => {
    const w = makeFakeWasm();
    const scene = new LavaScene(w, SCENES.channel);
    scene.advance(12.5);
    scene.setVent(18, 1440);
    scene.setKind("andesite");
    scene.setKind(0);
    scene.setKind("unknown-kind");
    scene.orbit(0.2, -0.1);
    scene.zoom(0.9);
    assert.equal(scene.meshVersion(), 3);
    assert.equal(scene.textureVersion(), 4);
    assert.equal(scene.fingerprint(), 123456n);
    scene.free();
    scene.free();

    assert.deepEqual(w.calls, [
      ["new", 0],
      ["advance", 7, 12.5],
      ["set_vent", 7, 18, 1440],
      ["set_kind", 7, 1],
      ["set_kind", 7, 0],
      ["set_kind", 7, 0],
      ["orbit", 7, 0.2, -0.1],
      ["zoom", 7, 0.9],
      ["free", 7],
    ]);
  });

  // Copies meshes, textures, command buffers, and JSON readouts out of linear memory.
  it("copies meshes textures frames and parsed readouts from WASM memory", () => {
    const w = makeFakeWasm();
    const scene = new LavaScene(w, SCENES.compare);

    const meshes = scene.meshes();
    assert.equal(meshes.length, 2);
    assert.deepEqual(Array.from(meshes[0].vertices), [1, 2, 3, 0, 1, 0]);
    assert.deepEqual(Array.from(meshes[0].indices), [0, 1, 2]);
    assert.deepEqual(Array.from(meshes[0].surface), [0.5, 0.5, 1, 0, 0, 1]);
    assert.equal(meshes[1].surface, null);

    const textures = scene.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual(Array.from(textures[0].pixels), [255, 128, 32, 255]);

    const cmds = scene.frame(640, 480);
    assert.deepEqual(Array.from(cmds), [42, 99]);

    const ro = scene.readouts();
    assert.deepEqual(ro, { scene: "channel", runout_m: 120.5 });
  });

  // Throws decoded WASM error text whenever any C-ABI call returns a negative status code.
  it("throws decoded error message when any bridge call returns negative", () => {
    const w = makeFakeWasm({ lava_advance: () => -1 });
    const scene = new LavaScene(w, SCENES.stall);
    assert.throws(() => scene.advance(5), /bad lava call/);
  });
});
