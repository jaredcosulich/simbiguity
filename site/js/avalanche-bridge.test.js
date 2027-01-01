import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { AvalancheScene, CLICK_MODES, PRESETS } from "./avalanche-bridge.js";

function makeFakeWasm(overrides = {}) {
  const buf = new ArrayBuffer(4096);
  const u8 = new Uint8Array(buf);
  const enc = new TextEncoder();

  const errBytes = enc.encode("boom error");
  u8.set(errBytes, 16);

  const jsonBytes = enc.encode('{"preset":"dry","peakSpeedMps":25.0}');
  u8.set(jsonBytes, 128);

  new Float32Array(buf, 256, 6).set([1, 2, 3, 0, 1, 0]);
  new Uint32Array(buf, 320, 3).set([0, 1, 2]);
  new Float32Array(buf, 384, 6).set([0.5, 0.5, 1, 0, 0, 1]);
  new Uint8Array(buf, 448, 16).fill(200);
  new Uint32Array(buf, 512, 4).set([10, 20, 30, 40]);

  const calls = [];
  const w = {
    memory: { buffer: buf },
    calls,
    avalanche_new: (code) => {
      calls.push(["new", code]);
      return 7;
    },
    avalanche_new_custom: (code, slab, warmup) => {
      calls.push(["new_custom", code, slab, warmup]);
      return 9;
    },
    avalanche_new_warmed: (code, slab, mu, xi, ent, warmup) => {
      calls.push(["new_warmed", code, slab, mu, xi, ent, warmup]);
      return 11;
    },
    avalanche_free: (h) => calls.push(["free", h]),
    avalanche_last_error_ptr: () => 16,
    avalanche_last_error_len: () => errBytes.length,
    avalanche_step: (h, dt) => {
      calls.push(["step", h, dt]);
      return 0;
    },
    avalanche_set_params: (h, mu, xi, slab, ent) => {
      calls.push(["set_params", h, mu, xi, slab, ent]);
      return 0;
    },
    avalanche_trigger_slab: (h, x, z) => {
      calls.push(["trigger_slab", h, x, z]);
      return 0;
    },
    avalanche_place_berm: (h, x, z) => {
      calls.push(["place_berm", h, x, z]);
      return 0;
    },
    avalanche_click: (h, px, py, width, height, mode) => {
      calls.push(["click", h, px, py, width, height, mode]);
      return 1;
    },
    avalanche_orbit: (h, dy, dp) => {
      calls.push(["orbit", h, dy, dp]);
      return 0;
    },
    avalanche_zoom: (h, f) => {
      calls.push(["zoom", h, f]);
      return 0;
    },
    avalanche_set_camera: (h, y, p, d) => {
      calls.push(["set_camera", h, y, p, d]);
      return 0;
    },
    avalanche_mesh_version: () => 4,
    avalanche_texture_version: () => 7,
    avalanche_fingerprint: () => 0x1234n,
    avalanche_mesh_count: () => 1,
    avalanche_mesh_vertices_ptr: () => 256,
    avalanche_mesh_vertices_len: () => 6,
    avalanche_mesh_indices_ptr: () => 320,
    avalanche_mesh_indices_len: () => 3,
    avalanche_mesh_surface_ptr: () => 384,
    avalanche_mesh_surface_len: () => 6,
    avalanche_texture_count: () => 1,
    avalanche_texture_width: () => 2,
    avalanche_texture_height: () => 2,
    avalanche_texture_srgb: () => 1,
    avalanche_texture_pixels_ptr: () => 448,
    avalanche_texture_pixels_len: () => 16,
    avalanche_encode: () => 4,
    avalanche_commands_ptr: () => 512,
    avalanche_readouts: () => jsonBytes.length,
    avalanche_text_ptr: () => 128,
    ...overrides,
  };
  return w;
}

describe("AvalancheScene", () => {
  // Wraps WASM exports, copies typed arrays cleanly out of linear memory, and frees once.
  it("delegates commands copies mesh texture command buffers and parses readouts", () => {
    const w = makeFakeWasm();
    const scene = new AvalancheScene(w, PRESETS.dry);
    assert.equal(scene.handle, 7);

    scene.step(0.5);
    scene.setParams(0.2, 1800, 2.8, true);
    scene.triggerSlab(96, 256);
    scene.placeBerm(310, 256);
    assert.equal(scene.click(120, 90, 400, 300, "berm"), true);
    assert.equal(scene.click(120, 90, 400, 300, CLICK_MODES.slab), true);
    scene.orbit(0.1, -0.1);
    scene.zoom(0.9);
    scene.setCamera(0.7, 0.4, 19);

    assert.equal(scene.meshVersion(), 4);
    assert.equal(scene.textureVersion(), 7);
    assert.equal(scene.fingerprint(), 0x1234n);
    assert.equal(scene.meshes()[0].vertices[0], 1);
    assert.equal(scene.textures()[0].pixels[0], 200);
    assert.deepEqual(Array.from(scene.frame(320, 240)), [10, 20, 30, 40]);
    assert.equal(scene.readouts().preset, "dry");

    scene.free();
    scene.free();
    assert.equal(w.calls.filter((c) => c[0] === "free").length, 1);

    const custom = new AvalancheScene(w, PRESETS.wet, 3.0, 5.0);
    assert.equal(custom.handle, 9);
    custom.free();

    const warmed = AvalancheScene.warmed(w, PRESETS.berm, 2.9, 0.15, 2050, true, 15.5);
    assert.equal(warmed.handle, 11);
    assert.deepEqual(
      w.calls.find((c) => c[0] === "new_warmed"),
      ["new_warmed", PRESETS.berm, 2.9, 0.15, 2050, 1, 15.5],
    );
    warmed.free();

    const warmedNoEnt = AvalancheScene.warmed(w, PRESETS.rock, 3.4, 0.48, 340, false, 14.0);
    assert.deepEqual(
      w.calls.filter((c) => c[0] === "new_warmed")[1],
      ["new_warmed", PRESETS.rock, 3.4, 0.48, 340, 0, 14.0],
    );
    warmedNoEnt.free();
  });

  // Surfaces WASM UTF-8 error strings when construction fails or an export returns negative status.
  it("throws decoded UTF-8 error on null handle or negative return code", () => {
    const failNew = makeFakeWasm({ avalanche_new: () => 0 });
    assert.throws(() => new AvalancheScene(failNew, 99), /boom error/);

    const failWarmed = makeFakeWasm({ avalanche_new_warmed: () => 0 });
    assert.throws(() => AvalancheScene.warmed(failWarmed, 99, 2.6, 0.15, 2000, true, 11.5), /boom error/);

    const failStep = makeFakeWasm({ avalanche_step: () => -1 });
    const s = new AvalancheScene(failStep, PRESETS.dry);
    assert.throws(() => s.step(1.0), /boom error/);
    s.free();
  });
});
