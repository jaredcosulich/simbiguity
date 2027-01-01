import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  loadEvolution,
  evolutionFromExports,
} from "./evolution.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(1024) } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.evolution_abi_version = () => version;
  w.evolution_new = (presetCode) => presetCode + 10;
  w.evolution_fingerprint = () => 12345n;
  return Object.assign(w, overrides);
}

describe("evolutionFromExports", () => {
  // Validates ABI metadata and scene handle construction over fake bridge exports.
  it("checks ABI contract and constructs an evolution scene handle", () => {
    assert.equal(ENGINE, "evolution");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("evolution_abi_version"));
    assert.ok(EXPORTS.includes("evolution_fingerprint"));

    const api = evolutionFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "evolution");
    assert.equal(api.bridge.abiVersion, 1);

    const sim = api.scene("industrial-1895");
    assert.equal(sim.handle, 11);
    assert.equal(sim.fingerprint(), 12345n);
    sim.free();
  });

  // Rejects mismatched ABI version with BridgeVersionError before running exports.
  it("refuses an unsupported evolution ABI version", () => {
    assert.throws(() => evolutionFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });

  // Exposes stepClineWidth and stepClineFrequency helpers on the engine API and export list.
  it("exposes stepClineWidth and stepClineFrequency on evolutionApi", () => {
    assert.ok(EXPORTS.includes("evolution_step_cline_width"));
    assert.ok(EXPORTS.includes("evolution_step_cline_frequency"));

    const api = evolutionFromExports(
      fakeExports(ABI_VERSION, {
        evolution_step_cline_width: (m, s) => Math.sqrt((3 * m) / s),
        evolution_step_cline_frequency: (m, s, x) => (x === 0 ? 0.5 : m * 100 + s * 10 + x),
      }),
    );

    const width = api.stepClineWidth(0.32, 0.005);
    assert.ok(Math.abs(width - Math.sqrt(192)) < 1e-12);
    assert.equal(api.stepClineFrequency(0.32, 0.005, 0), 0.5);
    assert.ok(Math.abs(api.stepClineFrequency(0.32, 0.005, 0.5) - 32.55) < 1e-12);
  });
});

describe("loadEvolution", () => {
  // Rejects an empty WebAssembly module lacking evolution_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a evolution bridge", async () => {
    await assert.rejects(loadEvolution(EMPTY_WASM), BridgeVersionError);
  });
});
