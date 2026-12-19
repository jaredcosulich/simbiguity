// Unit tests for site/js/engines/moisture.js: bridge verification, scene slug
// and numeric code resolution, and loader rejection on invalid WASM.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { BridgeVersionError } from "./bridge.js";
import { ABI_VERSION, ENGINE, EXPORTS, loadMoisture, moistureFromExports } from "./moisture.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

describe("moistureFromExports and loadMoisture", () => {
  // Resolves scene slugs, numeric codes, and unknown fallback to paper while exposing bridge and constants.
  it("constructs scenes by slug or code and exposes bridge and constants", () => {
    const calls = [];
    const w = { memory: { buffer: new ArrayBuffer(1024) } };
    for (const name of EXPORTS) w[name] = () => 0;
    w.moisture_abi_version = () => ABI_VERSION;
    w.moisture_new = (code) => {
      calls.push(code);
      return calls.length;
    };

    const api = moistureFromExports(w);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);
    assert.equal(typeof api.SCENES.cloth, "number");
    assert.equal(typeof api.LIQUIDS.water, "number");

    assert.equal(api.scene("cloth").handle, 1);
    assert.equal(api.scene(2).handle, 2);
    assert.equal(api.scene("unknown").handle, 3);
    assert.deepEqual(calls, [api.SCENES.cloth, 2, api.SCENES.paper]);
  });

  // Verifies loadMoisture rejects non-bridge WASM bytes with BridgeVersionError.
  it("rejects non-bridge wasm bytes via loadMoisture", async () => {
    await assert.rejects(() => loadMoisture(EMPTY_WASM), BridgeVersionError);
  });
});
