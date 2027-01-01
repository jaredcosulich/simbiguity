import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  Pick,
  READOUT_COUNT,
  circuitsViewFromExports,
  loadCircuitsView,
  readoutsFromArray,
} from "./circuits-view.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = { buffer: new ArrayBuffer(1024) };
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.circuits_view_abi_version = () => version;
  w.circuits_view_new = () => 11;
  return Object.assign(w, overrides);
}

describe("circuitsViewFromExports", () => {
  // Validates ABI metadata, Pick and readout re-exports, and Circuit3D binding over fake exports.
  it("checks ABI contract and exposes Circuit3D with companion exports", () => {
    assert.equal(ENGINE, "circuits_view");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("circuits_view_abi_version"));
    assert.equal(typeof Pick, "object");
    assert.equal(typeof READOUT_COUNT, "number");
    assert.equal(typeof readoutsFromArray, "function");

    const api = circuitsViewFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "circuits_view");
    assert.equal(api.bridge.abiVersion, 1);
    const view = new api.Circuit3D();
    assert.equal(view.handle, 11);
    view.free();
  });

  // Surfaces bridge UTF-8 errors when a Circuit3D call returns a negative status.
  it("surfaces circuits_view last-error message on failing calls", () => {
    const message = new TextEncoder().encode("missing circuit");
    const w = fakeExports(ABI_VERSION, {
      circuits_view_mesh_count: () => -2,
      circuits_view_last_error_ptr: () => 32,
      circuits_view_last_error_len: () => message.length,
    });
    new Uint8Array(w.memory.buffer, 32, message.length).set(message);
    const { Circuit3D } = circuitsViewFromExports(w);
    assert.throws(() => new Circuit3D().meshes(), /missing circuit/);
  });

  // Rejects mismatched ABI version with BridgeVersionError before binding Circuit3D.
  it("refuses an unsupported circuits_view ABI version", () => {
    assert.throws(() => circuitsViewFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadCircuitsView", () => {
  // Rejects an empty WebAssembly module lacking circuits_view_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a circuits_view bridge", async () => {
    await assert.rejects(() => loadCircuitsView(EMPTY_WASM), BridgeVersionError);
  });
});
