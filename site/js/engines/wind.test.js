// Unit tests for site/js/engines/wind.js: bridge verification, scene slug and
// numeric code resolution, and loader rejection on invalid WASM.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { BridgeVersionError } from "./bridge.js";
import { ABI_VERSION, ENGINE, EXPORTS, loadWind, windFromExports } from "./wind.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

describe("windFromExports and loadWind", () => {
  // Resolves scene slugs, numeric codes, and unknown fallback to ridge while exposing bridge and SCENES.
  it("constructs scenes by slug or code and exposes bridge and SCENES", () => {
    const calls = [];
    const w = { memory: { buffer: new ArrayBuffer(1024) } };
    for (const name of EXPORTS) w[name] = () => 0;
    w.wind_abi_version = () => ABI_VERSION;
    w.wind_new = (code) => {
      calls.push(code);
      return calls.length;
    };

    const api = windFromExports(w);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);
    assert.equal(typeof api.SCENES.ridge, "number");

    assert.equal(api.scene("forest").handle, 1);
    assert.equal(api.scene(0).handle, 2);
    assert.equal(api.scene("unknown").handle, 3);
    assert.deepEqual(calls, [api.SCENES.forest, 0, api.SCENES.ridge]);
  });

  // Verifies loadWind rejects non-bridge WASM bytes with BridgeVersionError.
  it("rejects non-bridge wasm bytes via loadWind", async () => {
    await assert.rejects(() => loadWind(EMPTY_WASM), BridgeVersionError);
  });
});
