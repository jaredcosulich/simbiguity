import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeError, BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  loadWalk,
  walkFromExports,
} from "./walk.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = { buffer: new ArrayBuffer(2048) };
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.walk_abi_version = () => version;
  w.walk_new = () => 2;
  w.walk_advance = () => 3;
  return Object.assign(w, overrides);
}

describe("walkFromExports", () => {
  // Validates ABI metadata and Walk class binding over fake exports.
  it("checks ABI contract and returns a Walk class bound to exports", () => {
    assert.equal(ENGINE, "walk");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("walk_abi_version"));

    const api = walkFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "walk");
    assert.equal(api.bridge.abiVersion, 1);
    const walk = new api.Walk();
    assert.equal(walk.handle, 2);
    assert.equal(walk.advance(1 / 20), 3);
    walk.free();
  });

  // Surfaces bridge UTF-8 errors as BridgeError when a Walk call returns a negative status.
  it("propagates negative walk statuses as BridgeError", () => {
    const msg = new TextEncoder().encode("oops!");
    const w = fakeExports(ABI_VERSION, {
      walk_new: () => -2,
      walk_last_error_ptr: () => 32,
      walk_last_error_len: () => msg.length,
    });
    new Uint8Array(w.memory.buffer, 32, msg.length).set(msg);

    const { Walk } = walkFromExports(w);
    assert.throws(
      () => new Walk(),
      (err) => err instanceof BridgeError && err.code === -2 && /oops!/.test(err.message),
    );
  });

  // Rejects mismatched ABI version with BridgeVersionError before binding Walk.
  it("refuses an unsupported walk ABI version", () => {
    assert.throws(() => walkFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadWalk", () => {
  // Rejects an empty WebAssembly module lacking walk_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a walk bridge", async () => {
    await assert.rejects(() => loadWalk(EMPTY_WASM), BridgeVersionError);
  });
});
