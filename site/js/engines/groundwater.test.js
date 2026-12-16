import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  groundwaterFromExports,
  loadGroundwater,
} from "./groundwater.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(1024) } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.groundwater_abi_version = () => version;
  w.groundwater_new = (code) => code + 40;
  return Object.assign(w, overrides);
}

describe("groundwaterFromExports", () => {
  // Validates ABI metadata and constructs groundwater scenes by slug, numeric code, or fallback.
  it("checks ABI contract and constructs groundwater scenes by slug or code", () => {
    assert.equal(ENGINE, "groundwater");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("groundwater_abi_version"));
    assert.ok(EXPORTS.includes("groundwater_set_rain"));
    assert.ok(EXPORTS.includes("groundwater_set_well"));
    assert.ok(EXPORTS.includes("groundwater_set_pco2"));
    assert.ok(EXPORTS.includes("groundwater_fingerprint"));

    const api = groundwaterFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "groundwater");
    assert.equal(api.bridge.abiVersion, 1);

    assert.equal(api.scene("well").handle, 41);
    assert.equal(api.scene(2).handle, 42);
    assert.equal(api.scene("chamber").handle, 43);
    assert.equal(api.scene("unknown").handle, 40);
  });

  // Refuses mismatched ABI version with BridgeVersionError before running exports.
  it("refuses an unsupported groundwater ABI version", () => {
    assert.throws(
      () => groundwaterFromExports(fakeExports(ABI_VERSION + 1)),
      BridgeVersionError,
    );
  });
});

describe("loadGroundwater", () => {
  // Rejects an empty WebAssembly binary lacking groundwater_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a groundwater bridge", async () => {
    await assert.rejects(loadGroundwater(EMPTY_WASM), BridgeVersionError);
  });
});
