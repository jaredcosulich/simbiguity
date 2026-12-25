// Unit tests for site/js/engines/lightning.js: scene codes, readout decoding,
// snapshot reading, bridge method routing, and loader ABI verification.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  SCENE_CODES,
  decodeReadouts,
  lightningFromExports,
  loadLightning,
  sceneCodeFor,
} from "./lightning.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

describe("sceneCodeFor and decodeReadouts", () => {
  // Resolves valid scene names and numeric codes 0..3 while rejecting unknown scenes.
  it("resolves lightning scene slugs and rejects unknown values", () => {
    assert.equal(sceneCodeFor("storm"), SCENE_CODES.storm);
    assert.equal(sceneCodeFor("rod"), SCENE_CODES.rod);
    assert.equal(sceneCodeFor("eta"), SCENE_CODES.eta);
    assert.equal(sceneCodeFor("lichtenberg"), SCENE_CODES.lichtenberg);
    assert.equal(sceneCodeFor(2), 2);
    assert.throws(() => sceneCodeFor("unknown"), /unknown lightning scene/);
    assert.throws(() => sceneCodeFor(9), /unknown lightning scene/);
  });

  // Decodes the 16-slot readouts buffer into named physical fields with defaults for missing slots.
  it("decodes summary readouts buffer into named fields", () => {
    const out = decodeReadouts([
      2.5, 42, 18, 12.5, 34.0, 1.0, 3, 1.32, 0.99, 3.0, 1.8, 1.0, 20, 17, 22.0, 48.0,
    ]);
    assert.equal(out.eta, 2.5);
    assert.equal(out.segmentCount, 42);
    assert.equal(out.mainChannelSegments, 18);
    assert.equal(out.contacted, true);
    assert.equal(out.struckStructureId, 3);
    assert.equal(out.houseProtected, true);
    assert.equal(out.totalStrikes, 20);
    assert.equal(out.primaryTargetHits, 17);
    assert.equal(out.rodHeight, 22.0);
    assert.equal(out.sphereRadius, 48.0);

    const defaults = decodeReadouts([]);
    assert.equal(defaults.eta, 2.0);
    assert.equal(defaults.contacted, false);
    assert.equal(defaults.struckStructureId, -1);
  });
});

describe("lightningFromExports and loadLightning", () => {
  // Wraps verified exports, reads full snapshots, routes camera/render/asset methods, and surfaces errors.
  it("routes scene lifecycle snapshot rendering meshes textures and errors", () => {
    const mem = new ArrayBuffer(8192);
    new Float64Array(mem, 64, 4).set([0.1, 0.2, 0.3, 0.4]);
    new Float64Array(mem, 128, 6).set([0, 0, 1, 1, 1, 0]);
    new Float64Array(mem, 256, 2).set([0.5, 1.0]);
    new Float64Array(mem, 320, 4).set([1, 2, 3, 4]);
    new Float64Array(mem, 400, 16).set([2.0, 1, 1, 10, 20, 1, 0, 1.4, 0.98, 3, 1, 1, 5, 4, 18, 45]);
    new Uint32Array(mem, 600, 2).set([7, 8]);
    new Float32Array(mem, 640, 3).set([1, 2, 3]);
    new Uint32Array(mem, 672, 3).set([0, 1, 2]);
    new Float32Array(mem, 704, 2).set([0.5, 0.5]);
    new Uint8Array(mem, 736, 4).set([10, 20, 30, 255]);
    new Uint8Array(mem, 768, 8).set([1, 2, 3, 4, 5, 6, 7, 8]);
    const errBytes = new TextEncoder().encode("strike failed");
    new Uint8Array(mem, 800, errBytes.length).set(errBytes);

    let okFlag = 1;
    let growthStepRc = 1;
    let growthDoneFlag = 0;
    const w = { memory: { buffer: mem } };
    for (const name of EXPORTS) w[name] = () => 1;
    Object.assign(w, {
      lightning_abi_version: () => ABI_VERSION,
      lightning_last_error_ptr: () => 800,
      lightning_last_error_len: () => errBytes.length,
      lightning_new: () => okFlag,
      lightning_new_incremental: () => okFlag,
      lightning_begin_strike: () => okFlag,
      lightning_step_growth: () => (okFlag ? growthStepRc : 0),
      lightning_growth_done: () => growthDoneFlag,
      lightning_strike: () => okFlag,
      lightning_run_batch: () => okFlag,
      lightning_step: () => okFlag,
      lightning_set_params: () => okFlag,
      lightning_set_view_flags: () => okFlag,
      lightning_set_flash_time: () => okFlag,
      lightning_tick: () => okFlag,
      lightning_orbit_camera: () => okFlag,
      lightning_zoom_camera: () => okFlag,
      lightning_width: () => 2,
      lightning_height: () => 2,
      lightning_cell_size: () => 0.5,
      lightning_potentials_ptr: () => 64,
      lightning_segments_count: () => 1,
      lightning_segments_ptr: () => 128,
      lightning_envelope_len: () => 2,
      lightning_envelope_ptr: () => 256,
      lightning_structures_count: () => 1,
      lightning_structures_ptr: () => 320,
      lightning_readouts_len: () => 16,
      lightning_readouts_ptr: () => 400,
      lightning_fractal_dim_3d: () => 1.55,
      lightning_fractal_r2_3d: () => 0.97,
      lightning_bolt_3d_segments: () => 9,
      lightning_render_frame: () => 2,
      lightning_commands_ptr: () => 600,
      lightning_fingerprint: () => 123n,
      lightning_mesh_version: () => 3,
      lightning_mesh_count: () => 1,
      lightning_mesh_vertices_ptr: () => 640,
      lightning_mesh_vertices_len: () => 3,
      lightning_mesh_indices_ptr: () => 672,
      lightning_mesh_indices_len: () => 3,
      lightning_mesh_surface_ptr: () => 704,
      lightning_mesh_surface_len: () => 2,
      lightning_texture_version: () => 2,
      lightning_texture_count: () => 1,
      lightning_texture_width: () => 1,
      lightning_texture_height: () => 1,
      lightning_texture_srgb: () => 1,
      lightning_texture_pixels_ptr: () => 736,
      lightning_texture_pixels_len: () => 4,
      lightning_cloud_volume_size: () => 2,
      lightning_cloud_volume_len: () => 8,
      lightning_cloud_volume_ptr: () => 768,
    });

    const api = lightningFromExports(w);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);

    const snap = api.createScene({ scene: "rod" });
    assert.equal(snap.width, 2);
    assert.equal(snap.potentials.length, 4);
    assert.equal(snap.readouts.fractalDimension3d, 1.55);
    assert.equal(snap.readouts.bolt3dSegments, 9);

    assert.equal(api.strike(7).segmentCount, 1);
    assert.equal(api.createSceneIncremental({ scene: "storm", seed: 7 }).segmentCount, 1);
    assert.equal(api.beginStrike(8).segmentCount, 1);
    assert.equal(api.growthDone(), false);
    assert.equal(api.stepGrowth(16), false);
    growthStepRc = 2;
    growthDoneFlag = 1;
    assert.equal(api.stepGrowth(16), true);
    assert.equal(api.growthDone(), true);
    assert.equal(api.runBatch(5).structureCount, 1);
    assert.equal(api.step(10).envelope.length, 2);
    assert.equal(api.setParams({ eta: 3.0 }).readouts.eta, 2.0);
    api.setViewFlags({ showSphere: true, showField: true });
    api.setFlashTime(0.1);
    api.tick(0.016);
    api.orbit(0.1, 0.2);
    api.zoom(1.1);

    assert.deepEqual(Array.from(api.renderFrame(640, 480)), [7, 8]);
    assert.equal(api.fingerprint(), 123n);
    assert.equal(api.meshVersion(), 3);
    assert.equal(api.meshCount(), 1);
    assert.deepEqual(Array.from(api.meshVertices(0)), [1, 2, 3]);
    assert.deepEqual(Array.from(api.meshIndices(0)), [0, 1, 2]);
    assert.deepEqual(Array.from(api.meshSurface(0)), [0.5, 0.5]);
    assert.equal(api.textureVersion(), 2);
    assert.equal(api.textureCount(), 1);
    assert.equal(api.textureWidth(0), 1);
    assert.equal(api.textureHeight(0), 1);
    assert.equal(api.textureSrgb(0), true);
    assert.deepEqual(Array.from(api.texturePixels(0)), [10, 20, 30, 255]);
    assert.equal(api.cloudVolume().size, 2);
    assert.equal(api.cloudVolume().data.length, 8);

    okFlag = 0;
    assert.throws(() => api.strike(1), /strike failed/);
  });

  // Verifies loadLightning rejects non-bridge WASM bytes with BridgeVersionError.
  it("rejects non-bridge wasm bytes via loadLightning", async () => {
    await assert.rejects(() => loadLightning(EMPTY_WASM), BridgeVersionError);
  });
});
