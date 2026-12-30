import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeError, BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  houseFromExports,
  loadHouse,
} from "./house.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = { buffer: new ArrayBuffer(2048) };
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.house_abi_version = () => version;
  w.house_new = () => 4;
  w.house_door_count = () => 11;
  return Object.assign(w, overrides);
}

describe("houseFromExports", () => {
  // Validates ABI metadata and House class binding over fake exports.
  it("checks ABI contract and returns a House class bound to exports", () => {
    assert.equal(ENGINE, "house");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("house_abi_version"));

    const api = houseFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "house");
    assert.equal(api.bridge.abiVersion, 1);
    const house = new api.House();
    assert.equal(house.handle, 4);
    assert.equal(house.doorCount(), 11);
    house.free();
  });

  // Surfaces bridge UTF-8 errors as BridgeError when a House call returns a negative status.
  it("propagates negative house statuses as BridgeError", () => {
    const msg = new TextEncoder().encode("no door 99");
    const w = fakeExports(ABI_VERSION, {
      house_set_door: () => -5,
      house_last_error_ptr: () => 128,
      house_last_error_len: () => msg.length,
    });
    new Uint8Array(w.memory.buffer, 128, msg.length).set(msg);

    const { House } = houseFromExports(w);
    assert.throws(
      () => new House().setDoor(99, true),
      (err) => err instanceof BridgeError && err.code === -5 && /no door 99/.test(err.message),
    );
  });

  // Rejects mismatched ABI version with BridgeVersionError before binding House.
  it("refuses an unsupported house ABI version", () => {
    assert.throws(() => houseFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadHouse", () => {
  // Rejects an empty WebAssembly module lacking house_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a house bridge", async () => {
    await assert.rejects(() => loadHouse(EMPTY_WASM), BridgeVersionError);
  });
});
