import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { AuroraScene, PRESETS } from "./aurora-bridge.js";

function makeFakeWasm(overrides = {}) {
  const buf = new ArrayBuffer(4096);
  const u8 = new Uint8Array(buf);
  const f32 = new Float32Array(buf);
  const u32 = new Uint32Array(buf);
  const enc = new TextEncoder();

  const errMsg = enc.encode("bad aurora call");
  u8.set(errMsg, 16);

  const jsonMsg = enc.encode(JSON.stringify({ preset: "quiet", kp: 2.0, redAboveGreenKm: 138.0 }));
  u8.set(jsonMsg, 128);

  f32.set([1, 2, 3, 0, 1, 0], 512 / 4);
  u32.set([0, 1, 2], 640 / 4);
  f32.set([0.25, 0.75, 1, 0, 0, 1], 768 / 4);
  u8.set([30, 220, 110, 255], 1024);
  u32.set([7, 8, 9], 1280 / 4);

  const calls = [];
  return {
    memory: { buffer: buf },
    calls,
    aurora_new: (code) => {
      calls.push(["new", code]);
      return code === 99 ? 0 : 11;
    },
    aurora_last_error_ptr: () => 16,
    aurora_last_error_len: () => errMsg.length,
    aurora_step: (h, dt) => {
      calls.push(["step", h, dt]);
      return 0;
    },
    aurora_set_params: (h, kp, e0) => {
      calls.push(["set_params", h, kp, e0]);
      return 0;
    },
    aurora_trigger_substorm: (h, s) => {
      calls.push(["trigger_substorm", h, s]);
      return 0;
    },
    aurora_orbit: (h, y, p) => {
      calls.push(["orbit", h, y, p]);
      return 0;
    },
    aurora_zoom: (h, f) => {
      calls.push(["zoom", h, f]);
      return 0;
    },
    aurora_set_camera: (h, y, p, d) => {
      calls.push(["set_camera", h, y, p, d]);
      return 0;
    },
    aurora_mesh_version: () => 4,
    aurora_mesh_version_at: (_h, id) => (id === 0 ? 1 : 5),
    aurora_texture_version: (_h, id) => (id === 0 ? 3 : 0),
    aurora_fingerprint: () => 123456789n,
    aurora_mesh_count: () => 2,
    aurora_mesh_vertices_ptr: () => 512,
    aurora_mesh_vertices_len: () => 6,
    aurora_mesh_indices_ptr: () => 640,
    aurora_mesh_indices_len: () => 3,
    aurora_mesh_surface_ptr: () => 768,
    aurora_mesh_surface_len: (_h, id) => (id === 0 ? 6 : 0),
    aurora_texture_count: () => 1,
    aurora_texture_width: () => 1,
    aurora_texture_height: () => 1,
    aurora_texture_srgb: () => 1,
    aurora_texture_pixels_ptr: () => 1024,
    aurora_texture_pixels_len: () => 4,
    aurora_encode: () => 3,
    aurora_commands_ptr: () => 1280,
    aurora_readouts: () => jsonMsg.length,
    aurora_text_ptr: () => 128,
    aurora_free: (h) => {
      calls.push(["free", h]);
    },
    ...overrides,
  };
}

describe("AuroraScene", () => {
  // Exposes frozen PRESETS constants and throws decoded lastError on null handle.
  it("exports preset codes and throws on null handle", () => {
    assert.deepEqual(PRESETS, { quiet: 0, substorm: 1, sar: 2, dipole: 3 });
    const w = makeFakeWasm();
    assert.throws(() => new AuroraScene(w, 99), /bad aurora call/);
  });

  // Forwards step, setParams, triggerSubstorm, camera calls, version, fingerprint, and idempotent free.
  it("forwards simulation camera and idempotent free calls", () => {
    const w = makeFakeWasm();
    const scene = new AuroraScene(w, PRESETS.substorm);
    scene.step(0.25);
    scene.setParams(7.0, 10.5);
    scene.triggerSubstorm(1.8);
    scene.orbit(0.15, -0.05);
    scene.zoom(0.85);
    scene.setCamera(0.2, 0.1, 48.0);
    assert.equal(scene.meshVersion(), 4);
    assert.equal(scene.fingerprint(), 123456789n);
    scene.free();
    scene.free();

    assert.deepEqual(w.calls, [
      ["new", 1],
      ["step", 11, 0.25],
      ["set_params", 11, 7.0, 10.5],
      ["trigger_substorm", 11, 1.8],
      ["orbit", 11, 0.15, -0.05],
      ["zoom", 11, 0.85],
      ["set_camera", 11, 0.2, 0.1, 48.0],
      ["free", 11],
    ]);
  });

  // Copies meshes, textures, command buffers, and JSON readouts out of linear memory.
  it("copies meshes textures frames and parsed readouts from WASM memory", () => {
    const w = makeFakeWasm();
    const scene = new AuroraScene(w, PRESETS.quiet);

    const meshes = scene.meshes();
    assert.equal(meshes.length, 2);
    assert.deepEqual(Array.from(meshes[0].vertices), [1, 2, 3, 0, 1, 0]);
    assert.deepEqual(Array.from(meshes[0].indices), [0, 1, 2]);
    assert.deepEqual(Array.from(meshes[0].surface), [0.25, 0.75, 1, 0, 0, 1]);
    assert.equal(meshes[1].surface, null);

    const textures = scene.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual(Array.from(textures[0].pixels), [30, 220, 110, 255]);

    assert.deepEqual(Array.from(scene.frame(640, 480)), [7, 8, 9]);
    assert.deepEqual(scene.readouts(), { preset: "quiet", kp: 2.0, redAboveGreenKm: 138.0 });
  });

  // Throws decoded WASM error text whenever any C-ABI call returns a negative status code.
  it("throws decoded error message when bridge call fails", () => {
    const w = makeFakeWasm({ aurora_set_params: () => -1 });
    const scene = new AuroraScene(w, PRESETS.quiet);
    assert.throws(() => scene.setParams(Number.NaN, 2.0), /bad aurora call/);
  });

  // Exposes per-id mesh/texture counts, revision counters, and single-id buffer copies.
  it("queries per id mesh and texture versions and copies single resources", () => {
    const w = makeFakeWasm({ aurora_texture_srgb: (_h, id) => (id === 0 ? 1 : 0) });
    const scene = new AuroraScene(w, PRESETS.quiet);

    assert.equal(scene.meshCount(), 2);
    assert.equal(scene.meshVersionAt(0), 1);
    assert.equal(scene.meshVersionAt(1), 5);
    const m0 = scene.mesh(0);
    assert.equal(m0.id, 0);
    assert.deepEqual(Array.from(m0.vertices), [1, 2, 3, 0, 1, 0]);
    assert.deepEqual(Array.from(m0.surface), [0.25, 0.75, 1, 0, 0, 1]);
    assert.equal(scene.mesh(1).surface, null);

    assert.equal(scene.textureCount(), 1);
    assert.equal(scene.textureVersion(0), 3);
    assert.equal(scene.textureVersion(9), 0);
    const t0 = scene.texture(0);
    assert.equal(t0.id, 0);
    assert.equal(t0.srgb, true);
    assert.deepEqual(Array.from(t0.pixels), [30, 220, 110, 255]);
  });
});
