// Unit tests for site/js/engines/life.js: bridge verification, scene slug/code
// resolution, seed forwarding, and loader rejection on invalid WASM.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { BridgeVersionError } from "./bridge.js";
import { ABI_VERSION, ENGINE, EXPORTS, lifeFromExports, loadLife } from "./life.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

describe("lifeFromExports and loadLife", () => {
  // Resolves scene slugs, numeric codes, unknown fallback to garden, and forwards seed to life_new.
  it("constructs scenes by slug or code and exposes bridge and constants", () => {
    const calls = [];
    const w = { memory: { buffer: new ArrayBuffer(1024) } };
    for (const name of EXPORTS) w[name] = () => 0;
    w.life_abi_version = () => ABI_VERSION;
    w.life_new = (code, seed) => {
      calls.push([code, seed]);
      return calls.length;
    };

    const api = lifeFromExports(w);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);
    assert.equal(typeof api.SCENES.garden, "number");
    assert.equal(typeof api.CROSS_MODES.monohybrid, "number");
    assert.equal(typeof api.SPATIAL_PRESETS_CODE.invasion, "number");
    assert.equal(typeof api.SPATIAL_TOOLS.rabbits, "number");

    assert.equal(api.scene("mendel", { seed: 7 }).handle, 1);
    assert.equal(api.scene(4).handle, 2);
    assert.equal(api.scene("unknown").handle, 3);
    assert.deepEqual(calls, [
      [api.SCENES.mendel, 7],
      [4, 42],
      [api.SCENES.garden, 42],
    ]);
  });

  // Verifies loadLife rejects non-bridge WASM bytes with BridgeVersionError.
  it("rejects non-bridge wasm bytes via loadLife", async () => {
    await assert.rejects(() => loadLife(EMPTY_WASM), BridgeVersionError);
  });
});
