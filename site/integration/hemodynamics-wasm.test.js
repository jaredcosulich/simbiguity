import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import { ABI_VERSION, ENGINE, EXPORTS, loadHemodynamics } from "../js/engines/hemodynamics.js";

const WASM_PATH = new URL("../pkg/simbiguity_hemodynamics_wasm.wasm", import.meta.url);

describe("loadHemodynamics", () => {
  // Loads the compiled WASM artifact and validates ABI version and export surface.
  it("loads compiled wasm and exposes expected abi version", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadHemodynamics(bytes);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);
    assert.ok(EXPORTS.includes("hemodynamics_balloon_simulate"));
  });

  // Evaluates the canonical HRF peak near 5 s and undershoot near 15.5 s through WASM.
  it("evaluates canonical hrf peak and undershoot via wasm", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadHemodynamics(bytes);
    assert.equal(api.hrfEval(0.0, false), 0.0);
    assert.ok(api.hrfEval(5.0, false) > 0.15);
    assert.ok(api.hrfEval(15.5, false) < -0.01);
  });

  // Convolves events, simulates Balloon-Windkessel, and confirms stiff artery doubles pulse pressure.
  it("runs convolution balloon and windkessel through wasm bridge", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadHemodynamics(bytes);

    const hrf = api.convolveEvents([{ onset: 4.0, amplitude: 1.0 }], 0.1, 30.0, false);
    assert.equal(hrf.length, 301);

    const drive = new Array(200).fill(0.0);
    for (let i = 20; i < 120; i++) drive[i] = 0.205;
    const balloon = api.simulateBalloon(drive, 0.1, 50.0, 3.0);
    assert.equal(balloon.flow.length, 200);
    assert.ok(Math.max(...balloon.bold) > 0.01);
    assert.ok(Math.max(...balloon.deltaVolMl) > 2.0);

    const compliant = api.simulateWindkessel({ resistance: 1.05, compliance: 1.5, impedance: 0.05 });
    const stiff = api.simulateWindkessel({ resistance: 1.05, compliance: 0.68, impedance: 0.08 });
    assert.ok(stiff.metrics.pulsePressure > compliant.metrics.pulsePressure * 1.7);
    assert.ok(Math.abs(stiff.metrics.mean - compliant.metrics.mean) < 5.0);
  });

  // Rejects invalid parameters with a bridged error message from WASM.
  it("surfaces wasm error messages on invalid parameters", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadHemodynamics(bytes);
    assert.throws(() => api.convolveBlock(0, 5, 1, -0.1, 20), /time step/);
    assert.throws(() => api.simulateWindkessel({ compliance: 0 }), /compliance/);
  });
});
