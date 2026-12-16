import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  glaciersFromExports,
  loadGlaciers,
} from "./glaciers.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(1024) } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.glaciers_abi_version = () => version;
  w.glaciers_new = (code) => code + 30;
  return Object.assign(w, overrides);
}

describe("glaciersFromExports", () => {
  // Validates ABI metadata and constructs glacier scenes from slug, numeric code, or fallback.
  it("checks ABI contract and constructs glacier scenes by slug or code", () => {
    assert.equal(ENGINE, "glaciers");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("glaciers_abi_version"));
    assert.ok(EXPORTS.includes("glaciers_set_climate"));
    assert.ok(EXPORTS.includes("glaciers_fingerprint"));

    const api = glaciersFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "glaciers");
    assert.equal(api.bridge.abiVersion, 1);

    assert.equal(api.scene("retreat").handle, 31);
    assert.equal(api.scene(2).handle, 32);
    assert.equal(api.scene("unknown-slug").handle, 30);
  });

  // Rejects mismatched ABI version with BridgeVersionError before running scene exports.
  it("refuses an unsupported glaciers ABI version", () => {
    assert.throws(() => glaciersFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadGlaciers", () => {
  // Rejects an empty WebAssembly module lacking glaciers_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a glaciers bridge", async () => {
    await assert.rejects(loadGlaciers(EMPTY_WASM), BridgeVersionError);
  });
});
