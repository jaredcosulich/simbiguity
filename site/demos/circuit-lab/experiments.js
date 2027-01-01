import {
  amplitudeOverPeriod,
  peakOverPeriod,
  phaseLagDegrees,
  readProbeValues,
} from "./readouts.js";
import {
  LONG_CABLE_EXPERIMENT,
  LONG_CABLE_LOADS,
  resolveLongCableLoad,
} from "./long-cable.js";

export { LONG_CABLE_LOADS, resolveLongCableLoad };

export function buildLayout(nodeCount, parts, wires) {
  const words = [nodeCount, parts.length + wires.length];
  const f64 = new Float64Array(1);
  const u32 = new Uint32Array(f64.buffer);

  const putF64 = (v) => {
    f64[0] = v;
    words.push(u32[0], u32[1]);
  };

  for (const p of parts) {
    words.push(p.kind, p.a, p.b, p.x >>> 0, p.y >>> 0, p.rot || 0);

    if (p.kind === 1) { putF64(p.emf); }
    else if (p.kind === 2) { words.push(p.closed ? 1 : 0); }
    else if (p.kind === 3) { putF64(p.volts); putF64(p.watts); }
    else if (p.kind === 5) { putF64(p.is || 1e-14); putF64(p.n || 1.0); }
    else if (p.kind === 6) { putF64(p.ratedAmps || 0.02); putF64(p.is || 1.5195e-17); putF64(p.n || 2.0); }
    else if (p.kind === 7) { words.push(p.waveform); putF64(p.amplitude); putF64(p.frequency); putF64(p.phase); putF64(p.offset); }
    else if (p.kind === 8) { putF64(p.r); }
    else if (p.kind === 9) { putF64(p.f); }
    else if (p.kind === 10) { putF64(p.h); }
  }

  for (const w of wires) {
    words.push(4, w.a, w.b, w.pts.length);
    for (const [x, y] of w.pts) {
      words.push(x >>> 0, y >>> 0);
    }
  }

  return Uint32Array.from(words);
}

export const EXPERIMENTS = {
  led: {
    setup: (sim, params) => {
      const n0 = sim.node();
      const n1 = sim.node();
      const n2 = sim.node();
      const r = params.r || 470;
      sim.battery(n1, n0, 5.0);
      sim.resistor(n1, n2, r);
      const led = sim.led(n2, n0, "red", 0.02, 1.5195e-17, 2.0);

      const parts = [
        { kind: 1, a: 1, b: 0, x: -2, y: 0, emf: 5.0 },
        { kind: 8, a: 1, b: 2, x: 0, y: 0, r: r },
        { kind: 6, a: 2, b: 0, x: 2, y: 0, ratedAmps: 0.02, is: 1.5195e-17, n: 2.0 }
      ];
      const wires = [
        { a: 0, b: 0, pts: [[-2, 0], [-2, -2], [2, -2], [2, 0]] },
        { a: 1, b: 1, pts: [[-2, 0], [0, 0]] },
        { a: 2, b: 2, pts: [[0, 0], [2, 0]] }
      ];
      const layout = { nodeCount: 3, parts, wires };

      const p1 = sim.addProbe(true, led, 2000);
      return {
        circuit: sim, probes: [p1, null], layout,
        readouts: (stepResult) => {
          const stepParts = stepResult && stepResult.parts ? stepResult.parts : [];
          const base = led * 4;
          const across = Number.isFinite(stepParts[base]) ? stepParts[base] : 0;
          const current = Number.isFinite(stepParts[base + 1]) ? stepParts[base + 1] : 0;
          const issues = stepResult && stepResult.issues ? stepResult.issues : [];
          const blownIssue = issues.find(i => i.kind === "bulb-blown");
          const isBlown = Boolean(blownIssue);
          return {
            "Current (A)": current,
            "Vf (V)": across,
            "Blown": isBlown,
            "Issue": blownIssue ? blownIssue.message : ""
          };
        },
        sampleTime: 1e-4,
        warmupSteps: 1,
        isDc: true,
        scopeDefaults: { timeDiv: 0.001, voltsDiv: 0.01 }
      };
    }
  },
  rectifier: {
    setup: (sim, params) => {
      const n0 = sim.node();
      const n1 = sim.node();
      const n2 = sim.node();
      const freq = 50;
      const samplesPerPeriod = 200;
      const sampleTime = 1 / freq / samplesPerPeriod;
      sim.signal(n1, n0, 0, 10, freq, 0, 0);
      sim.diode(n1, n2, 1e-14, 1.0);
      sim.resistor(n2, n0, 1000);

      const parts = [
        { kind: 7, a: 1, b: 0, x: -2, y: 0, waveform: 0, amplitude: 10, frequency: freq, phase: 0, offset: 0 },
        { kind: 5, a: 1, b: 2, x: 0, y: 0, is: 1e-14, n: 1.0 },
        { kind: 8, a: 2, b: 0, x: 2, y: 0, r: 1000 }
      ];
      const layout = { nodeCount: 3, parts, wires: [
        { a: 0, b: 0, pts: [[-2, 0], [-2, -2], [2, -2], [2, 0]] },
        { a: 1, b: 1, pts: [[-2, 0], [0, 0]] },
        { a: 2, b: 2, pts: [[0, 0], [2, 0]] }
      ]};

      const p1 = sim.addProbe(false, n1, 2000);
      const p2 = sim.addProbe(false, n2, 2000);

      return {
        circuit: sim, probes: [p1, p2], layout,
        readouts: (_stepResult, probeSamples) => {
          const s2 = probeSamples ? probeSamples[1] : readProbeValues(p2);
          return { "Peak Out (V)": peakOverPeriod(s2, samplesPerPeriod) };
        },
        sampleTime,
        warmupSteps: samplesPerPeriod * 2,
        scopeDefaults: { timeDiv: 0.005, voltsDiv: 4 }
      };
    }
  },
  rlc: {
    setup: (sim, params) => {
      const n0 = sim.node();
      const n1 = sim.node();
      const n2 = sim.node();
      const n3 = sim.node();
      const freq = params.freq || 1591.5;
      const samplesPerPeriod = 200;
      const sampleTime = 1 / freq / samplesPerPeriod;
      const src = sim.signal(n1, n0, 0, 1, freq, 0, 0);
      sim.resistor(n1, n2, 10);
      sim.inductor(n2, n3, 0.010);
      sim.capacitor(n3, n0, 1e-6);
      sim.setIntegrator(1);
      const parts = [
        { kind: 7, a: 1, b: 0, x: -2, y: 0, waveform: 0, amplitude: 1, frequency: freq, phase: 0, offset: 0 },
        { kind: 8, a: 1, b: 2, x: 0, y: 0, r: 10 },
        { kind: 10, a: 2, b: 3, x: 2, y: 0, h: 0.010 },
        { kind: 9, a: 3, b: 0, x: 4, y: 0, f: 1e-6 }
      ];
      const wires = [
        { a: 0, b: 0, pts: [[-2, 0], [-2, -2], [4, -2], [4, 0]] },
        { a: 1, b: 1, pts: [[-2, 0], [0, 0]] },
        { a: 2, b: 2, pts: [[0, 0], [2, 0]] },
        { a: 3, b: 3, pts: [[2, 0], [4, 0]] }
      ];
      const layout = { nodeCount: 4, parts, wires };

      const p1 = sim.addProbe(true, src, 2000);
      return {
        circuit: sim, probes: [p1, null], layout,
        readouts: (_stepResult, probeSamples) => {
          const s1 = probeSamples ? probeSamples[0] : readProbeValues(p1);
          return { "Current Amp (A)": amplitudeOverPeriod(s1, samplesPerPeriod) };
        },
        sampleTime,
        warmupSteps: Math.max(samplesPerPeriod * 25, Math.ceil(0.016 / sampleTime)),
        scopeDefaults: { timeDiv: 2 / freq / 10, voltsDiv: 0.05 }
      };
    }
  },
  rc: {
    setup: (sim, params) => {
      const n0 = sim.node();
      const n1 = sim.node();
      const n2 = sim.node();
      const freq = params.freq || 159.15;
      const samplesPerPeriod = 200;
      const sampleTime = 1 / freq / samplesPerPeriod;
      sim.signal(n1, n0, 0, 1, freq, 0, 0);
      sim.resistor(n1, n2, 1000);
      sim.capacitor(n2, n0, 1e-6);
      sim.setIntegrator(1);

      const parts = [
        { kind: 7, a: 1, b: 0, x: -2, y: 0, waveform: 0, amplitude: 1, frequency: freq, phase: 0, offset: 0 },
        { kind: 8, a: 1, b: 2, x: 0, y: 0, r: 1000 },
        { kind: 9, a: 2, b: 0, x: 2, y: 0, f: 1e-6 }
      ];
      const wires = [
        { a: 0, b: 0, pts: [[-2, 0], [-2, -2], [2, -2], [2, 0]] },
        { a: 1, b: 1, pts: [[-2, 0], [0, 0]] },
        { a: 2, b: 2, pts: [[0, 0], [2, 0]] }
      ];
      const layout = { nodeCount: 3, parts, wires };

      const p1 = sim.addProbe(false, n1, 2000);
      const p2 = sim.addProbe(false, n2, 2000);
      return {
        circuit: sim, probes: [p1, p2], layout,
        readouts: (_stepResult, probeSamples) => {
          const s1 = probeSamples ? probeSamples[0] : readProbeValues(p1);
          const s2 = probeSamples ? probeSamples[1] : readProbeValues(p2);
          return {
            "Output Amp (V)": amplitudeOverPeriod(s2, samplesPerPeriod),
            "Phase Lag": phaseLagDegrees(s1, s2, freq, sampleTime, samplesPerPeriod)
          };
        },
        sampleTime,
        warmupSteps: samplesPerPeriod * 3,
        scopeDefaults: { timeDiv: 2 / freq / 10, voltsDiv: 0.5 }
      };
    }
  },
  square_rc: {
    setup: (sim, params) => {
      const n0 = sim.node();
      const n1 = sim.node();
      const n2 = sim.node();
      const freq = 10;
      const samplesPerPeriod = 200;
      const sampleTime = 1 / freq / samplesPerPeriod;
      sim.signal(n1, n0, 1, 1, freq, 0, 0);
      sim.resistor(n1, n2, 1000);
      sim.capacitor(n2, n0, 1e-6);

      const parts = [
        { kind: 7, a: 1, b: 0, x: -2, y: 0, waveform: 1, amplitude: 1, frequency: freq, phase: 0, offset: 0 },
        { kind: 8, a: 1, b: 2, x: 0, y: 0, r: 1000 },
        { kind: 9, a: 2, b: 0, x: 2, y: 0, f: 1e-6 }
      ];
      const wires = [
        { a: 0, b: 0, pts: [[-2, 0], [-2, -2], [2, -2], [2, 0]] },
        { a: 1, b: 1, pts: [[-2, 0], [0, 0]] },
        { a: 2, b: 2, pts: [[0, 0], [2, 0]] }
      ];
      const layout = { nodeCount: 3, parts, wires };

      const p1 = sim.addProbe(false, n1, 2000);
      const p2 = sim.addProbe(false, n2, 2000);
      return {
        circuit: sim, probes: [p1, p2], layout,
        readouts: () => ({}),
        sampleTime,
        warmupSteps: samplesPerPeriod * 2,
        scopeDefaults: { timeDiv: 0.02, voltsDiv: 0.5 }
      };
    }
  },
  ladder: {
    setup: (sim, params) => {
      const n0 = sim.node();
      const n1 = sim.node();
      const v = sim.battery(n1, n0, 1);

      let lastTop = n1;
      for (let i = 0; i < 1000; i++) {
        const top = sim.node();
        sim.resistor(lastTop, top, 1);
        sim.resistor(top, n0, 1);
        lastTop = top;
      }

      // The 3D board grid spans -100..100, so show a 5-rung section on the board
      // while the simulator solves the full 1000-rung ladder.
      const visualRungs = 5;
      const parts = [
        { kind: 1, a: 1, b: 0, x: -4, y: 0, emf: 1 }
      ];
      const wires = [];
      for (let i = 0; i < visualRungs; i++) {
        const prevTop = i === 0 ? 1 : i + 1;
        const top = i + 2;
        const x = -2 + i * 2;
        const prevX = i === 0 ? -4 : x - 2;

        parts.push({ kind: 8, a: prevTop, b: top, x, y: 2, r: 1 });
        parts.push({ kind: 8, a: top, b: 0, x, y: 0, r: 1 });

        if (i === 0) {
          wires.push({ a: 1, b: 1, pts: [[-4, 0], [-4, 2], [x, 2]] });
        } else {
          wires.push({ a: prevTop, b: prevTop, pts: [[prevX, 2], [x, 2]] });
        }
        wires.push({ a: top, b: top, pts: [[x, 2], [x, 0]] });
        wires.push({ a: 0, b: 0, pts: [[prevX, 0], [prevX, -2], [x, -2], [x, 0]] });
      }

      const layout = { nodeCount: 2 + visualRungs, parts, wires };
      const p1 = sim.addProbe(true, v, 2000);
      let cachedReadouts = null;
      return {
        circuit: sim, probes: [p1, null], layout,
        readouts: () => {
          if (!cachedReadouts) {
            const t0 = performance.now();
            const resData = sim.solve();
            const t1 = performance.now();
            cachedReadouts = {
              "Source Current (A)": (resData.parts[0] || {}).current || 0,
              "Solve Time (ms)": t1 - t0
            };
          }
          return cachedReadouts;
        },
        sampleTime: 1e-4,
        warmupSteps: 0,
        isDc: true,
        scopeDefaults: { timeDiv: 0.001, voltsDiv: 0.25 }
      };
    }
  },
  long_cable: LONG_CABLE_EXPERIMENT
};