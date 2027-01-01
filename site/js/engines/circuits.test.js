import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  IssueKind,
  SimbiguityError,
  circuitsFromExports,
  loadCircuits,
} from "./circuits.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.circuits_abi_version = () => version;
  w.circuits_new = () => 42;
  return Object.assign(w, overrides);
}

describe("circuitsFromExports", () => {
  // Validates ABI metadata, companion re-exports, and Circuit handle binding over fake exports.
  it("checks ABI contract and binds Circuit to circuits exports", () => {
    assert.equal(ENGINE, "circuits");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("circuits_abi_version"));
    assert.equal(typeof IssueKind, "object");
    assert.equal(typeof SimbiguityError, "function");

    const api = circuitsFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "circuits");
    assert.equal(api.bridge.abiVersion, 1);
    const circuit = new api.Circuit();
    assert.equal(circuit.handle, 42);
    circuit.free();
  });

  // Rejects mismatched ABI version with BridgeVersionError before binding Circuit.
  it("refuses an unsupported circuits ABI version", () => {
    assert.throws(() => circuitsFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadCircuits", () => {
  // Rejects an empty WebAssembly module lacking circuits_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a circuits bridge", async () => {
    await assert.rejects(() => loadCircuits(EMPTY_WASM), BridgeVersionError);
  });
});
