import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, existsSync } from "node:fs";

import {
  TERRAIN_PRESETS,
  TERRAIN_VIEWS,
  TerrainWorld,
  decodeTerrainReadouts,
} from "./terrain-bridge.js";
import { ABI_VERSION, ENGINE, EXPORTS, loadTerrain, terrainFromExports } from "./engines/terrain.js";

describe("decodeTerrainReadouts", () => {
  // Decodes all 16 float64 readout slots in exact ABI order.
  it("names every terrain readout slot", () => {
    const raw = [
      12.5, 560.0, 1180.0, 140.0,
      10.0, 41.5, 2.0, 0.71,
      0.92, 0.86, 0.78,
      6, 12288, 1_000_000, 35, 195.2,
    ];
    assert.deepEqual(decodeTerrainReadouts(raw), {
      eye: { x: 12.5, y: 560.0, z: 1180.0 },
      groundY: 140.0,
      hour: 10.0,
      sunElevationDeg: 41.5,
      turbidity: 2.0,
      transmittance10kmG: 0.71,
      transmittance4km: [0.92, 0.86, 0.78],
      clipmapRings: 6,
      clipmapVertices: 12288,
      elapsedYears: 1_000_000,
      elapsedStormSeconds: 35,
      reliefMeters: 195.2,
    });
  });
});

function fakeTerrainExports() {
  const memory = { buffer: new ArrayBuffer(4096) };
  new Float32Array(memory.buffer, 0, 6).set([1, 2, 3, 0, 1, 0]);
  new Uint32Array(memory.buffer, 64, 3).set([0, 1, 2]);
  new Float32Array(memory.buffer, 128, 4).set([10, 20, 30, 40]);
  new Float32Array(memory.buffer, 160, 4).set([0, 0.5, 0.8, 1]);
  new Float32Array(memory.buffer, 192, 4).set([0, 0, 1.5, 0]);
  new Float32Array(memory.buffer, 224, 4).set([0, 0.1, 0.2, 0]);
  new Uint8Array(memory.buffer, 256, 4).set([0, 1, 2, 3]);
  new Uint8Array(memory.buffer, 272, 4).set([0, 0, 200, 0]);
  new Uint8Array(memory.buffer, 288, 4).set([0, 100, 180, 255]);
  new Uint32Array(memory.buffer, 320, 4).set([9, 8, 7, 6]);
  new Float64Array(memory.buffer, 384, 16).set([
    0, 560, 1180, 120,
    10, 40, 2, 0.72,
    0.9, 0.85, 0.78,
    6, 10000, 250_000, 12, 160,
  ]);
  const calls = [];
  const w = {
    memory,
    terrain_abi_version: () => ABI_VERSION,
    terrain_last_error_ptr: () => 0,
    terrain_last_error_len: () => 0,
    terrain_new: (...a) => { calls.push(["new", ...a]); return 3; },
    terrain_new_preset: (...a) => { calls.push(["newPreset", ...a]); return 3; },
    terrain_size: () => 2,
    terrain_step: (...a) => { calls.push(["step", ...a]); return 0; },
    terrain_storm_step: (...a) => { calls.push(["storm", ...a]); return 0; },
    terrain_set_uplift: (...a) => { calls.push(["uplift", ...a]); return 0; },
    terrain_set_sky: (...a) => { calls.push(["sky", ...a]); return 0; },
    terrain_set_view: (...a) => { calls.push(["view", ...a]); return 0; },
    terrain_set_debug_rings: (...a) => { calls.push(["rings", ...a]); return 0; },
    terrain_look: (...a) => { calls.push(["look", ...a]); return 0; },
    terrain_move: (...a) => { calls.push(["move", ...a]); return 0; },
    terrain_reset: (...a) => { calls.push(["reset", ...a]); return 0; },
    terrain_years: () => 250_000,
    terrain_storm_seconds: () => 12,
    terrain_hash: () => 0x1234_5678_9abc_def0n,
    terrain_heights_len: () => 4,
    terrain_heights_ptr: () => 128,
    terrain_flow_ptr: () => 160,
    terrain_water_ptr: () => 192,
    terrain_sediment_ptr: () => 224,
    terrain_layers_ptr: () => 256,
    terrain_lake_mask_ptr: () => 272,
    terrain_river_mask_ptr: () => 288,
    terrain_mesh_count: () => 1,
    terrain_mesh_vertices_len: () => 6,
    terrain_mesh_vertices_ptr: () => 0,
    terrain_mesh_indices_len: () => 3,
    terrain_mesh_indices_ptr: () => 64,
    terrain_encode: (...a) => { calls.push(["encode", ...a]); return 4; },
    terrain_commands_ptr: () => 320,
    terrain_readouts: () => 16,
    terrain_readouts_ptr: () => 384,
    terrain_free: (h) => { calls.push(["free", h]); return 0; },
  };
  return { w, calls };
}

describe("TerrainWorld", () => {
  // Validates export manifest, constructs via preset code and copies meshes, fields and frames.
  it("constructs from exports and copies meshes, fields, frames and readouts", () => {
    const { w, calls } = fakeTerrainExports();
    assert.equal(ENGINE, "terrain");
    assert.equal(EXPORTS.length, 36);
    const api = terrainFromExports(w);
    const world = api.world({ preset: "mesa", seed: 77, size: 64 });
    assert.equal(world.handle, 3);
    assert.deepEqual(calls[0], ["newPreset", TERRAIN_PRESETS.mesa, 77n, 64]);

    const meshes = world.meshes();
    const fields = world.fields();
    const frame = world.frame(640, 400);
    const readouts = world.readouts();

    // Mutating linear memory afterwards must not corrupt copied arrays.
    new Uint8Array(w.memory.buffer).fill(0);
    assert.equal(meshes.length, 1);
    assert.deepEqual(Array.from(meshes[0].vertices), [1, 2, 3, 0, 1, 0]);
    assert.deepEqual(Array.from(fields.heights), [10, 20, 30, 40]);
    assert.deepEqual(Array.from(fields.layers), [0, 1, 2, 3]);
    assert.deepEqual(Array.from(fields.lakeMask), [0, 0, 200, 0]);
    assert.deepEqual(Array.from(fields.riverMask), [0, 100, 180, 255]);
    assert.deepEqual(Array.from(frame), [9, 8, 7, 6]);
    assert.equal(readouts.elapsedYears, 250_000);
    assert.equal(world.hash(), 0x1234_5678_9abc_def0n);

    world.stepYears(100_000);
    world.stepStorm(5);
    world.setUplift(1e-4);
    world.setSky(10, 2);
    world.setView("walk");
    world.setDebugRings(true);
    world.look(0.2, -0.1);
    world.move(1, 0, 0.05);
    world.reset();
    world.free();

    assert.equal(calls.some((c) => c[0] === "view" && c[2] === TERRAIN_VIEWS.walk), true);
    assert.equal(calls.at(-1)[0], "free");
  });

  // Throws a descriptive error if terrain_new_preset returns a null handle 0.
  it("throws when terrain_new_preset returns handle 0", () => {
    const { w } = fakeTerrainExports();
    w.terrain_new_preset = () => 0;
    assert.throws(() => new TerrainWorld(w, { preset: "plateau" }), /terrain_new_preset failed/);
  });

  // Loads the real compiled WASM module and verifies bit-exact determinism and frame encoding.
  it("runs compiled simbiguity_terrain_wasm deterministically", async () => {
    const wasmPath = new URL("../pkg/simbiguity_terrain_wasm.wasm", import.meta.url);
    if (!existsSync(wasmPath)) return;
    const bytes = readFileSync(wasmPath);
    const api = await loadTerrain(bytes);
    const w1 = api.world({ preset: "plateau", seed: 42, size: 32 });
    const w2 = api.world({ preset: "plateau", seed: 42, size: 32 });
    w1.stepYears(250_000);
    w2.stepYears(250_000);
    const h1 = w1.hash();
    const h2 = w2.hash();
    assert.equal(h1, h2, "two WASM runs with identical seed and steps must match bit-for-bit");
    assert.equal(
      h1,
      0x32c8_efb1_6168_f845n,
      "WASM height_hash must match native Rust height_hash bit-for-bit",
    );
    const cmds = w1.frame(320, 200);
    assert.ok(cmds.length > 0);
    w1.free();
    w2.free();
  });
});
