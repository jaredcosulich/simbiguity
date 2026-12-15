import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  firefliesFromExports,
  loadFireflies,
} from "./fireflies.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(1024) } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.fireflies_abi_version = () => version;
  w.fireflies_new = (code) => Number(code) + 10;
  return Object.assign(w, overrides);
}

describe("firefliesFromExports", () => {
  // Validates ABI metadata and constructs scenes from preset slugs, numeric codes, or dusk fallback.
  it("checks ABI contract and constructs fireflies scenes by slug or numeric code", () => {
    assert.equal(ENGINE, "fireflies");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("fireflies_abi_version"));
    assert.ok(EXPORTS.includes("fireflies_set_controls"));
    assert.ok(EXPORTS.includes("fireflies_set_night"));
    assert.ok(EXPORTS.includes("fireflies_fingerprint"));

    const api = firefliesFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "fireflies");
    assert.equal(api.bridge.abiVersion, 1);

    assert.equal(api.scene("dusk").handle, 10);
    assert.equal(api.scene("waves").handle, 11);
    assert.equal(api.scene("torch").handle, 12);
    assert.equal(api.scene("wall").handle, 13);
    assert.equal(api.scene(2).handle, 12);
    assert.equal(api.scene("unknown-preset").handle, 10);
  });

  // Rejects mismatched ABI version with BridgeVersionError before invoking scene constructors.
  it("refuses an unsupported fireflies ABI version", () => {
    assert.throws(() => firefliesFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadFireflies", () => {
  // Rejects an empty WebAssembly module lacking fireflies_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a fireflies bridge", async () => {
    await assert.rejects(loadFireflies(EMPTY_WASM), BridgeVersionError);
  });
});
