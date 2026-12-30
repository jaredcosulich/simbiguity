import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  flocksFromExports,
  loadFlocks,
} from "./flocks.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const calls = [];
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.flocks_abi_version = () => version;
  w.flocks_new = (code, count, seed) => { calls.push(["new", code, count, seed]); return 5; };
  w.flocks_order_parameter = () => 0.91;
  w.flocks_free = (h) => { calls.push(["free", h]); return 0; };
  return { w: Object.assign(w, overrides), calls };
}

describe("flocksFromExports", () => {
  // Validates ABI metadata and scene construction by slug and numeric code over fake exports.
  it("checks ABI contract and constructs flock scenes by slug or code", () => {
    assert.equal(ENGINE, "flocks");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("flocks_abi_version"));

    const { w, calls } = fakeExports(ABI_VERSION);
    const api = flocksFromExports(w);
    assert.equal(api.bridge.engine, "flocks");
    assert.equal(api.bridge.abiVersion, 1);
    assert.equal(api.SCENES.sardines, 1);

    const sim = api.scene("sardines", { count: 120, seed: 7 });
    assert.equal(sim.handle, 5);
    assert.equal(sim.orderParameter(), 0.91);
    sim.free();

    const byCode = api.scene(2);
    byCode.free();

    assert.deepEqual(calls, [
      ["new", 1, 120, 7],
      ["free", 5],
      ["new", 2, 0, 42],
      ["free", 5],
    ]);
  });

  // Rejects mismatched ABI version with BridgeVersionError before constructing scenes.
  it("refuses an unsupported flocks ABI version", () => {
    assert.throws(() => flocksFromExports(fakeExports(ABI_VERSION + 1).w), BridgeVersionError);
  });
});

describe("loadFlocks", () => {
  // Rejects an empty WebAssembly module lacking flocks_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a flocks bridge", async () => {
    await assert.rejects(() => loadFlocks(EMPTY_WASM), BridgeVersionError);
  });
});
