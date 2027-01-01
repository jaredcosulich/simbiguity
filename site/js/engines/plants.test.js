import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  loadPlants,
  plantsFromExports,
} from "./plants.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const calls = [];
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.plants_abi_version = () => version;
  w.plants_new = (code, species, age, seed) => { calls.push(["new", code, species, age, seed]); return 4; };
  w.plants_grow_year = (h) => { calls.push(["grow", h]); return 0; };
  w.plants_free = (h) => { calls.push(["free", h]); return 0; };
  w.plants_forest_new = (preset, seed) => { calls.push(["forest_new", preset, seed]); return 9; };
  w.plants_forest_step = (h, years) => { calls.push(["forest_step", h, years]); return 0; };
  w.plants_forest_free = (h) => { calls.push(["forest_free", h]); return 0; };
  return { w: Object.assign(w, overrides), calls };
}

describe("plantsFromExports", () => {
  // Validates ABI metadata, enum maps, and GardenScene and ForestStand construction over fake exports.
  it("checks ABI contract and constructs garden scenes and forest stands", () => {
    assert.equal(ENGINE, "plants");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("plants_abi_version"));

    const { w, calls } = fakeExports(ABI_VERSION);
    const api = plantsFromExports(w);
    assert.equal(api.bridge.engine, "plants");
    assert.equal(api.bridge.abiVersion, 1);
    assert.equal(api.isWorker, false);
    assert.equal(api.SCENES["birch-seasons"], 2);
    assert.equal(api.SPECIES.birch, 1);
    assert.equal(api.FOREST_PRESETS["storm-gap"], 1);

    const garden = api.scene("birch-seasons", { species: "birch", age: 5, seed: 11 });
    assert.equal(garden.handle, 4);
    garden.growYear();
    garden.free();

    const forest = api.forest("storm-gap", { seed: 99 });
    assert.equal(forest.handle, 9);
    forest.step(3);
    forest.free();

    assert.deepEqual(calls, [
      ["new", 2, 1, 5, 11],
      ["grow", 4],
      ["free", 4],
      ["forest_new", 1, 99],
      ["forest_step", 9, 3],
      ["forest_free", 9],
    ]);
  });

  // Rejects mismatched ABI version with BridgeVersionError before constructing scenes.
  it("refuses an unsupported plants ABI version", () => {
    assert.throws(() => plantsFromExports(fakeExports(ABI_VERSION + 1).w), BridgeVersionError);
  });
});

describe("loadPlants", () => {
  // Rejects an empty WebAssembly module lacking plants_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a plants bridge", async () => {
    await assert.rejects(() => loadPlants(EMPTY_WASM), BridgeVersionError);
  });
});
