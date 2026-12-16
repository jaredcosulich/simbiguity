import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  auroraFromExports,
  ENGINE,
  EXPORTS,
  loadAurora,
} from "./aurora.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(1024) } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.aurora_abi_version = () => version;
  w.aurora_new = (code) => code + 40;
  return Object.assign(w, overrides);
}

describe("auroraFromExports", () => {
  // Validates ABI metadata and constructs aurora scenes from slug, numeric code, or fallback.
  it("checks ABI contract and constructs aurora scenes by slug or code", () => {
    assert.equal(ENGINE, "aurora");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("aurora_abi_version"));
    assert.ok(EXPORTS.includes("aurora_set_params"));
    assert.ok(EXPORTS.includes("aurora_fingerprint"));

    const api = auroraFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "aurora");
    assert.equal(api.bridge.abiVersion, 1);

    assert.equal(api.scene("substorm").handle, 41);
    assert.equal(api.scene("dipole").handle, 43);
    assert.equal(api.scene(2).handle, 42);
    assert.equal(api.scene("unknown-slug").handle, 40);
  });

  // Rejects mismatched ABI version with BridgeVersionError before running scene exports.
  it("refuses an unsupported aurora ABI version", () => {
    assert.throws(() => auroraFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadAurora", () => {
  // Rejects an empty WebAssembly module lacking aurora_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not an aurora bridge", async () => {
    await assert.rejects(loadAurora(EMPTY_WASM), BridgeVersionError);
  });
});
