import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  CAMERA_MODES,
  ENGINE,
  EXPORTS,
  hurricanesFromExports,
  loadHurricanes,
  PRESETS,
} from "./hurricanes.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(1024) } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.hurricanes_abi_version = () => version;
  w.hurricanes_new = (preset) => preset + 1;
  w.hurricanes_fingerprint = () => 12345n;
  return Object.assign(w, overrides);
}

describe("hurricanesFromExports", () => {
  // Validates ABI metadata and HurricaneScene construction by preset slug or code.
  it("checks ABI contract and constructs a hurricane scene handle", () => {
    assert.equal(ENGINE, "hurricanes");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("hurricanes_abi_version"));
    assert.ok(EXPORTS.includes("hurricanes_fingerprint"));
    assert.equal(PRESETS.orbit, 0);
    assert.equal(CAMERA_MODES.eye, 1);

    const api = hurricanesFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "hurricanes");
    assert.equal(api.bridge.abiVersion, 1);

    const sim = api.scene("landfall");
    assert.equal(sim.handle, PRESETS.landfall + 1);
    assert.equal(sim.fingerprint(), 12345n);
    sim.free();
  });

  // Rejects mismatched ABI version with BridgeVersionError before running exports.
  it("refuses an unsupported hurricanes ABI version", () => {
    assert.throws(() => hurricanesFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadHurricanes", () => {
  // Rejects an empty WebAssembly module lacking hurricanes_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a hurricanes bridge", async () => {
    await assert.rejects(loadHurricanes(EMPTY_WASM), BridgeVersionError);
  });
});
