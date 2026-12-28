import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError, bridgeFromExports } from "./bridge.js";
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
    assert.equal(ABI_VERSION, 2);
    assert.ok(EXPORTS.includes("glaciers_abi_version"));
    assert.ok(EXPORTS.includes("glaciers_set_climate"));
    assert.ok(EXPORTS.includes("glaciers_fingerprint"));

    const api = glaciersFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "glaciers");
    assert.equal(api.bridge.abiVersion, 2);

    assert.equal(api.scene("retreat").handle, 31);
    assert.equal(api.scene(2).handle, 32);
    assert.equal(api.scene("unknown-slug").handle, 30);
  });

  // Rejects mismatched ABI version with BridgeVersionError before running scene exports.
  it("refuses an unsupported glaciers ABI version", () => {
    assert.throws(() => glaciersFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });

  // Ensures an older v1 glaciers module refuses the v2 bridge with the same-release download guidance.
  it("rejects v1 glaciers module paired with v2 bridge exports", () => {
    const v1Spec = { engine: ENGINE, abiVersion: 1, exports: EXPORTS };
    assert.throws(
      () => bridgeFromExports(fakeExports(ABI_VERSION), v1Spec),
      (err) => {
        assert.ok(err instanceof BridgeVersionError);
        assert.match(err.message, /simbiguity_glaciers_wasm\.wasm speaks glaciers browser API version 2/);
        assert.match(err.message, /glaciers\.js speaks version 1/);
        assert.match(err.message, /Download both files from the same release/);
        return true;
      },
    );
  });
});

describe("loadGlaciers", () => {
  // Rejects an empty WebAssembly module lacking glaciers_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a glaciers bridge", async () => {
    await assert.rejects(loadGlaciers(EMPTY_WASM), BridgeVersionError);
  });
});
