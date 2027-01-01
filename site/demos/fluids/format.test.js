import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  cylinderReadoutText,
  formatStepMs,
  formatStepReadout,
  poolReadoutText,
  readoutText,
  readoutTextFor,
  scientific,
  williamsonStrouhal,
} from "./format.js";

describe("poolReadoutText", () => {
  const r = { time: 2.34, litres: 0.1234, level: 0.405, jet: 2.7, torricelli: 2.819, fastest: 3.1 };

  // The basin and the tank show the level as a depth in centimetres, and volume in litres.
  it("writes depths in centimetres and water in litres", () => {
    const t = poolReadoutText(r, "drain");
    assert.equal(t.time, "2.3 s");
    assert.equal(t.litres, "0.12 L");
    assert.equal(t.level, "40.5 cm");
    assert.equal(t.jet, "2.70 m/s");
    assert.equal(t.torricelli, "2.82 m/s");
    assert.equal(t.fastest, "3.10 m/s");
  });

  // On the pond the level is a rise or dip from still water, so it carries a sign.
  it("signs the pond's level", () => {
    assert.equal(poolReadoutText({ ...r, level: 0.004 }, "ripple").level, "+0.4 cm");
    assert.equal(poolReadoutText({ ...r, level: -0.012 }, "ripple").level, "−1.2 cm");
  });

  // Before any water has left the hole there is no jet to measure, so it shows a dash, not 0.00.
  it("shows a dash before the jet starts", () => {
    assert.equal(poolReadoutText({ ...r, jet: 0 }, "drain").jet, "–");
  });
});

describe("readoutTextFor", () => {
  const air = { time: 1, iterations: 12, divergence: 3e-9, smoke: 0.9, fastest: 0.2 };
  const water = { time: 1, litres: 0.5, level: 0.1, jet: 0, torricelli: 0, fastest: 0.4 };

  // A liquid view gets the pool's own readouts.
  it("uses the pool readouts on a liquid view", () => {
    assert.equal(readoutTextFor("fill", water, true).litres, "0.50 L");
  });

  // An air view gets the solver readouts, with the tank's dye kept when a starting total is given.
  it("uses the solver readouts elsewhere", () => {
    const t = readoutTextFor("tank", air, false, 1.0);
    assert.equal(t.iterations, "12");
    assert.equal(t.kept, "90.0 %");
  });
});

describe("scientific", () => {
  // A divergence of 3.2e-9 shows as a power of ten a learner can read, with superscripts.
  it("writes tiny numbers as powers of ten", () => {
    assert.equal(scientific(3.2e-9), "3.2 × 10⁻⁹");
    assert.equal(scientific(-4.5e-11), "-4.5 × 10⁻¹¹");
  });

  // Everyday sizes stay plain decimals with about three significant figures.
  it("keeps everyday numbers plain", () => {
    assert.equal(scientific(0.5), "0.500");
    assert.equal(scientific(12.34), "12.3");
    assert.equal(scientific(250), "250");
  });

  // Large numbers switch to powers of ten too.
  it("writes large numbers as powers of ten", () => {
    assert.equal(scientific(52000), "5.2 × 10⁴");
  });

  // Zero is just 0, and a missing value is a dash.
  it("handles zero and non-numbers", () => {
    assert.equal(scientific(0), "0");
    assert.equal(scientific(NaN), "–");
    assert.equal(scientific(Infinity), "–");
  });
});

describe("readoutText", () => {
  const r = { time: 2.345, iterations: 17, divergence: 4e-9, smoke: 0.9, fastest: 0.1234 };

  // Each readout carries its unit: seconds, per second, metres per second.
  it("labels each number with its unit", () => {
    assert.deepEqual(readoutText(r), {
      time: "2.3 s",
      iterations: "17",
      divergence: "4.0 × 10⁻⁹ /s",
      fastest: "0.12 m/s",
    });
  });

  // In the tank the dye kept is shown as a percentage of the starting dye: 0.9 of 1.0 is 90 %.
  it("adds the dye kept when a starting total is given", () => {
    assert.equal(readoutText(r, 1.0).kept, "90.0 %");
  });

  // Rooms have no starting dye total, so no percentage is shown.
  it("omits the dye kept without a starting total", () => {
    assert.equal("kept" in readoutText(r, null), false);
  });
});

describe("formatStepMs", () => {
  // Sub-10 ms step times show two decimals, larger ones show one, and missing/negative values show a dash.
  it("formats step durations and handles invalid inputs", () => {
    assert.equal(formatStepMs(3.456), "3.46 ms");
    assert.equal(formatStepMs(12.34), "12.3 ms");
    assert.equal(formatStepMs(0), "0.00 ms");
    assert.equal(formatStepMs(-1), "–");
    assert.equal(formatStepMs(null), "–");
    assert.equal(formatStepMs(NaN), "–");
  });

  // readoutTextFor attaches iterations and stepMs when perf metrics are supplied.
  it("attaches perf metrics in readoutTextFor", () => {
    const water = { time: 1, litres: 0.5, level: 0.1, jet: 0, torricelli: 0, fastest: 0.4 };
    const out = readoutTextFor("fill", water, true, null, { iterations: 9, stepMs: 4.5 });
    assert.equal(out.iterations, "9");
    assert.equal(out.stepMs, "4.50 ms");
  });
});

describe("formatStepReadout", () => {
  // Formats multi-threaded, non-isolated, mt=0, and isolated single-thread readouts cleanly.
  it("formats thread count, isolation fallback reason, and step timing", () => {
    assert.equal(
      formatStepReadout({ stepMs: 7.9, threads: 8, isolated: true, mtDisabled: false }),
      "8 threads · step 7.90 ms",
    );
    assert.equal(
      formatStepReadout({ stepMs: null, threads: 4, isolated: true, mtDisabled: false }),
      "4 threads",
    );
    assert.equal(
      formatStepReadout({ stepMs: 20.2, threads: 1, isolated: false, mtDisabled: false }),
      "1 thread (page not cross-origin isolated) · step 20.2 ms",
    );
    assert.equal(
      formatStepReadout({ stepMs: null, threads: 1, isolated: false, mtDisabled: false }),
      "1 thread (page not cross-origin isolated)",
    );
    assert.equal(
      formatStepReadout({ stepMs: 20.2, threads: 1, isolated: true, mtDisabled: true }),
      "1 thread (?mt=0) · step 20.2 ms",
    );
    assert.equal(
      formatStepReadout({ stepMs: 12.3, threads: 1, isolated: true, mtDisabled: false }),
      "1 thread · step 12.3 ms",
    );
  });

  // readoutTextFor uses formatStepReadout whenever perf.threads is provided.
  it("formats threaded step readout through readoutTextFor", () => {
    const air = { time: 1, iterations: 12, divergence: 3e-9, smoke: 0.9, fastest: 0.2 };
    const mt = readoutTextFor("candle", air, false, null, {
      iterations: 12,
      stepMs: 7.9,
      threads: 8,
      isolated: true,
      mtDisabled: false,
    });
    assert.equal(mt.stepMs, "8 threads · step 7.90 ms");

    const nonIso = readoutTextFor("candle", air, false, null, {
      iterations: 12,
      stepMs: 20.2,
      threads: 1,
      isolated: false,
      mtDisabled: false,
    });
    assert.equal(nonIso.stepMs, "1 thread (page not cross-origin isolated) · step 20.2 ms");
  });
});

describe("williamsonStrouhal and cylinderReadoutText", () => {
  // Computes Williamson's 1996 Strouhal fit at Re 100 and 150 and returns null below shedding onset.
  it("computes Williamson Strouhal values above onset and null below Re 47", () => {
    assert.equal(williamsonStrouhal(40), null);
    assert.equal(williamsonStrouhal(NaN), null);
    assert.ok(Math.abs(williamsonStrouhal(100) - 0.164335) < 1e-6);
    assert.ok(Math.abs(williamsonStrouhal(150) - 0.18342333333333333) < 1e-6);
  });

  // Formats cylinder wake readouts for steady Re 40, settling Re 100, and measured shedding states.
  it("formats cylinder Strouhal readouts for steady settling and shedding states", () => {
    assert.deepEqual(cylinderReadoutText({ reynolds: 40, strouhal: 0, williamsonStrouhal: 0 }), {
      strouhal: "steady",
      williamson: "steady (Re < 47)",
    });
    assert.deepEqual(cylinderReadoutText({ reynolds: 100, strouhal: 0, williamsonStrouhal: 0.164335 }), {
      strouhal: "measuring…",
      williamson: "0.164",
    });
    assert.deepEqual(cylinderReadoutText({ reynolds: 150, strouhal: 0.1821, williamsonStrouhal: 0.183423 }), {
      strouhal: "0.182",
      williamson: "0.183",
    });
    const out = readoutTextFor(
      "tank",
      { time: 5.0, iterations: 8, divergence: 1e-7, smoke: 0.4, fastest: 0.3, reynolds: 100, strouhal: 0.164, williamsonStrouhal: 0.1643 },
      false,
      1.0,
    );
    assert.equal(out.strouhal, "0.164");
    assert.equal(out.williamson, "0.164");
    assert.equal("kept" in out, false);
  });
});
