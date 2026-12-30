import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  loadThermal,
  thermalFromExports,
} from "./thermal.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const calls = [];
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.thermal_abi_version = () => version;
  w.thermal_new = (code) => { calls.push(["new", code]); return 5; };
  w.thermal_advance = (h, s) => { calls.push(["advance", h, s]); return 3; };
  w.thermal_free = (h) => { calls.push(["free", h]); return 0; };
  return { w: Object.assign(w, overrides), calls };
}

describe("thermalFromExports", () => {
  // Validates ABI metadata and ThermalScene construction over fake exports.
  it("checks ABI contract and constructs thermal scenes", () => {
    assert.equal(ENGINE, "thermal");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("thermal_abi_version"));

    const { w, calls } = fakeExports(ABI_VERSION);
    const api = thermalFromExports(w);
    assert.equal(api.bridge.engine, "thermal");
    assert.equal(api.bridge.abiVersion, 1);

    const scene = api.scene(1);
    assert.equal(scene.handle, 5);
    assert.equal(scene.advance(60), 3);
    scene.free();
    assert.deepEqual(calls, [
      ["new", 1],
      ["advance", 5, 60],
      ["free", 5],
    ]);
  });

  // Rejects mismatched ABI version with BridgeVersionError before constructing scenes.
  it("refuses an unsupported thermal ABI version", () => {
    assert.throws(() => thermalFromExports(fakeExports(ABI_VERSION + 1).w), BridgeVersionError);
  });
});

describe("loadThermal", () => {
  // Rejects an empty WebAssembly module lacking thermal_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a thermal bridge", async () => {
    await assert.rejects(() => loadThermal(EMPTY_WASM), BridgeVersionError);
  });
});
