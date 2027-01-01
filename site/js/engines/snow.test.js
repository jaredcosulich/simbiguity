import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  loadSnow,
  snowFromExports,
} from "./snow.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const calls = [];
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.snow_abi_version = () => version;
  w.snow_new = (code) => { calls.push(["new", code]); return 3; };
  w.snow_advance = (h, s) => { calls.push(["advance", h, s]); return 0; };
  w.snow_free = (h) => { calls.push(["free", h]); return 0; };
  w.snow_crystal_new = (model, tempC, supersat, radius, seed) => {
    calls.push(["crystal_new", model, tempC, supersat, radius, seed]);
    return 8;
  };
  w.snow_crystal_step = (h, steps) => { calls.push(["crystal_step", h, steps]); return 0; };
  w.snow_crystal_free = (h) => { calls.push(["crystal_free", h]); return 0; };
  return { w: Object.assign(w, overrides), calls };
}

describe("snowFromExports", () => {
  // Validates ABI metadata, SCENES and CRYSTAL_MODELS maps, and scene and crystal constructors.
  it("checks ABI contract and constructs snow scenes and crystals", () => {
    assert.equal(ENGINE, "snow");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("snow_abi_version"));

    const { w, calls } = fakeExports(ABI_VERSION);
    const api = snowFromExports(w);
    assert.equal(api.bridge.engine, "snow");
    assert.equal(api.bridge.abiVersion, 1);
    assert.equal(api.SCENES.thaw, 1);
    assert.equal(api.CRYSTAL_MODELS.reiter, 0);

    const scene = api.scene("thaw");
    assert.equal(scene.handle, 3);
    scene.advance(60);
    scene.free();

    const crystal = api.crystal({ model: "reiter", tempC: -15, supersaturation: 0.2, radius: 30, seed: 9 });
    assert.equal(crystal.handle, 8);
    crystal.step(5);
    crystal.free();

    assert.deepEqual(calls, [
      ["new", 1],
      ["advance", 3, 60],
      ["free", 3],
      ["crystal_new", 0, -15, 0.2, 30, 9n],
      ["crystal_step", 8, 5],
      ["crystal_free", 8],
    ]);
  });

  // Rejects mismatched ABI version with BridgeVersionError before constructing snow scenes.
  it("refuses an unsupported snow ABI version", () => {
    assert.throws(() => snowFromExports(fakeExports(ABI_VERSION + 1).w), BridgeVersionError);
  });
});

describe("loadSnow", () => {
  // Rejects an empty WebAssembly module lacking snow_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a snow bridge", async () => {
    await assert.rejects(() => loadSnow(EMPTY_WASM), BridgeVersionError);
  });
});
