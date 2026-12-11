import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import { ABI_VERSION, ENGINE, EXPORTS, loadNeurons } from "../js/engines/neurons.js";

const WASM_PATH = new URL("../pkg/simbiguity_neurons_wasm.wasm", import.meta.url);

describe("loadNeurons", () => {
  // Loads the compiled neurons WASM artifact and verifies ABI version and exports.
  it("loads compiled wasm and exposes expected abi version", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadNeurons(bytes);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);
    assert.ok(EXPORTS.includes("neurons_axon_propagate"));
  });

  // Simulates HH membrane spike (> +30 mV) and textbook LIF f-I curve (1.5 nA rheobase, 72.13 Hz at 2 nA).
  it("simulates hh action potential and lif f-I curve via wasm", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadNeurons(bytes);

    const hh = api.simulateHh({ pulse1Ua: 15.0, pulse1StartMs: 2.0, pulse1DurMs: 1.0 });
    assert.ok(hh.metrics.peakMv >= 30.0, `peak ${hh.metrics.peakMv} mV`);
    assert.equal(hh.metrics.spikeCount, 1);

    const fi = api.simulateLifFiCurve({ count: 41 });
    assert.ok(Math.abs(fi.metrics.rheobaseNa - 1.5) < 1e-9);
    assert.ok(Math.abs(fi.metrics.rateAt2NaHz - 72.1348) < 0.05);
  });

  // Measures squid axon speed (~18.8 m/s), myelin speedup (>= 5x), Helmholtz subtraction, and half-centre oscillation.
  it("simulates bare/myelinated axons, helmholtz timing and half-centre oscillator", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadNeurons(bytes);

    const squid = api.propagateAxon({
      myelinated: false,
      diameterUm: 476.0,
      rIOhmCm: 35.4,
      tempC: 18.5,
      durationMs: 6.0,
      dtMs: 0.01,
    });
    assert.ok(
      squid.metrics.velocityMPerS > 15.0 && squid.metrics.velocityMPerS < 22.5,
      `squid velocity ${squid.metrics.velocityMPerS}`,
    );

    const bare10 = api.propagateAxon({
      myelinated: false,
      diameterUm: 10.0,
      rIOhmCm: 100.0,
      tempC: 18.5,
      durationMs: 10.0,
      dtMs: 0.01,
    });
    const myel10 = api.propagateAxon({
      myelinated: true,
      diameterUm: 10.0,
      rIOhmCm: 100.0,
      tempC: 18.5,
      durationMs: 6.0,
      dtMs: 0.01,
    });
    assert.ok(
      myel10.metrics.velocityMPerS >= bare10.metrics.velocityMPerS * 5.0,
      `myelin ${myel10.metrics.velocityMPerS} vs bare ${bare10.metrics.velocityMPerS}`,
    );

    const helm = api.runHelmholtz({
      myelinated: false,
      diameterUm: 476.0,
      rIOhmCm: 35.4,
      tempC: 18.5,
      durationMs: 7.0,
      dtMs: 0.01,
    });
    assert.ok(helm.metrics.farLatencyMs > helm.metrics.nearLatencyMs);
    assert.ok(helm.metrics.velocityMPerS > 15.0 && helm.metrics.velocityMPerS < 22.5);

    const osc = api.simulateOscillator({ inhibitionG: 1.2, driveUa: 10.0, tauSynMs: 1.5, delayMs: 0.5, durationMs: 120.0, dtMs: 0.02 });
    assert.ok(osc.metrics.spikesA >= 5 && osc.metrics.spikesB >= 5);
    assert.ok(osc.metrics.alternations >= 11);
  });

  // Surfaces structured WASM error messages when given invalid parameters.
  it("surfaces error messages on invalid parameters", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadNeurons(bytes);
    assert.throws(() => api.simulateHh({ durationMs: -1 }), /duration_ms/);
    assert.throws(() => api.simulateLifFiCurve({ count: 1 }), /count/);
  });
});
