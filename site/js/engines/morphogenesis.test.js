import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  PRESET_CODES,
  decodeReadouts,
  loadMorphogenesis,
  morphogenesisFromExports,
  presetCodeFor,
} from "./morphogenesis.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(4096) } };
  for (const name of EXPORTS) w[name] = () => 1;
  w.morphogenesis_abi_version = () => version;
  w.morphogenesis_width = () => 0;
  w.morphogenesis_height = () => 0;
  w.morphogenesis_tail_width = () => 0;
  w.morphogenesis_tail_height = () => 0;
  w.morphogenesis_dispersion_len = () => 0;
  w.morphogenesis_readouts_len = () => 0;
  w.morphogenesis_last_error_len = () => 0;
  return Object.assign(w, overrides);
}

describe("presetCodeFor", () => {
  // Resolves every named morphogenesis preset and valid numeric code.
  it("resolves named presets and integer codes", () => {
    assert.equal(presetCodeFor("leopard"), PRESET_CODES.leopard);
    assert.equal(presetCodeFor("tail"), 1);
    assert.equal(presetCodeFor("gierer-meinhardt"), 8);
    assert.equal(presetCodeFor(4), 4);
  });

  // Throws a descriptive error for unknown preset names or out-of-range numbers.
  it("rejects unknown preset names and out-of-range codes", () => {
    assert.throws(() => presetCodeFor("dragon"), /unknown morphogenesis preset/);
    assert.throws(() => presetCodeFor(99), /unknown morphogenesis preset/);
    assert.throws(() => presetCodeFor(-1), /unknown morphogenesis preset/);
  });
});

describe("decodeReadouts", () => {
  // Maps all 20 Float64Array slots into named simulation readout fields.
  it("decodes a full 20-element readout buffer", () => {
    const buf = new Float64Array([
      19.0, 1.0, 20.0, 8.57, 12.91, 12.52, 0.09, 0.25, 0.99, 1.4, 0.2, 1.6, 1.05, 0.2, 0.9, 0.48,
      0.14, 1.39, 0.1, 0.9,
    ]);
    const r = decodeReadouts(buf);
    assert.equal(r.elapsed, 19.0);
    assert.equal(r.turingUnstable, true);
    assert.equal(r.diffusionRatio, 20.0);
    assert.equal(r.criticalDiffusionRatio, 8.57);
    assert.equal(r.fastestWavelength, 12.91);
    assert.equal(r.measuredWavelength, 12.52);
    assert.equal(r.bodyAnisotropy, 0.09);
    assert.equal(r.tailTipAnisotropy, 0.99);
    assert.equal(r.scale, 1.05);
    assert.equal(r.paramA, 0.1);
    assert.equal(r.paramB, 0.9);
  });

  // Uses safe defaults when handed a short or empty buffer.
  it("falls back to zeroes and scale one on an empty buffer", () => {
    const r = decodeReadouts(new Float64Array(0));
    assert.equal(r.turingUnstable, false);
    assert.equal(r.scale, 1);
    assert.equal(r.contrast, 0);
  });
});

describe("morphogenesisFromExports", () => {
  // Accepts matching ABI exports, forwards calls, and surfaces bridge errors on zero return.
  it("validates ABI contract, forwards scene commands, and throws on zero status", () => {
    assert.equal(ENGINE, "morphogenesis");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("morphogenesis_abi_version"));

    let lastNewArgs = null;
    const api = morphogenesisFromExports(
      fakeExports(ABI_VERSION, {
        morphogenesis_new: (...args) => {
          lastNewArgs = args;
          return 1;
        },
        morphogenesis_step: () => 0,
      }),
    );
    const snap = api.createScene({ preset: "tail", seed: 7, diffusionRatio: 18 });
    assert.deepEqual(lastNewArgs, [1, 7, 18, 0, 0, 0]);
    assert.equal(snap.width, 0);
    assert.throws(() => api.step(5, 0.05), /morphogenesis bridge error/);
  });

  // Refuses mismatched ABI versions with BridgeVersionError.
  it("refuses an unsupported ABI version", () => {
    assert.throws(
      () => morphogenesisFromExports(fakeExports(ABI_VERSION + 1)),
      BridgeVersionError,
    );
  });
});

describe("loadMorphogenesis", () => {
  // Refuses a WebAssembly module that lacks morphogenesis_abi_version.
  it("refuses a wasm binary that is not a morphogenesis bridge", async () => {
    await assert.rejects(loadMorphogenesis(EMPTY_WASM), BridgeVersionError);
  });
});
