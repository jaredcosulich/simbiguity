import { EXPERIMENTS } from '../demos/circuit-lab/experiments.js';
import { readProbeValues } from '../demos/circuit-lab/readouts.js';
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import { loadCircuits } from '../js/engines/circuits.js';

let wasmBytes;
async function getCircuit() {
  if (!wasmBytes) {
    wasmBytes = await fs.readFile(new URL('../pkg/simbiguity_circuits_wasm.wasm', import.meta.url));
  }
  const { Circuit } = await loadCircuits(wasmBytes);
  return new Circuit();
}

async function runExp(name, params, simTime = 0.06) {
  const sim = await getCircuit();
  const setupData = EXPERIMENTS[name].setup(sim, params);
  const stepSize = setupData.sampleTime || 1e-4;
  const steps = setupData.isDc
    ? Math.max(1, setupData.warmupSteps || 0)
    : Math.max(setupData.warmupSteps || 0, Math.ceil(simTime / stepSize));

  let lastStep = null;
  for (let i = 0; i < steps; i++) {
    lastStep = sim.step(stepSize);
  }

  const s1 = readProbeValues(setupData.probes[0]);
  const s2 = readProbeValues(setupData.probes[1]);
  const final = setupData.readouts(lastStep, [s1, s2]);
  sim.free();
  return {
    final,
    peak: final["Peak Out (V)"] ?? 0,
    amplitude: final["Current Amp (A)"] ?? 0,
  };
}

describe("EXPERIMENTS", () => {
  // LED powered from 5 V with 160 ohms settles at 20 mA and ~1.8 V forward drop without blowing.
  it("led_current_at_160_ohms", async () => {
    const res = await runExp("led", { r: 160 });
    assert.equal(res.final["Blown"], false);
    assert.ok(Math.abs(res.final["Current (A)"] - 0.020) <= 0.0001, `expected ~0.020 A, got ${res.final["Current (A)"]}`);
    assert.ok(Math.abs(res.final["Vf (V)"] - 1.800) <= 0.005, `expected ~1.800 V, got ${res.final["Vf (V)"]}`);
  });

  // LED powered from 5 V with 47 ohms exceeds its rated current and blows with an engine issue message.
  it("LED R=47", async () => {
    const res = await runExp("led", { r: 47 });
    assert.equal(res.final["Blown"], true);
    assert.ok(res.final["Issue"].length > 0);
  });

  // The half-wave rectifier output peak is the 10 V sine minus one diode drop, read from the running transient.
  it("rectifier_output_peak", async () => {
    const res = await runExp("rectifier", {});
    assert.ok(Math.abs(res.peak - 9.29) <= 0.02, `expected ~9.29 V, got ${res.peak}`);
  });

  // Series RLC at resonance 1591.5 Hz reaches 0.100 A current amplitude in steady state.
  it("rlc_current_amplitude_at_resonance", async () => {
    const res = await runExp("rlc", { freq: 1591.5 });
    assert.ok(Math.abs(res.amplitude - 0.100) <= 0.002, `expected ~0.100 A, got ${res.amplitude}`);
  });

  // RC low-pass filter at its 159.15 Hz corner frequency attenuates to 0.707 V with 45 deg phase lag.
  it("rc_lowpass_amplitude_and_lag_at_corner", async () => {
    const res = await runExp("rc", { freq: 159.15 });
    assert.ok(Math.abs(res.final["Output Amp (V)"] - 0.707) <= 0.01, `expected ~0.707 V, got ${res.final["Output Amp (V)"]}`);
    assert.ok(Math.abs(res.final["Phase Lag"] - 45) <= 2, `expected ~45 deg, got ${res.final["Phase Lag"]}`);
  });

  // 1000-rung 1 ohm resistor ladder driven by 1 V draws 1/phi = 0.618034 A from the source.
  it("ladder_source_current_is_one_over_phi", async () => {
    const res = await runExp("ladder", {});
    assert.ok(Math.abs(res.final["Source Current (A)"] - 0.618034) <= 1e-6, `expected ~0.618034 A, got ${res.final["Source Current (A)"]}`);
  });
});

describe("Reproduction Tests", () => {
  // Sweeping series RLC drive frequency around resonance peaks within 2 percent of 1591.5 Hz.
  it("rlc_sweep_peaks_at_1591_hz", async () => {
    let peakFreq = 0;
    let peakAmp = -1;
    for (let f of [1500, 1550, 1591.5, 1600, 1650]) {
      const res = await runExp("rlc", { freq: f }, 0.02);
      if (res.amplitude > peakAmp) {
        peakAmp = res.amplitude;
        peakFreq = f;
      }
    }
    const percentDiff = Math.abs(peakFreq - 1591.5) / 1591.5;
    assert.ok(percentDiff <= 0.02, `Expected peak near 1591.5 Hz, got ${peakFreq}`);
  });
});
