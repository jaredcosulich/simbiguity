import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { formatReadouts, writeReadouts } from "./readouts.js";

const SAMPLE_SNOW = {
  hours: 10,
  phase: "Snowfall",
  air_temp_c: -4.25,
  precip_mm_h: 2.5,
  is_snow: true,
  solar_w_m2: 18.6,
  ground_depth_cm: 16.44,
  ground_density: 112.4,
  ground_swe_mm: 18.5,
  ground_albedo: 0.842,
  south_roof_cm: 14.2,
  north_roof_cm: 14.2,
  steep_roof_cm: 0,
  fence_top_cm: 15.8,
  wall_cm: 0,
  ice_cm: 4.12,
  fdd: 1.76,
};

describe("formatReadouts", () => {
  // Formats sub-day snowfall readouts with units and snow precipitation label.
  it("formats snowfall telemetry with units and snow label", () => {
    const out = formatReadouts(SAMPLE_SNOW);
    assert.equal(out["r-time"], "10.0 h");
    assert.equal(out["r-phase"], "Snowfall");
    assert.equal(out["r-temp"], "-4.3 °C");
    assert.equal(out["r-precip"], "2.5 mm/h (snow)");
    assert.equal(out["r-solar"], "19 W/m²");
    assert.equal(out["r-ground"], "16.4 cm");
    assert.equal(out["r-density"], "112 kg/m³");
    assert.equal(out["r-swe"], "18.5 mm");
    assert.equal(out["r-albedo"], "0.84");
    assert.equal(out["r-steep"], "0.0 cm");
    assert.equal(out["r-wall"], "0.0 cm");
    assert.equal(out["r-ice"], "4.1 cm");
    assert.equal(out["r-fdd"], "1.8 °C·d");
  });

  // Formats multi-day warm rain with Day N prefix, plus sign, and rain label.
  it("formats multi-day warm rain with day count and plus sign", () => {
    const out = formatReadouts({
      ...SAMPLE_SNOW,
      hours: 52.5,
      air_temp_c: 6.2,
      precip_mm_h: 4.1,
      is_snow: false,
    });
    assert.equal(out["r-time"], "Day 3, 4.5 h");
    assert.equal(out["r-temp"], "+6.2 °C");
    assert.equal(out["r-precip"], "4.1 mm/h (rain)");
  });

  // Labels trace or zero precipitation as dry.
  it("labels zero precipitation as dry", () => {
    const out = formatReadouts({ ...SAMPLE_SNOW, precip_mm_h: 0.02 });
    assert.equal(out["r-precip"], "Dry (0.0 mm/h)");
  });
});

describe("writeReadouts", () => {
  // Copies every formatted field into matching DOM elements and skips absent ones.
  it("writes formatted values into matching elements", () => {
    const els = { "r-time": {}, "r-ice": {}, "r-wall": {} };
    const doc = { getElementById: (id) => els[id] ?? null };
    writeReadouts(doc, SAMPLE_SNOW);
    assert.equal(els["r-time"].textContent, "10.0 h");
    assert.equal(els["r-ice"].textContent, "4.1 cm");
    assert.equal(els["r-wall"].textContent, "0.0 cm");
  });
});
