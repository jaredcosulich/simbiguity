import { readProbeValues } from "./readouts.js";
import { bouncePlateaus } from "./scope.js";

const N_SECTIONS = 200;
const L_PER_SECTION = 250e-9;
const C_PER_SECTION = 100e-12;
const Z0 = 50;
const ONE_WAY_DELAY = 1e-6;
const SAMPLE_TIME = 2.5e-9;
const TOTAL_TIME = 10e-6;
const WARMUP_STEPS = Math.round(TOTAL_TIME / SAMPLE_TIME);

export const LONG_CABLE_LOADS = Object.freeze({
  matched: Object.freeze({ id: "matched", label: "Matched (50 Ω)", rSource: 50, rLoad: 50 }),
  mismatched: Object.freeze({ id: "mismatched", label: "150 Ω (R_S = 25 Ω)", rSource: 25, rLoad: 150 }),
  open: Object.freeze({ id: "open", label: "Open (∞)", rSource: 50, rLoad: Infinity }),
  short: Object.freeze({ id: "short", label: "Short (0 Ω)", rSource: 50, rLoad: 0 }),
});

/** Resolves a Long cable load preset name (or numeric resistance alias) to its preset. */
export function resolveLongCableLoad(load) {
  if (load === 150 || load === "150") return LONG_CABLE_LOADS.mismatched;
  if (load === 50 || load === "50") return LONG_CABLE_LOADS.matched;
  if (load === 0 || load === "0") return LONG_CABLE_LOADS.short;
  if (typeof load === "string" && LONG_CABLE_LOADS[load]) return LONG_CABLE_LOADS[load];
  return LONG_CABLE_LOADS.mismatched;
}

/** Arithmetic mean of `samples[startIdx .. endIdx]`, clamped to array bounds. */
export function windowMeanSamples(samples, startIdx, endIdx) {
  if (!samples || samples.length === 0) return 0;
  const lo = Math.max(0, Math.min(samples.length, startIdx));
  const hi = Math.max(lo, Math.min(samples.length, endIdx));
  if (hi <= lo) return 0;
  let sum = 0;
  for (let i = lo; i < hi; i++) sum += samples[i];
  return sum / (hi - lo);
}

/** Builds an `nSections` LC ladder driven by 1 V through `rSource` into `rLoad`. */
export function buildLongCableCircuit(sim, rSource, rLoad, nSections = N_SECTIONS, lPerSection = L_PER_SECTION, cPerSection = C_PER_SECTION) {
  const n0 = sim.node();
  const vSrc = sim.node();
  const sourceEnd = sim.node();
  sim.battery(vSrc, n0, 1.0);
  sim.resistor(vSrc, sourceEnd, rSource);

  let prev = sourceEnd;
  for (let i = 0; i < nSections; i++) {
    const next = sim.node();
    sim.inductor(prev, next, lPerSection);
    sim.capacitor(next, n0, cPerSection);
    prev = next;
  }
  const loadEnd = prev;

  if (rLoad === 0) {
    sim.wire(loadEnd, n0);
  } else if (Number.isFinite(rLoad)) {
    sim.resistor(loadEnd, n0, rLoad);
  }

  sim.setIntegrator(1);
  return { sourceEnd, loadEnd };
}

/** Builds a compact 5-section 3D board layout representing the lumped transmission line. */
export function buildLongCableLayout(rSource, rLoad, lPerSection = L_PER_SECTION, cPerSection = C_PER_SECTION) {
  const visualSections = 5;
  const parts = [
    { kind: 1, a: 1, b: 0, x: -6, y: 0, emf: 1.0 },
    { kind: 8, a: 1, b: 2, x: -4, y: 2, r: rSource },
  ];
  const wires = [
    { a: 1, b: 1, pts: [[-6, 0], [-6, 2], [-4, 2]] },
  ];

  for (let i = 0; i < visualSections; i++) {
    const prevNode = 2 + i;
    const nextNode = 3 + i;
    const x = -2 + i * 2;
    const prevX = i === 0 ? -4 : x - 2;

    parts.push({ kind: 10, a: prevNode, b: nextNode, x, y: 2, h: lPerSection });
    parts.push({ kind: 9, a: nextNode, b: 0, x, y: 0, f: cPerSection });

    wires.push({ a: prevNode, b: prevNode, pts: [[prevX, 2], [x, 2]] });
    wires.push({ a: nextNode, b: nextNode, pts: [[x, 2], [x, 0]] });
    wires.push({ a: 0, b: 0, pts: [[i === 0 ? -6 : prevX, 0], [i === 0 ? -6 : prevX, -2], [x, -2], [x, 0]] });
  }

  const lastBoardNode = 2 + visualSections;
  const lastBoardX = -2 + (visualSections - 1) * 2;
  if (Number.isFinite(rLoad) && rLoad > 0) {
    parts.push({ kind: 8, a: lastBoardNode, b: 0, x: lastBoardX + 2, y: 0, r: rLoad });
    wires.push({ a: lastBoardNode, b: lastBoardNode, pts: [[lastBoardX, 2], [lastBoardX + 2, 2], [lastBoardX + 2, 0]] });
    wires.push({ a: 0, b: 0, pts: [[lastBoardX, 0], [lastBoardX, -2], [lastBoardX + 2, -2], [lastBoardX + 2, 0]] });
  } else if (rLoad === 0) {
    wires.push({ a: lastBoardNode, b: 0, pts: [[lastBoardX, 2], [lastBoardX + 2, 2], [lastBoardX + 2, -2], [lastBoardX, -2]] });
  }

  return { nodeCount: 3 + visualSections, parts, wires };
}

/** Computes measured load plateau voltages over the middle half of each 2T plateau. */
export function measureLongCableReadouts(loadSamples, samplesPerDelay, preset, z0, theory) {
  const hasPlateau = (endT) => loadSamples && loadSamples.length >= Math.round(endT * samplesPerDelay);
  const p1v = hasPlateau(2.5)
    ? windowMeanSamples(loadSamples, Math.round(1.5 * samplesPerDelay), Math.round(2.5 * samplesPerDelay))
    : theory.load[0];
  const p2v = hasPlateau(4.5)
    ? windowMeanSamples(loadSamples, Math.round(3.5 * samplesPerDelay), Math.round(4.5 * samplesPerDelay))
    : theory.load[1];
  const p3v = hasPlateau(6.5)
    ? windowMeanSamples(loadSamples, Math.round(5.5 * samplesPerDelay), Math.round(6.5 * samplesPerDelay))
    : theory.load[2];

  return {
    "Load Mode": preset.label,
    "Z0 (Ω)": z0,
    "Γ_S": theory.gammaS,
    "Γ_L": theory.gammaL,
    "Load 1st (V)": p1v,
    "Load 2nd (V)": p2v,
    "Load 3rd (V)": p3v,
    "Steady (V)": theory.steadyState,
  };
}

export const LONG_CABLE_EXPERIMENT = {
  label: "Long cable",
  controls: [
    {
      key: "load",
      label: "Load",
      defaultValue: "mismatched",
      options: [
        { value: "matched", label: LONG_CABLE_LOADS.matched.label },
        { value: "mismatched", label: LONG_CABLE_LOADS.mismatched.label },
        { value: "open", label: LONG_CABLE_LOADS.open.label },
        { value: "short", label: LONG_CABLE_LOADS.short.label },
      ],
    },
  ],
  setup: (sim, params = {}) => {
    const preset = resolveLongCableLoad(params.load);
    const { rSource, rLoad } = preset;
    const { sourceEnd, loadEnd } = buildLongCableCircuit(sim, rSource, rLoad);
    const layout = buildLongCableLayout(rSource, rLoad);
    const p1 = sim.addProbe(false, sourceEnd, WARMUP_STEPS);
    const p2 = sim.addProbe(false, loadEnd, WARMUP_STEPS);
    const theory = bouncePlateaus(1.0, rSource, rLoad, Z0, 4);
    const samplesPerDelay = Math.round(ONE_WAY_DELAY / SAMPLE_TIME);

    return {
      circuit: sim,
      probes: [p1, p2],
      probeNodes: { source: sourceEnd, load: loadEnd },
      layout,
      readouts: (_stepResult, probeSamples) => {
        const loadSamples = probeSamples ? probeSamples[1] : readProbeValues(p2);
        return measureLongCableReadouts(loadSamples, samplesPerDelay, preset, Z0, theory);
      },
      sampleTime: SAMPLE_TIME,
      warmupSteps: WARMUP_STEPS,
      isDc: true,
      scopeDefaults: { timeDiv: 1e-6, voltsDiv: 0.25, triggerMode: "none", yOffset: 0.5 },
      bounceDiagram: { vS: 1.0, rS: rSource, rL: rLoad, z0: Z0, oneWayDelay: ONE_WAY_DELAY, totalTime: TOTAL_TIME },
    };
  },
};
