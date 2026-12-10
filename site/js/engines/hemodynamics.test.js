import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  hemodynamicsFromExports,
} from "./hemodynamics.js";
import { BridgeVersionError } from "./bridge.js";

function fakeHemodynamicsExports(version = ABI_VERSION, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const exports = { memory };
  for (const name of EXPORTS) exports[name] = () => 0;
  exports.hemodynamics_abi_version = () => version;
  return Object.assign(exports, overrides);
}

describe("hemodynamicsFromExports", () => {
  // Refuses an incompatible ABI version with BridgeVersionError.
  it("refuses unsupported abi version", () => {
    assert.throws(
      () => hemodynamicsFromExports(fakeHemodynamicsExports(99)),
      (err) => err instanceof BridgeVersionError,
    );
  });

  // Exposes engine identity, ABI version, and forwards hrfEval arguments to WASM exports.
  it("exposes bridge metadata and forwards hrfEval", () => {
    let seen = null;
    const api = hemodynamicsFromExports(
      fakeHemodynamicsExports(ABI_VERSION, {
        hemodynamics_hrf_eval: (t, gv) => {
          seen = [t, gv];
          return 0.21;
        },
      }),
    );
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);
    assert.ok(EXPORTS.includes("hemodynamics_balloon_simulate"));
    assert.equal(api.hrfEval(5.0, true), 0.21);
    assert.deepEqual(seen, [5.0, 1]);
  });

  // Surfaces UTF-8 error text from WASM linear memory when a call returns error status.
  it("surfaces wasm error message when bridge call fails", () => {
    const msg = new TextEncoder().encode("compliance must be positive");
    const w = fakeHemodynamicsExports(ABI_VERSION, {
      hemodynamics_windkessel_simulate: () => -1,
      hemodynamics_last_error_ptr: () => 16,
      hemodynamics_last_error_len: () => msg.length,
    });
    new Uint8Array(w.memory.buffer, 16, msg.length).set(msg);
    const api = hemodynamicsFromExports(w);
    assert.throws(() => api.simulateWindkessel({ compliance: 0 }), /compliance must be positive/);
  });
});
