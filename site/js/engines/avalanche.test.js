import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  avalancheFromExports,
  ENGINE,
  EXPORTS,
  loadAvalanche,
} from "./avalanche.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(1024) } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.avalanche_abi_version = () => version;
  w.avalanche_new = (code) => code + 50;
  w.avalanche_new_custom = (code) => code + 80;
  w.avalanche_new_warmed = (code, _slab, _mu, _xi, ent) => code + 100 + ent * 10;
  return Object.assign(w, overrides);
}

describe("avalancheFromExports", () => {
  // Validates ABI metadata and constructs avalanche scenes from slug, numeric code, or fallback.
  it("checks ABI contract and constructs avalanche scenes by slug or code", () => {
    assert.equal(ENGINE, "avalanche");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("avalanche_abi_version"));
    assert.ok(EXPORTS.includes("avalanche_new_warmed"));
    assert.ok(EXPORTS.includes("avalanche_set_params"));
    assert.ok(EXPORTS.includes("avalanche_fingerprint"));

    const api = avalancheFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "avalanche");
    assert.equal(api.bridge.abiVersion, 1);

    assert.equal(api.scene("wet").handle, 51);
    assert.equal(api.scene("rock").handle, 53);
    assert.equal(api.scene(2).handle, 52);
    assert.equal(api.scene("unknown-slug").handle, 50);
    assert.equal(api.scene("dry", 3.0, 2.0).handle, 80);
    assert.equal(api.warmed("dry", 2.6, 0.155, 2000, true, 11.5).handle, 110);
    assert.equal(api.warmed("rock", 3.4, 0.48, 340, false, 14.0).handle, 103);
    assert.equal(api.warmed(2, 2.9, 0.15, 2050, true, 15.5).handle, 112);
    assert.equal(api.warmed("unknown-slug", 2.6, 0.155, 2000, false, 11.5).handle, 100);
  });

  // Rejects mismatched ABI version with BridgeVersionError before running scene exports.
  it("refuses an unsupported avalanche ABI version", () => {
    assert.throws(() => avalancheFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadAvalanche", () => {
  // Rejects an empty WebAssembly module lacking avalanche_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not an avalanche bridge", async () => {
    await assert.rejects(loadAvalanche(EMPTY_WASM), BridgeVersionError);
  });
});
