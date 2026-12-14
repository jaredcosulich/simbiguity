import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  formatTemp,
  formatTime,
  formatViscosity,
  writeReadouts,
} from "./readouts.js";

describe("formatViscosity formatTemp formatTime", () => {
  // Formats viscosity decades, temperatures in K and C, and elapsed time in s or min.
  it("formats viscosity temperature and elapsed time across ranges", () => {
    assert.equal(formatViscosity(131.4), "131 Pa·s");
    assert.equal(formatViscosity(2450), "2.45×10³ Pa·s");
    assert.equal(formatViscosity(42000), "4.2×10⁴ Pa·s");
    assert.equal(formatViscosity(1e12), "solid (>10⁹ Pa·s)");
    assert.equal(formatViscosity(Number.NaN), "solid (>10⁹ Pa·s)");

    assert.equal(formatTemp(1440), "1440 K (1167 °C)");
    assert.equal(formatTemp(0), "–");
    assert.equal(formatTemp(Number.NaN), "–");

    assert.equal(formatTime(45.2), "45 s");
    assert.equal(formatTime(180), "3.0 min");
    assert.equal(formatTime(Number.NaN), "0 s");
  });
});

describe("writeReadouts", () => {
  // Populates every telemetry element and toggles compare-box visibility based on is_compare.
  it("writes telemetry readouts and shows comparison fields when comparing", () => {
    const ids = [
      "r-time", "r-lava", "r-regime", "r-core-temp", "r-front-temp", "r-crust",
      "r-mu", "r-tau", "r-hc", "r-runout", "r-maxh", "r-speed", "r-vol",
      "compare-box", "r-cmp-basalt", "r-cmp-andesite", "r-cmp-depth",
    ];
    const els = new Map(ids.map((id) => [id, { textContent: "", hidden: true }]));
    const doc = { getElementById: (id) => els.get(id) ?? null };

    writeReadouts(doc, {
      elapsed_s: 210,
      lava_label: "Basalt vs Andesite",
      regime: "Channelled flow with levées",
      core_temp_k: 1435,
      front_temp_k: 1210,
      crust_pct: 32.4,
      mu_front_pa_s: 15000,
      tau_front_pa: 12500,
      hc_front_m: 60.0,
      runout_m: 148.2,
      max_thickness_m: 1.85,
      max_speed_m_s: 0.42,
      stored_m3: 2520,
      vol_err_pct: 0.0,
      is_compare: true,
      compare_runout_m: 44.3,
      compare_max_thickness_m: 3.12,
    });

    assert.equal(els.get("r-time").textContent, "3.5 min");
    assert.equal(els.get("r-lava").textContent, "Basalt vs Andesite");
    assert.equal(els.get("r-tau").textContent, "12.5 kPa");
    assert.equal(els.get("r-hc").textContent, "frozen");
    assert.equal(els.get("r-vol").textContent, "2520 m³ (+0.000%)");
    assert.equal(els.get("compare-box").hidden, false);
    assert.equal(els.get("r-cmp-basalt").textContent, "148 m");
    assert.equal(els.get("r-cmp-andesite").textContent, "44 m");
    assert.equal(els.get("r-cmp-depth").textContent, "3.12 m");
  });
});
