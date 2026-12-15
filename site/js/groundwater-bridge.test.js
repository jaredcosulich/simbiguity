import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { GroundwaterScene, PRESETS } from "./groundwater-bridge.js";

function makeFakeWasm(overrides = {}) {
  const buf = new ArrayBuffer(4096);
  const u8 = new Uint8Array(buf);
  const f32 = new Float32Array(buf);
  const u32 = new Uint32Array(buf);
  const enc = new TextEncoder();

  const errMsg = enc.encode("bad groundwater call");
  u8.set(errMsg, 16);

  const jsonMsg = enc.encode(JSON.stringify({ preset: "hillside", maxHeadM: 31.4 }));
  u8.set(jsonMsg, 128);

  f32.set([1, 2, 3, 0, 1, 0], 512 / 4);
  u32.set([0, 1, 2], 640 / 4);
  f32.set([0.25, 0.75, 1, 0, 0, 1], 768 / 4);
  u8.set([120, 160, 210, 255], 1024);
  u32.set([10, 20, 30], 1280 / 4);
  f32.set([2, 30, 15, 22, 12, 0.5, 4.0], 1536 / 4);

  const calls = [];
  return {
    memory: { buffer: buf },
    calls,
    groundwater_new: (code) => {
      calls.push(["new", code]);
      return code === 99 ? 0 : 7;
    },
    groundwater_last_error_ptr: () => 16,
    groundwater_last_error_len: () => errMsg.length,
    groundwater_set_rain: (h, v) => {
      calls.push(["set_rain", h, v]);
      return 0;
    },
    groundwater_set_well: (h, v) => {
      calls.push(["set_well", h, v]);
      return 0;
    },
    groundwater_set_pco2: (h, s, c) => {
      calls.push(["set_pco2", h, s, c]);
      return 0;
    },
    groundwater_advance: (h, yr) => {
      calls.push(["advance", h, yr]);
      return 0;
    },
    groundwater_orbit: (h, y, p) => {
      calls.push(["orbit", h, y, p]);
      return 0;
    },
    groundwater_zoom: (h, f) => {
      calls.push(["zoom", h, f]);
      return 0;
    },
    groundwater_mesh_version: () => 4,
    groundwater_fingerprint: () => 123456789n,
    groundwater_mesh_count: () => 2,
    groundwater_mesh_vertices_ptr: () => 512,
    groundwater_mesh_vertices_len: () => 6,
    groundwater_mesh_indices_ptr: () => 640,
    groundwater_mesh_indices_len: () => 3,
    groundwater_mesh_surface_ptr: () => 768,
    groundwater_mesh_surface_len: (_h, id) => (id === 0 ? 6 : 0),
    groundwater_texture_count: () => 1,
    groundwater_texture_width: () => 1,
    groundwater_texture_height: () => 1,
    groundwater_texture_srgb: () => 1,
    groundwater_texture_pixels_ptr: () => 1024,
    groundwater_texture_pixels_len: () => 4,
    groundwater_encode: () => 3,
    groundwater_commands_ptr: () => 1280,
    groundwater_section_ptr: () => 1536,
    groundwater_section_len: () => 7,
    groundwater_readouts: () => jsonMsg.length,
    groundwater_text_ptr: () => 128,
    groundwater_free: (h) => {
      calls.push(["free", h]);
    },
    ...overrides,
  };
}

describe("GroundwaterScene", () => {
  // Exposes frozen PRESETS map and throws decoded lastError on null handle.
  it("exports preset codes and throws on null handle", () => {
    assert.deepEqual(PRESETS, { hillside: 0, well: 1, karst: 2, chamber: 3 });
    const w = makeFakeWasm();
    assert.throws(() => new GroundwaterScene(w, 99), /bad groundwater call/);
  });

  // Forwards rain, well, PCO2, advance, orbit, zoom, version, fingerprint, and idempotent free.
  it("forwards controls camera fingerprint and idempotent free calls", () => {
    const w = makeFakeWasm();
    const scene = new GroundwaterScene(w, PRESETS.karst);
    scene.setRain(900);
    scene.setWell(12.5);
    scene.setPco2(0.025, 0.0005);
    scene.advance(1000);
    scene.orbit(0.1, -0.05);
    scene.zoom(0.9);
    assert.equal(scene.meshVersion(), 4);
    assert.equal(scene.fingerprint(), 123456789n);
    scene.free();
    scene.free();

    assert.deepEqual(w.calls, [
      ["new", 2],
      ["set_rain", 7, 900],
      ["set_well", 7, 12.5],
      ["set_pco2", 7, 0.025, 0.0005],
      ["advance", 7, 1000],
      ["orbit", 7, 0.1, -0.05],
      ["zoom", 7, 0.9],
      ["free", 7],
    ]);
  });

  // Copies meshes, textures, command buffers, section profile, and JSON readouts out of WASM memory.
  it("copies meshes textures section frames and readouts from WASM memory", () => {
    const w = makeFakeWasm();
    const scene = new GroundwaterScene(w, PRESETS.hillside);

    const meshes = scene.meshes();
    assert.equal(meshes.length, 2);
    assert.deepEqual(Array.from(meshes[0].vertices), [1, 2, 3, 0, 1, 0]);
    assert.deepEqual(Array.from(meshes[0].indices), [0, 1, 2]);
    assert.deepEqual(Array.from(meshes[0].surface), [0.25, 0.75, 1, 0, 0, 1]);
    assert.equal(meshes[1].surface, null);

    const textures = scene.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual(Array.from(textures[0].pixels), [120, 160, 210, 255]);

    assert.deepEqual(Array.from(scene.section()), [2, 30, 15, 22, 12, 0.5, 4.0]);
    assert.deepEqual(Array.from(scene.frame(640, 480)), [10, 20, 30]);
    assert.deepEqual(scene.readouts(), { preset: "hillside", maxHeadM: 31.4 });
  });

  // Throws decoded error text whenever a WASM export returns a negative status code.
  it("throws decoded error message when bridge call fails", () => {
    const w = makeFakeWasm({ groundwater_set_rain: () => -1 });
    const scene = new GroundwaterScene(w, PRESETS.hillside);
    assert.throws(() => scene.setRain(-1), /bad groundwater call/);
  });
});
