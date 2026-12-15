import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  decodeReadouts,
  ENGINE,
  EXPORTS,
  loadWildfire,
  PRESET_CODES,
  presetCodeFor,
  wildfireFromExports,
} from "./wildfire.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const buf = new ArrayBuffer(4096);
  const readouts = new Float64Array(buf, 512, 12);
  readouts.set([120, 0.75, 900, 1.77, 1.2, 14, 48, 2.3, 6.5, 2.8, 6.0, 2]);
  const w = { memory: { buffer: buf } };
  for (const name of EXPORTS) w[name] = () => 1;
  w.wildfire_abi_version = () => version;
  w.wildfire_width = () => 2;
  w.wildfire_height = () => 2;
  w.wildfire_cell_size = () => 4.0;
  w.wildfire_heights_ptr = () => 0;
  w.wildfire_fuel_ptr = () => 64;
  w.wildfire_burn_ptr = () => 96;
  w.wildfire_flame_ptr = () => 128;
  w.wildfire_intensity_ptr = () => 192;
  w.wildfire_arrival_ptr = () => 256;
  w.wildfire_wind_x_ptr = () => 320;
  w.wildfire_wind_z_ptr = () => 384;
  w.wildfire_moisture_ptr = () => 448;
  w.wildfire_readouts_ptr = () => 512;
  w.wildfire_readouts_len = () => 12;
  w.wildfire_last_error_ptr = () => 0;
  w.wildfire_last_error_len = () => 0;
  w.wildfire_pick = () => 1;
  w.wildfire_pick_x = () => 192.0;
  w.wildfire_pick_z = () => 144.0;
  w.wildfire_render_frame = () => 4;
  w.wildfire_commands_ptr = () => 640;
  w.wildfire_commands_len = () => 4;
  w.wildfire_fingerprint = () => 42n;
  w.wildfire_texture_count = () => 2;
  w.wildfire_texture_width = () => 8;
  w.wildfire_texture_height = () => 8;
  w.wildfire_texture_srgb = () => 1;
  w.wildfire_texture_pixels_ptr = () => 704;
  w.wildfire_texture_pixels_len = () => 16;
  w.wildfire_mesh_version = () => 3;
  w.wildfire_mesh_count = () => 2;
  w.wildfire_mesh_vertices_ptr = () => 768;
  w.wildfire_mesh_vertices_len = () => 6;
  w.wildfire_mesh_indices_ptr = () => 832;
  w.wildfire_mesh_indices_len = () => 3;
  w.wildfire_mesh_surface_ptr = () => 896;
  w.wildfire_mesh_surface_len = () => 6;
  return Object.assign(w, overrides);
}

describe("wildfire engine bridge", () => {
  // presetCodeFor maps all six preset slugs and numeric codes and rejects unknown presets
  it("resolves valid preset slugs and codes and throws on unknown presets", () => {
    assert.equal(ENGINE, "wildfire");
    assert.equal(ABI_VERSION, 1);
    assert.equal(Object.keys(PRESET_CODES).length, 6);
    assert.equal(presetCodeFor("landscape"), 0);
    assert.equal(presetCodeFor("firebreak-breach"), 5);
    assert.equal(presetCodeFor(3), 3);
    assert.throws(() => presetCodeFor("unknown"), /unknown wildfire preset/);
    assert.throws(() => presetCodeFor(9), /unknown wildfire preset/);
  });

  // decodeReadouts extracts all 12 typed summary values with safe defaults for short buffers
  it("decodes flat readout buffers with safe fallback defaults", () => {
    const empty = decodeReadouts(new Float64Array(0));
    assert.equal(empty.timeS, 0);
    assert.equal(empty.aspectRatio, 1);
    assert.equal(empty.deadMoisturePct, 6);

    const full = decodeReadouts(
      new Float64Array([60, 0.5, 900, 1.77, 0.4, 8, 20, 1.02, 5.0, 2.2, 8.0, 3]),
    );
    assert.equal(full.timeS, 60);
    assert.equal(full.peakIntensityKwM, 900);
    assert.equal(full.burningCells, 8);
    assert.equal(full.spotIgnitions, 3);
  });

  // wildfireFromExports wraps all scene, step, and intervention calls and surfaces bridge errors
  it("wraps WASM exports into snapshot-returning methods and checks ABI version", () => {
    const api = wildfireFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "wildfire");
    const snap = api.createScene({ preset: "wind-ellipse", windSpeed: 6.5 });
    assert.equal(snap.width, 2);
    assert.equal(snap.height, 2);
    assert.equal(snap.readouts.peakIntensityKwM, 900);
    assert.equal(api.step(5, 1.0).readouts.spotIgnitions, 2);
    assert.equal(api.setWind(8, 270).cellSize, 4.0);
    assert.equal(api.setMoisture(0.08).fuel.length, 4);
    assert.equal(api.ignite(4, 4).burn.length, 4);
    assert.equal(api.cutFirebreak(0, 0, 8, 8, 4).heights.length, 4);
    assert.equal(api.dropWater(4, 4, 12, 0.35).moisture.length, 4);

    assert.throws(() => wildfireFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
    const errApi = wildfireFromExports(fakeExports(ABI_VERSION, { wildfire_step: () => 0 }));
    assert.throws(() => errApi.step(1, 1.0), /wildfire bridge error/);
  });

  // 3D render, camera, terrain pick, texture, mesh, and fingerprint wrappers read linear memory cleanly
  it("wraps 3D orbit, zoom, pick, encode, textures, meshes, and fingerprint exports", () => {
    const api = wildfireFromExports(fakeExports(ABI_VERSION));
    api.orbit(0.2, -0.1);
    api.zoom(1.1);
    assert.deepEqual(api.pick(320, 240, 640, 480), { xM: 192.0, zM: 144.0 });
    assert.equal(api.encode(640, 480).length, 4);
    assert.equal(api.fingerprint(), 42n);
    assert.equal(api.textureCount(), 2);
    assert.equal(api.textureWidth(0), 8);
    assert.equal(api.textureHeight(0), 8);
    assert.equal(api.textureSrgb(0), true);
    assert.equal(api.texturePixels(0).length, 16);
    assert.equal(api.meshVersion(), 3);
    assert.equal(api.meshCount(), 2);
    assert.equal(api.meshVertices(0).length, 6);
    assert.equal(api.meshIndices(0).length, 3);
    assert.equal(api.meshSurface(0).length, 6);

    const missApi = wildfireFromExports(fakeExports(ABI_VERSION, { wildfire_pick: () => 0 }));
    assert.equal(missApi.pick(0, 0, 640, 480), null);
  });

  // loadWildfire rejects a WebAssembly binary missing wildfire_abi_version
  it("refuses a wasm binary that is not a wildfire bridge", async () => {
    await assert.rejects(loadWildfire(EMPTY_WASM), BridgeVersionError);
  });
});
