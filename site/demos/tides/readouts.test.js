import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { MONTH_EPOCH } from "./state.js";
import {
  bulgeReadoutValues,
  coastReadoutValues,
  formatMetres,
  formatUtcTimestamp,
  monthReadoutValues,
  updateBulgeReadouts,
  updateCoastReadouts,
  updateMonthReadouts,
} from "./readouts.js";

describe("formatUtcTimestamp and formatMetres", () => {
  // Formats UTC date stamps and signed or unsigned metre values.
  it("formats timestamps and metres including non-finite guard", () => {
    assert.equal(formatUtcTimestamp({ year: 2025, month: 7, day: 10, hours: 14.5 }), "Jul 10 · 14:30 UTC");
    assert.equal(formatMetres(1.234), "1.23 m");
    assert.equal(formatMetres(0.357, true), "+0.36 m");
    assert.equal(formatMetres(-0.18, true), "-0.18 m");
    assert.equal(formatMetres(Number.NaN), "—");
  });
});

describe("panel readout formatters and DOM writers", () => {
  // Formats month panel readouts and writes each text slot into mock DOM elements.
  it("formats and writes month panel readouts", () => {
    const snap = {
      currentHeightM: 2.85,
      formNumber: 0.16,
      elongationDeg: 180.0,
      nextHigh: { hours: 230.5, heightM: 3.31 },
      nextLow: { hours: 236.75, heightM: -0.22 },
      curve: [],
    };
    const vals = monthReadoutValues(snap, MONTH_EPOCH, 228, "boston");
    assert.ok(vals.height.includes("2.85 m"));
    assert.ok(vals.phase.includes("Full Moon"));
    assert.ok(vals.station.includes("8443970"));

    const slots = {};
    const byId = (id) => (slots[id] ??= { textContent: "" });
    updateMonthReadouts(snap, MONTH_EPOCH, 228, "boston", byId);
    assert.equal(slots["ro-month-height"].textContent, vals.height);
    assert.equal(slots["ro-month-phase"].textContent, vals.phase);
  });

  // Formats equilibrium bulge latitude comparison ratio and writes DOM slots.
  it("formats and writes equilibrium bulge readouts", () => {
    const ring = {
      elongationDeg: 179.0,
      equatorRangeM: 0.80,
      latitudeRangeM: 0.20,
      moonDecDeg: -1.4,
    };
    const vals = bulgeReadoutValues(ring, 65);
    assert.equal(vals.equatorRange, "0.80 m");
    assert.equal(vals.latRatio, "25% of equatorial");

    const slots = {};
    const byId = (id) => (slots[id] ??= { textContent: "" });
    updateBulgeReadouts(ring, 65, byId);
    assert.equal(slots["ro-bulge-ratio"].textContent, "25% of equatorial");
  });

  // Formats coast comparison form numbers and tidal ranges for all three stations.
  it("formats and writes coast comparison readouts", () => {
    const mk = (formNumber, lo, hi) => ({
      formNumber,
      curve: [{ hours: 0, heightM: lo }, { hours: 6, heightM: hi }],
    });
    const boston = mk(0.16, -0.1, 3.3);
    const sf = mk(0.84, 0.0, 2.0);
    const pensacola = mk(8.9, 0.0, 0.5);
    const vals = coastReadoutValues(boston, sf, pensacola);
    assert.ok(vals.boston.includes("Semidiurnal"));
    assert.ok(vals.sanFrancisco.includes("Mixed semidiurnal"));
    assert.ok(vals.pensacola.includes("Diurnal"));

    const slots = {};
    const byId = (id) => (slots[id] ??= { textContent: "" });
    updateCoastReadouts(boston, sf, pensacola, byId);
    assert.equal(slots["ro-coast-pensacola"].textContent, vals.pensacola);
  });
});
