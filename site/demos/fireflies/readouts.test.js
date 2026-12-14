import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { formatReadouts, renderReadouts } from "./readouts.js";

describe("firefliesReadouts", () => {
  // Formats unison, partial, and waves regimes along with torch, visibility, and moonlight strings.
  it("formats telemetry labels across synchrony regimes and moonlight states", () => {
    const snap = {
      time: 42.3,
      r: 0.995,
      meanFreqHz: 0.821,
      fireflies: [{ flash: 0.9 }, { flash: 0.1 }, { flash: 0.6 }],
    };
    const state = { radius: 90, torch: true, torchPeriod: 1.22 };
    const sky = {
      illuminatedFraction: 0.976,
      moonAltDeg: 28.4,
      horizontalLux: 0.084,
      colorTempK: 4123.4,
    };

    const out = formatReadouts(snap, state, sky);
    assert.equal(out.order, "0.995 (unison)");
    assert.equal(out.time, "42.3 s");
    assert.equal(out.freq, "0.821 Hz");
    assert.ok(out.torch.includes("0.820 Hz"));
    assert.equal(out.lit, "2 / 3");
    assert.equal(out.vis, "All-to-all (∞)");
    assert.ok(out.moon.includes("Moon 98% lit"));
    assert.ok(out.skyBadge.includes("0.084 lx"));

    const partial = formatReadouts({ ...snap, r: 0.6 }, { radius: 9, torch: false, torchPeriod: 1.2 }, null);
    assert.equal(partial.order, "0.600 (partial)");
    assert.equal(partial.torch, "Manual / Off");
    assert.equal(partial.vis, "9 m radius");
    assert.equal(partial.moon, null);

    const waves = formatReadouts({ ...snap, r: 0.18 }, { radius: 9, torch: false, torchPeriod: 1.2 }, null);
    assert.equal(waves.order, "0.180 (waves / drift)");
  });

  // Applies formatted telemetry text to every readout DOM element including moonlight badges.
  it("renders formatted readouts into target document elements", () => {
    const els = {};
    for (const id of ["ro-order", "ro-time", "ro-freq", "ro-torch", "ro-lit", "ro-vis", "ro-moon", "sky-badge"]) {
      els[id] = { textContent: "" };
    }
    const doc = { getElementById: (id) => els[id] };
    const snap = { time: 12.0, r: 0.95, meanFreqHz: 1.0, fireflies: [{ flash: 0.8 }] };
    const state = { radius: 12, torch: false, torchPeriod: 1.2 };
    const sky = { illuminatedFraction: 0.5, moonAltDeg: 15.0, horizontalLux: 0.02, colorTempK: 4100 };

    renderReadouts(doc, snap, state, sky);
    assert.equal(els["ro-order"].textContent, "0.950 (unison)");
    assert.equal(els["ro-vis"].textContent, "12 m radius");
    assert.ok(els["ro-moon"].textContent.includes("50%"));
    assert.ok(els["sky-badge"].textContent.includes("0.020 lx"));
  });
});
