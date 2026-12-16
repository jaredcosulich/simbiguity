import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { formatElapsedHours, writeReadouts } from "./readouts.js";

const ACTIVE_SAMPLE = {
  elapsed_hours: 18.5,
  material: "sand",
  material_label: "Quartz sand (0.25 mm)",
  u_star: 0.48,
  u_star_t: 0.23,
  wind_10m: 11.4,
  from_deg: 270,
  saltating: true,
  flux_kg_m_s: 0.02487,
  vol_flux_m2_s: 0.0000155,
  hop_m: 3.0,
  max_height_m: 3.42,
  max_slope_deg: 32.8,
  repose_deg: 33.0,
  shadowed_pct: 18.4,
  total_volume_m3: 2450,
  volume_drift_pct: 0.00001,
};

describe("formatElapsedHours", () => {
  // Formats sub-48-hour durations in decimal hours and longer runs in days plus hours.
  it("formats hours below 48 h and switches to days and hours above", () => {
    assert.equal(formatElapsedHours(0), "0.0 h");
    assert.equal(formatElapsedHours(-5), "0.0 h");
    assert.equal(formatElapsedHours(NaN), "0.0 h");
    assert.equal(formatElapsedHours(12.25), "12.3 h");
    assert.equal(formatElapsedHours(48), "2 d 0 h");
    assert.equal(formatElapsedHours(54), "2 d 6 h");
  });
});

describe("writeReadouts", () => {
  // Populates all active saltation readout fields with formatted SI units and signed volume drift.
  it("writes formatted active saltation telemetry into DOM elements", () => {
    const ids = [
      "r-time",
      "r-material",
      "r-ustar",
      "r-ut",
      "r-wind10",
      "r-dir",
      "r-regime",
      "r-flux",
      "r-vflux",
      "r-hop",
      "r-maxh",
      "r-slope",
      "r-shadow",
      "r-vol",
    ];
    const els = Object.fromEntries(ids.map((id) => [id, {}]));
    const doc = { getElementById: (id) => els[id] ?? null };

    writeReadouts(doc, ACTIVE_SAMPLE);

    assert.equal(els["r-time"].textContent, "18.5 h");
    assert.equal(els["r-material"].textContent, "Quartz sand (0.25 mm)");
    assert.equal(els["r-ustar"].textContent, "0.480 m/s");
    assert.equal(els["r-ut"].textContent, "0.230 m/s");
    assert.equal(els["r-wind10"].textContent, "11.4 m/s");
    assert.equal(els["r-dir"].textContent, "270° (W)");
    assert.equal(els["r-regime"].textContent, "Saltating (active)");
    assert.equal(els["r-flux"].textContent, "0.02487 kg/(m·s)");
    assert.equal(els["r-hop"].textContent, "3.0 m");
    assert.equal(els["r-maxh"].textContent, "3.42 m");
    assert.equal(els["r-slope"].textContent, "32.8° (≤ 33°)");
    assert.equal(els["r-shadow"].textContent, "18.4%");
    assert.ok(els["r-vol"].textContent.includes("+0.0000%"));
  });

  // Displays static sub-threshold regime, 0.0 m hop length, negative drift sign, and ignores null payload.
  it("handles below-threshold regime negative drift and null payload safely", () => {
    const els = { "r-regime": {}, "r-hop": {}, "r-vol": {}, "r-material": {} };
    const doc = { getElementById: (id) => els[id] ?? null };

    writeReadouts(doc, null);
    assert.equal(els["r-regime"].textContent, undefined);

    writeReadouts(doc, {
      ...ACTIVE_SAMPLE,
      material_label: "",
      saltating: false,
      volume_drift_pct: -0.0002,
    });
    assert.equal(els["r-material"].textContent, "sand");
    assert.equal(els["r-regime"].textContent, "Below threshold (static)");
    assert.equal(els["r-hop"].textContent, "0.0 m");
    assert.ok(els["r-vol"].textContent.includes("-0.0002%"));
  });
});
