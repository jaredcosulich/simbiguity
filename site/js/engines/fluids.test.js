import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  fluidsFromExports,
  loadFluids,
} from "./fluids.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const calls = [];
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.fluids_abi_version = () => version;
  w.fluids_room_new = (kind) => { calls.push(["room", kind]); return 2; };
  w.fluids_tank_new = () => { calls.push(["tank"]); return 1; };
  return { w: Object.assign(w, overrides), calls };
}

describe("fluidsFromExports", () => {
  // Validates ABI metadata and Fluids wrapper construction over fake exports.
  it("checks ABI contract and wraps exports in Fluids", () => {
    assert.equal(ENGINE, "fluids");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("fluids_abi_version"));

    const { w, calls } = fakeExports(ABI_VERSION);
    const api = fluidsFromExports(w);
    assert.equal(api.bridge.engine, "fluids");
    assert.equal(api.bridge.abiVersion, 1);
    api.fluids.room("kettle");
    api.fluids.tank();
    assert.deepEqual(calls, [["room", 2], ["tank"]]);
  });

  // Rejects mismatched ABI version with BridgeVersionError before wrapping Fluids.
  it("refuses an unsupported fluids ABI version", () => {
    assert.throws(() => fluidsFromExports(fakeExports(ABI_VERSION + 1).w), BridgeVersionError);
  });
});

describe("loadFluids", () => {
  // Rejects an empty WebAssembly module lacking fluids_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a fluids bridge", async () => {
    await assert.rejects(() => loadFluids(EMPTY_WASM), BridgeVersionError);
  });
});
