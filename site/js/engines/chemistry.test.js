import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  CHARTS,
  ENGINE,
  EXPORTS,
  FLAME_CHARTS,
  chemistryFromExports,
  loadChemistry,
} from "./chemistry.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const calls = [];
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.chemistry_abi_version = () => version;
  w.chemistry_new = (code) => { calls.push(["new", code]); return 4; };
  w.chemistry_flame_new = (code) => { calls.push(["flame", code]); return 7; };
  w.chemistry_advance = (h, s) => { calls.push(["advance", h, s]); return 30; };
  w.chemistry_free = (h) => { calls.push(["free", h]); return 0; };
  return { w: Object.assign(w, overrides), calls };
}

describe("chemistryFromExports", () => {
  // Validates ABI metadata, chart constants, and scene and flame constructors over fake exports.
  it("checks ABI contract and constructs chemistry and flame scenes", () => {
    assert.equal(ENGINE, "chemistry");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("chemistry_abi_version"));
    assert.deepEqual(CHARTS, { progress: 0, condition: 1 });
    assert.deepEqual(FLAME_CHARTS, { light: 0, second: 1, picture: 2 });

    const { w, calls } = fakeExports(ABI_VERSION);
    const api = chemistryFromExports(w);
    assert.equal(api.bridge.engine, "chemistry");
    assert.equal(api.bridge.abiVersion, 1);

    const scene = api.scene(1);
    assert.equal(scene.handle, 4);
    assert.equal(scene.advance(15), 30);
    scene.free();

    const flame = api.flame(2);
    assert.equal(flame.handle, 7);
    flame.free();

    assert.deepEqual(calls, [
      ["new", 1],
      ["advance", 4, 15],
      ["free", 4],
      ["flame", 2],
      ["free", 7],
    ]);
  });

  // Rejects mismatched ABI version with BridgeVersionError before constructing scenes.
  it("refuses an unsupported chemistry ABI version", () => {
    assert.throws(() => chemistryFromExports(fakeExports(ABI_VERSION + 1).w), BridgeVersionError);
  });
});

describe("loadChemistry", () => {
  // Rejects an empty WebAssembly module lacking chemistry_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a chemistry bridge", async () => {
    await assert.rejects(() => loadChemistry(EMPTY_WASM), BridgeVersionError);
  });
});
