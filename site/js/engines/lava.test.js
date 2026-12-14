import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  lavaFromExports,
  loadLava,
} from "./lava.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(1024) } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.lava_abi_version = () => version;
  w.lava_new = (code) => code + 20;
  return Object.assign(w, overrides);
}

describe("lavaFromExports", () => {
  // Validates ABI metadata and constructs scenes from slug, numeric code, or fallback default.
  it("checks ABI contract and constructs lava scenes by slug or numeric code", () => {
    assert.equal(ENGINE, "lava");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("lava_abi_version"));
    assert.ok(EXPORTS.includes("lava_set_vent"));
    assert.ok(EXPORTS.includes("lava_fingerprint"));

    const api = lavaFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "lava");
    assert.equal(api.bridge.abiVersion, 1);

    assert.equal(api.scene("stall").handle, 21);
    assert.equal(api.scene(2).handle, 22);
    assert.equal(api.scene("unknown-slug").handle, 20);
  });

  // Rejects mismatched ABI version with BridgeVersionError before running scene exports.
  it("refuses an unsupported lava ABI version", () => {
    assert.throws(() => lavaFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadLava", () => {
  // Rejects an empty WebAssembly module lacking lava_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a lava bridge", async () => {
    await assert.rejects(loadLava(EMPTY_WASM), BridgeVersionError);
  });
});
