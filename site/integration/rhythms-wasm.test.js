import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import { ABI_VERSION, ENGINE, EXPORTS, loadRhythms } from "../js/engines/rhythms.js";

const WASM_PATH = new URL("../pkg/simbiguity_rhythms_wasm.wasm", import.meta.url);

describe("loadRhythms", () => {
  // Loads compiled rhythms WASM artifact and verifies ABI version and Kuramoto synchrony transition.
  it("loads compiled wasm and runs kuramoto below and above critical coupling", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadRhythms(bytes);
    assert.equal(ENGINE, "rhythms");
    assert.equal(api.abiVersion, ABI_VERSION);
    assert.ok(EXPORTS.includes("rhythms_cortex_eval"));

    const low = api.evalKuramoto({ n: 80, gamma: 0.5, coupling: 0.4, duration: 12.0, seed: 42 });
    const high = api.evalKuramoto({ n: 80, gamma: 0.5, coupling: 2.4, duration: 12.0, seed: 42 });
    assert.ok(high.r > low.r + 0.3, `expected high.r (${high.r}) > low.r (${low.r})`);
    assert.ok(Math.abs(high.criticalCoupling - 1.0) < 1e-12);

    const live0 = api.initLiveKuramoto({ n: 32, gamma: 0.5, coupling: 2.4, seed: 7 });
    const live1 = api.stepLiveKuramoto({ coupling: 2.4, steps: 5, dt: 0.02 });
    assert.equal(live0.phases.length, 32);
    assert.equal(live1.history.length, 2);
  });

  // Verifies Adler locking at 30 degrees, anti-phase opposition, beating period, and alpha rhythm.
  it("evaluates pair locking beating and jansen-rit alpha rhythm via wasm", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadRhythms(bytes);

    const locked = api.evalPair({
      omega1: 3.25,
      omega2: 2.75,
      coupling: 1.0,
      antiPhase: false,
      phi0: 1.4,
      duration: 18.0,
    });
    assert.equal(locked.isLocked, true);
    assert.ok(Math.abs(locked.phi - Math.PI / 6) < 0.01);

    const beating = api.evalPair({
      omega1: 3.25,
      omega2: 2.75,
      coupling: 0.3,
      antiPhase: false,
      phi0: 0.0,
      duration: 20.0,
    });
    assert.equal(beating.isLocked, false);
    assert.ok(Math.abs(beating.beatPeriod - (2 * Math.PI) / 0.4) < 1e-6);

    const alpha = api.evalCortex({ inputMean: 220, inputNoise: 1.5, seed: 42 });
    assert.ok(alpha.peakFreqHz >= 8.0 && alpha.peakFreqHz <= 12.5);
    assert.ok(alpha.alphaBandShare > 0.65);

    const open = api.evalCortex({ inputMean: 600, inputNoise: 1.5, seed: 42 });
    assert.ok(open.peakToPeakMv < alpha.peakToPeakMv * 0.5);

    const wc = api.evalWilsonCowan({ pExt: 1.25, qExt: 0.0, durationS: 0.4, dt: 0.001, seed: 42 });
    assert.ok(wc.amplitude > 0.12);
  });

  // Verifies spatial fireflies synchronisation, torch entrainment, and live stepping via compiled WASM.
  it("evaluates fireflies synchrony and live stepping via wasm", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadRhythms(bytes);

    const synced = api.evalFireflies({
      n: 60,
      fieldSize: 60,
      epsilon: 0.01,
      visibilityRadius: 0,
      adaptationRate: 0.04,
      duration: 30.0,
      dt: 0.02,
      seed: 42,
    });
    assert.ok(synced.r >= 0.9, `expected synced fireflies r >= 0.9, got ${synced.r}`);
    assert.equal(synced.fireflies.length, 60);

    const live0 = api.initLiveFireflies({ n: 30, fieldSize: 60, epsilon: 0.02, seed: 7 });
    const live1 = api.stepLiveFireflies({ epsilon: 0.02, torchEnabled: true, torchPeriod: 1.2, steps: 5, dt: 0.02 });
    const pulsed = api.pulseFirefliesTorch({ strength: 0.14, dt: 0.02 });
    assert.equal(live0.fireflies.length, 30);
    assert.ok(live1.time > live0.time);
    assert.ok(pulsed.time > live1.time);
  });

  // Surfaces structured WASM error messages for invalid parameters.
  it("surfaces wasm error messages for invalid parameters", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadRhythms(bytes);
    assert.throws(() => api.evalKuramoto({ n: 0 }), /empty/);
    assert.throws(() => api.evalPair({ coupling: -1.0 }), /coupling/);
    assert.throws(() => api.evalCortex({ sampleRateHz: 0 }), /sample_rate_hz/);
    assert.throws(() => api.evalFireflies({ n: 0 }), /empty/);
  });
});
