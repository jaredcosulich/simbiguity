import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import { ABI_VERSION, ENGINE, EXPORTS, iceFromExports, loadIce } from "./ice.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(1024) } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.ice_abi_version = () => version;
  w.ice_new = (code) => code + 20;
  return Object.assign(w, overrides);
}

describe("iceFromExports", () => {
  // Validates ABI metadata and constructs ice scenes by preset slug, numeric code, or default fallback.
  it("checks ABI contract and constructs ice scenes by slug or code", () => {
    assert.equal(ENGINE, "ice");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("ice_abi_version"));
    assert.ok(EXPORTS.includes("ice_set_weather"));
    assert.ok(EXPORTS.includes("ice_set_salinity"));
    assert.ok(EXPORTS.includes("ice_fingerprint"));

    const api = iceFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "ice");
    assert.equal(api.bridge.abiVersion, 1);

    assert.equal(api.scene("turnover").handle, 20);
    assert.equal(api.scene("black-ice").handle, 21);
    assert.equal(api.scene("polar-sea").handle, 24);
    assert.equal(api.scene(3).handle, 23);
    assert.equal(api.scene("unknown-slug").handle, 21);
  });

  // Rejects an unsupported ABI version with BridgeVersionError before constructing a scene.
  it("refuses an unsupported ice ABI version", () => {
    assert.throws(() => iceFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadIce", () => {
  // Rejects an empty WebAssembly module lacking ice_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not an ice bridge", async () => {
    await assert.rejects(loadIce(EMPTY_WASM), BridgeVersionError);
  });
});
