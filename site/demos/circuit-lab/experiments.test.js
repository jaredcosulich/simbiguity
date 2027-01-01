import { buildLayout, EXPERIMENTS, LONG_CABLE_LOADS, resolveLongCableLoad } from './experiments.js';
import {
  buildLongCableCircuit,
  buildLongCableLayout,
  measureLongCableReadouts,
  windowMeanSamples,
} from './long-cable.js';
import { bouncePlateaus } from './scope.js';
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

function createMockSim() {
  let nextNode = 0;
  const calls = [];
  const probes = [];
  return {
    calls,
    probes,
    node() {
      return nextNode++;
    },
    battery(a, b, emf) {
      calls.push({ op: "battery", a, b, emf });
    },
    resistor(a, b, r) {
      calls.push({ op: "resistor", a, b, r });
    },
    inductor(a, b, h) {
      calls.push({ op: "inductor", a, b, h });
    },
    capacitor(a, b, f) {
      calls.push({ op: "capacitor", a, b, f });
    },
    wire(a, b) {
      calls.push({ op: "wire", a, b });
    },
    setIntegrator(mode) {
      calls.push({ op: "setIntegrator", mode });
    },
    addProbe(isPart, target, cap) {
      const probe = { isPart, target, cap, read: () => new Float64Array(0) };
      probes.push(probe);
      return probe;
    },
  };
}

describe("buildLayout", () => {
  // Verified test behavior
  it("returns correct Uint32Array for empty parts and wires", () => {
    const buf = buildLayout(3, [], []);
    assert.equal(buf[0], 3);
    assert.equal(buf[1], 0);
  });
});

describe("long_cable experiment", () => {
  // Confirms the Long cable experiment is registered in EXPERIMENTS with all four selectable loads.
  it("lists long_cable in EXPERIMENTS with four load presets", () => {
    assert.ok(EXPERIMENTS.long_cable, "EXPERIMENTS.long_cable must be defined");
    assert.equal(EXPERIMENTS.long_cable.label, "Long cable");
    const loadControl = EXPERIMENTS.long_cable.controls.find((c) => c.key === "load");
    assert.ok(loadControl, "long_cable must expose a load selector control");
    const values = loadControl.options.map((o) => o.value);
    assert.deepEqual(values, ["matched", "mismatched", "open", "short"]);
  });

  // Verifies resolveLongCableLoad maps preset IDs, numeric aliases, and unknown inputs safely.
  it("resolves load preset names and numeric resistance aliases", () => {
    assert.equal(resolveLongCableLoad("matched"), LONG_CABLE_LOADS.matched);
    assert.equal(resolveLongCableLoad(50), LONG_CABLE_LOADS.matched);
    assert.equal(resolveLongCableLoad("mismatched"), LONG_CABLE_LOADS.mismatched);
    assert.equal(resolveLongCableLoad(150), LONG_CABLE_LOADS.mismatched);
    assert.equal(resolveLongCableLoad("150"), LONG_CABLE_LOADS.mismatched);
    assert.equal(resolveLongCableLoad("open"), LONG_CABLE_LOADS.open);
    assert.equal(resolveLongCableLoad("short"), LONG_CABLE_LOADS.short);
    assert.equal(resolveLongCableLoad(0), LONG_CABLE_LOADS.short);
    assert.equal(resolveLongCableLoad("unknown"), LONG_CABLE_LOADS.mismatched);
  });

  // Verifies long_cable builds a 200-section ladder and attaches its two scope probes to source and load ends on a 10 us sweep.
  it("attaches two scope probes to source and load ends of 200-section line on 10 us sweep", () => {
    const sim = createMockSim();
    const setupData = EXPERIMENTS.long_cable.setup(sim, { load: "mismatched" });

    const inductors = sim.calls.filter((c) => c.op === "inductor");
    const capacitors = sim.calls.filter((c) => c.op === "capacitor");
    const resistors = sim.calls.filter((c) => c.op === "resistor");
    assert.equal(inductors.length, 200);
    assert.equal(capacitors.length, 200);
    assert.equal(resistors.length, 2);
    assert.equal(resistors[0].r, 25);
    assert.equal(resistors[1].r, 150);

    // Integrator must be set to Trapezoidal (1) after all components are added.
    const lastOp = sim.calls[sim.calls.length - 1];
    assert.deepEqual(lastOp, { op: "setIntegrator", mode: 1 });

    // Two voltage probes read source end and load end of the 200-section line.
    assert.equal(setupData.probes.length, 2);
    assert.equal(setupData.probes[0].isPart, false);
    assert.equal(setupData.probes[1].isPart, false);
    assert.equal(setupData.probes[0].target, setupData.probeNodes.source);
    assert.equal(setupData.probes[1].target, setupData.probeNodes.load);
    assert.equal(setupData.probeNodes.source, inductors[0].a);
    assert.equal(setupData.probeNodes.load, inductors[199].b);

    // Sweep covers 10 us with 1 us/div across 10 horizontal divisions.
    assert.ok(Math.abs(setupData.sampleTime * setupData.warmupSteps - 10e-6) < 1e-12);
    assert.equal(setupData.scopeDefaults.timeDiv, 1e-6);
    assert.equal(setupData.scopeDefaults.triggerMode, "none");
  });

  // Checks open and short load terminations omit the load resistor or add a shorting wire respectively.
  it("terminates open load with no load resistor and short load with a wire", () => {
    const openSim = createMockSim();
    buildLongCableCircuit(openSim, 50, Infinity);
    assert.equal(openSim.calls.filter((c) => c.op === "resistor").length, 1);
    assert.equal(openSim.calls.filter((c) => c.op === "wire").length, 0);

    const shortSim = createMockSim();
    const { loadEnd } = buildLongCableCircuit(shortSim, 50, 0);
    assert.equal(shortSim.calls.filter((c) => c.op === "resistor").length, 1);
    const wires = shortSim.calls.filter((c) => c.op === "wire");
    assert.equal(wires.length, 1);
    assert.equal(wires[0].a, loadEnd);
    assert.equal(wires[0].b, 0);
  });

  // Confirms buildLongCableLayout renders a load resistor for finite loads, wire for short, and open tail for open.
  it("builds 5-section board layout matching matched open and short terminations", () => {
    const matchedLayout = buildLongCableLayout(50, 50);
    const openLayout = buildLongCableLayout(50, Infinity);
    const shortLayout = buildLongCableLayout(50, 0);

    assert.equal(matchedLayout.parts.length, openLayout.parts.length + 1);
    assert.equal(shortLayout.parts.length, openLayout.parts.length);
    assert.equal(shortLayout.wires.length, openLayout.wires.length + 1);
  });

  // Verifies windowMeanSamples averages a bounded slice and returns zero for empty or invalid windows.
  it("computes clamped arithmetic mean for sample windows", () => {
    assert.equal(windowMeanSamples([], 0, 5), 0);
    assert.equal(windowMeanSamples([1, 2, 3, 4], 3, 3), 0);
    assert.equal(windowMeanSamples([1, 2, 3, 4], 1, 3), 2.5);
    assert.equal(windowMeanSamples([10, 20], -5, 10), 15);
  });

  // Verifies measureLongCableReadouts extracts plateau averages from probe samples and falls back cleanly.
  it("measures plateau means from load samples and falls back to theory when empty", () => {
    const preset = LONG_CABLE_LOADS.mismatched;
    const theory = bouncePlateaus(1.0, preset.rSource, preset.rLoad, 50, 4);
    const fallback = measureLongCableReadouts(new Float64Array(0), 10, preset, 50, theory);
    assert.equal(fallback["Load 1st (V)"], theory.load[0]);
    assert.equal(fallback["Load 2nd (V)"], theory.load[1]);
    assert.equal(fallback["Load 3rd (V)"], theory.load[2]);

    const samples = new Float64Array(70);
    samples.fill(0.99, 15, 25);
    samples.fill(0.83, 35, 45);
    samples.fill(0.86, 55, 65);
    const measured = measureLongCableReadouts(samples, 10, preset, 50, theory);
    assert.ok(Math.abs(measured["Load 1st (V)"] - 0.99) < 1e-12);
    assert.ok(Math.abs(measured["Load 2nd (V)"] - 0.83) < 1e-12);
    assert.ok(Math.abs(measured["Load 3rd (V)"] - 0.86) < 1e-12);
  });
});
