import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  colourFromExports,
  loadColour,
} from "./colour.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const payload = new TextEncoder().encode(JSON.stringify({ kelvin: 2200, pair: ["#3a6b35", "#406932"] }));
  new Uint8Array(memory.buffer).set(payload, 64);
  const w = { memory };
  for (const name of EXPORTS) w[name] = () => 0;
  w.colour_abi_version = () => version;
  w.colour_text_ptr = () => 64;
  w.colour_metamerism = () => payload.length;
  return Object.assign(w, overrides);
}

describe("colourFromExports", () => {
  // Validates ABI metadata and Colour wrapper JSON decoding over fake exports.
  it("checks ABI contract and wraps exports in Colour", () => {
    assert.equal(ENGINE, "colour");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("colour_abi_version"));

    const api = colourFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "colour");
    assert.equal(api.bridge.abiVersion, 1);
    assert.deepEqual(api.scenes.metamerism(2200), { kelvin: 2200, pair: ["#3a6b35", "#406932"] });
  });

  // Rejects mismatched ABI version with BridgeVersionError before wrapping Colour.
  it("refuses an unsupported colour ABI version", () => {
    assert.throws(() => colourFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadColour", () => {
  // Rejects an empty WebAssembly module lacking colour_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a colour bridge", async () => {
    await assert.rejects(() => loadColour(EMPTY_WASM), BridgeVersionError);
  });
});
