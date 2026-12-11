import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  formatAxonReadouts,
  formatMembraneReadouts,
  formatNetworkReadouts,
  formatNumber,
} from "./readouts.js";

describe("neurons demo readouts", () => {
  // Formats finite numbers cleanly and renders em-dash for missing values.
  it("formats numbers and handles null or non-finite values", () => {
    assert.equal(formatNumber(18.823, 2, "m/s"), "18.82 m/s");
    assert.equal(formatNumber(null, 1, "ms"), "—");
    assert.equal(formatNumber(Number.NaN, 1, "mV"), "—");
  });

  // Produces membrane, axon (with Helmholtz and myelin speedup), and network telemetry items.
  it("formats membrane, axon and network readout strips", () => {
    const m = formatMembraneReadouts(
      { restMv: -65, peakMv: 38.4, spikeCount: 1, phiTemp: 1.0 },
      { rheobaseNa: 1.5, rateAt2NaHz: 72.13 },
    );
    assert.equal(m.find((x) => x.label === "Peak").value, "38.4 mV");
    assert.equal(m.find((x) => x.label === "LIF rheobase").value, "1.50 nA");

    const a = formatAxonReadouts(
      { velocityMPerS: 18.5, elecAPosMm: 5.0, elecBPosMm: 13.0, arrivalAMs: 1.1, arrivalBMs: 1.53 },
      { separationMm: 8.0, deltaLatencyMs: 0.43, velocityMPerS: 18.6 },
      1.7,
    );
    assert.ok(a.some((x) => x.label === "Helmholtz Δt"));
    assert.ok(a.some((x) => x.label === "Myelin speedup" && x.value.includes("10.9×")));

    const n = formatNetworkReadouts({ spikesA: 5, spikesB: 5, alternations: 9, meanPeriodMs: 16.2 });
    assert.equal(n.find((x) => x.label === "Phase pattern").value, "Anti-phase");
  });
});
