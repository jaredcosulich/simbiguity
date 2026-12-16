import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  aeolianFromExports,
  ENGINE,
  EXPORTS,
  loadAeolian,
} from "./aeolian.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(1024) } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.aeolian_abi_version = () => version;
  w.aeolian_new = (code) => code + 10;
  return Object.assign(w, overrides);
}

describe("aeolianFromExports", () => {
  // Validates ABI version metadata, accepts matching version, and resolves scenes by slug or numeric code.
  it("checks ABI contract and constructs scenes by slug or numeric code", () => {
    assert.equal(ENGINE, "aeolian");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("aeolian_abi_version"));
    assert.ok(EXPORTS.includes("aeolian_flip_wind"));

    const api = aeolianFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "aeolian");
    assert.equal(api.bridge.abiVersion, 1);

    const bySlug = api.scene("snowfence");
    assert.equal(bySlug.handle, 12);
    const byNum = api.scene(3);
    assert.equal(byNum.handle, 13);
    const fallback = api.scene("nonexistent");
    assert.equal(fallback.handle, 10);
  });

  // Rejects mismatched ABI version with BridgeVersionError before invoking any scene calls.
  it("refuses an unsupported ABI version", () => {
    assert.throws(() => aeolianFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadAeolian", () => {
  // Rejects a WebAssembly module that lacks aeolian_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not an aeolian bridge", async () => {
    await assert.rejects(loadAeolian(EMPTY_WASM), BridgeVersionError);
  });
});
