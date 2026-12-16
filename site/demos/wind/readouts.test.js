import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { formatReadouts, writeReadouts } from "./readouts.js";

const SAMPLE = {
  scene: "ridge",
  elapsed_s: 4.5,
  mean_speed_m_s: 11.0,
  from_deg: 270,
  roughness_m: 0.03,
  u_star_m_s: 0.78,
  upwind_10m_m_s: 10.2,
  center_10m_m_s: 13.5,
  center_inst_m_s: 14.8,
  downwind_10m_m_s: 7.4,
  speed_up_pct: 32.4,
  lee_ratio: 0.73,
  sigma_u_over_ustar: 2.4,
  gust_envelope: 0.68,
  grass_bend_pct: 54.2,
  max_divergence: 2.1e-9,
};

describe("formatReadouts", () => {
  // Formats every physical metric with SI units, signs, and scientific divergence.
  it("formats wind telemetry with units and signed crest speed-up", () => {
    const out = formatReadouts(SAMPLE);
    assert.equal(out["r-time"], "4.5 s");
    assert.equal(out["r-mean"], "11.0 m/s");
    assert.equal(out["r-dir"], "270° (W)");
    assert.equal(out["r-z0"], "0.03 m");
    assert.equal(out["r-ustar"], "0.78 m/s");
    assert.equal(out["r-speedup"], "+32.4 %");
    assert.equal(out["r-lee"], "73 % of upwind");
    assert.equal(out["r-sigma"], "2.40 u*");
    assert.equal(out["r-gust"], "68 %");
    assert.equal(out["r-grass"], "54 % lean");
    assert.ok(out["r-div"].includes("e-9"));
  });

  // Uses four decimal places for ultra-smooth roughness such as open water.
  it("preserves four decimals for smooth water roughness", () => {
    const out = formatReadouts({ ...SAMPLE, roughness_m: 0.0002, speed_up_pct: -4.2 });
    assert.equal(out["r-z0"], "0.0002 m");
    assert.equal(out["r-speedup"], "-4.2 %");
  });
});

describe("writeReadouts", () => {
  // Writes each formatted field into matching DOM elements and skips absent ids.
  it("writes formatted values into matching DOM nodes", () => {
    const els = { "r-mean": {}, "r-speedup": {}, "r-div": {} };
    const doc = { getElementById: (id) => els[id] ?? null };
    writeReadouts(doc, SAMPLE);
    assert.equal(els["r-mean"].textContent, "11.0 m/s");
    assert.equal(els["r-speedup"].textContent, "+32.4 %");
    assert.ok(els["r-div"].textContent.includes("s⁻¹"));
  });
});
