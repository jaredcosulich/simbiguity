import assert from "node:assert/strict";
import { describe, test } from "node:test";

import { PRESETS, SurfScene } from "../surf-bridge.js";
import { ABI_VERSION, ENGINE, EXPORTS, surfFromExports } from "./surf.js";

function makeFakeSurfExports(overrides = {}) {
  const buffer = new ArrayBuffer(4096);
  const exports = { memory: { buffer } };
  for (const name of EXPORTS) {
    exports[name] = () => 0;
  }
  exports.surf_abi_version = () => ABI_VERSION;
  exports.surf_new = () => 1;
  exports.surf_mesh_version = () => 3;
  exports.surf_fingerprint = () => 42n;
  return Object.assign(exports, overrides);
}

describe("surfFromExports", () => {
  // Verifies SurfScene wraps all C-ABI methods, copies typed mesh/texture/command views, and parses readouts
  test("wraps SurfScene methods and copies typed buffers from wasm memory", () => {
    const calls = [];
    const textEncoder = new TextEncoder();
    const exports = makeFakeSurfExports({
      surf_new: (code) => {
        calls.push(["new", code]);
        return 7;
      },
      surf_step: (h, dt) => {
        calls.push(["step", h, dt]);
        return 0;
      },
      surf_set_params: (h, h0, t, ang, sl, hr) => {
        calls.push(["setParams", h, h0, t, ang, sl, hr]);
        return 0;
      },
      surf_set_camera: (h, y, p, d) => {
        calls.push(["setCamera", h, y, p, d]);
        return 0;
      },
      surf_orbit: (h, dy, dp) => {
        calls.push(["orbit", h, dy, dp]);
        return 0;
      },
      surf_zoom: (h, f) => {
        calls.push(["zoom", h, f]);
        return 0;
      },
      surf_drop_dye_at_pixel: (h, px, py, w, ht) => {
        calls.push(["dropDyeAtPixel", h, px, py, w, ht]);
        return 1;
      },
      surf_drop_dye_default: (h) => {
        calls.push(["dropDyeDefault", h]);
        return 0;
      },
      surf_clear_dye: (h) => {
        calls.push(["clearDye", h]);
        return 0;
      },
      surf_free: (h) => {
        calls.push(["free", h]);
      },
      surf_mesh_count: () => 1,
      surf_mesh_vertices_ptr: () => 64,
      surf_mesh_vertices_len: () => 6,
      surf_mesh_indices_ptr: () => 128,
      surf_mesh_indices_len: () => 3,
      surf_mesh_surface_ptr: () => 192,
      surf_mesh_surface_len: () => 6,
      surf_texture_count: () => 1,
      surf_texture_width: () => 2,
      surf_texture_height: () => 2,
      surf_texture_srgb: () => 1,
      surf_texture_version: (_h, id) => (id === 0 ? 5 : 0),
      surf_texture_pixels_ptr: () => 256,
      surf_texture_pixels_len: () => 16,
      surf_encode: () => 4,
      surf_commands_ptr: () => 512,
      surf_readouts: () => {
        const json = textEncoder.encode("{\"preset\":\"rip\",\"maxRipSpeed\":1.18}");
        new Uint8Array(exports.memory.buffer, 1024, json.length).set(json);
        return json.length;
      },
      surf_text_ptr: () => 1024,
    });

    new Float32Array(exports.memory.buffer, 64, 6).set([1, 2, 3, 0, 1, 0]);
    new Uint32Array(exports.memory.buffer, 128, 3).set([0, 1, 2]);
    new Float32Array(exports.memory.buffer, 192, 6).set([0, 0, 1, 0, 0, 1]);
    new Uint8Array(exports.memory.buffer, 256, 16).fill(210);
    new Uint32Array(exports.memory.buffer, 512, 4).set([11, 22, 33, 44]);

    const api = surfFromExports(exports);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.PRESETS.rip, PRESETS.rip);

    const scene = api.scene("rip");
    assert.ok(scene instanceof SurfScene);
    assert.equal(scene.meshVersion(), 3);
    assert.equal(scene.fingerprint(), 42n);
    scene.step(0.2);
    scene.setParams(1.5, 9.0, 12.0, 0.08, 17.0);
    scene.setCamera(0.5, 0.3, 20.0);
    scene.orbit(0.1, -0.05);
    scene.zoom(0.9);
    assert.equal(scene.dropDyeAtPixel(100, 80, 640, 400), true);
    scene.dropDyeDefault();
    scene.clearDye();

    const meshes = scene.meshes();
    assert.equal(meshes.length, 1);
    assert.deepEqual(Array.from(meshes[0].vertices), [1, 2, 3, 0, 1, 0]);
    assert.deepEqual(Array.from(meshes[0].indices), [0, 1, 2]);
    assert.equal(meshes[0].surface.length, 6);

    assert.equal(scene.textureCount(), 1);
    assert.equal(scene.textureVersion(0), 5);
    assert.equal(scene.textureVersion(9), 0);
    const singleTex = scene.texture(0);
    assert.equal(singleTex.srgb, true);
    assert.equal(singleTex.pixels[0], 210);

    const textures = scene.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.equal(textures[0].pixels[0], 210);

    assert.deepEqual(Array.from(scene.frame(640, 400)), [11, 22, 33, 44]);
    assert.deepEqual(scene.readouts(), { preset: "rip", maxRipSpeed: 1.18 });

    scene.free();
    scene.free();
    assert.equal(calls.filter((c) => c[0] === "free").length, 1);
  });

  // Verifies SurfScene surfaces UTF-8 last-error messages on failed constructor and negative return codes
  test("throws decoded wasm last error on null handle or negative status code", () => {
    const encoder = new TextEncoder();
    const exports = makeFakeSurfExports({
      surf_new: () => {
        const msg = encoder.encode("unknown surf preset code 99");
        new Uint8Array(exports.memory.buffer, 512, msg.length).set(msg);
        return 0;
      },
      surf_last_error_ptr: () => 512,
      surf_last_error_len: () => "unknown surf preset code 99".length,
    });

    const api = surfFromExports(exports);
    assert.throws(() => api.scene(99), /unknown surf preset code 99/);
  });
});
