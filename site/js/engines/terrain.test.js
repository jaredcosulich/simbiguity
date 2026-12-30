import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  loadTerrain,
  terrainFromExports,
} from "./terrain.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const calls = [];
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.terrain_abi_version = () => version;
  w.terrain_new_preset = (code, seed, size) => { calls.push(["new", code, seed, size]); return 3; };
  w.terrain_size = () => 64;
  w.terrain_step = (h, years) => { calls.push(["step", h, years]); return 0; };
  w.terrain_years = () => 250000;
  return { w: Object.assign(w, overrides), calls };
}

describe("terrainFromExports", () => {
  // Validates ABI metadata, PRESETS constants, and TerrainWorld construction over fake exports.
  it("checks ABI contract and constructs a TerrainWorld", () => {
    assert.equal(ENGINE, "terrain");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("terrain_abi_version"));

    const { w, calls } = fakeExports(ABI_VERSION);
    const api = terrainFromExports(w);
    assert.equal(api.bridge.engine, "terrain");
    assert.equal(api.bridge.abiVersion, 1);
    assert.equal(api.PRESETS.mesa, 1);

    const world = api.world({ preset: "mesa", seed: 7, size: 64 });
    assert.equal(world.handle, 3);
    assert.equal(world.size, 64);
    world.stepYears(250000);
    assert.equal(world.years(), 250000);
    assert.deepEqual(calls, [
      ["new", 1, 7n, 64],
      ["step", 3, 250000],
    ]);
  });

  // Rejects mismatched ABI version with BridgeVersionError before constructing worlds.
  it("refuses an unsupported terrain ABI version", () => {
    assert.throws(() => terrainFromExports(fakeExports(ABI_VERSION + 1).w), BridgeVersionError);
  });
});

describe("loadTerrain", () => {
  // Rejects an empty WebAssembly module lacking terrain_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a terrain bridge", async () => {
    await assert.rejects(() => loadTerrain(EMPTY_WASM), BridgeVersionError);
  });
});
