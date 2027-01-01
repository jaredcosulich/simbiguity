import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  currentRateDaysPerSec,
  formatRateLabel,
  parseHash,
  PRESET_META,
  stepButtonLabel,
} from "./state.js";

describe("parseHash", () => {
  // Returns default inner preset and orrery scale when hash is empty or malformed.
  it("defaults to inner preset and orrery scale on empty or invalid hash", () => {
    const def = parseHash("");
    assert.deepEqual(def, {
      preset: "inner",
      scale: "orrery",
      days: 0,
      seed: 42,
      still: false,
      integrator: null,
      cam: null,
      inclination: null,
    });
    assert.equal(parseHash("#preset=nonexistent&scale=bogus").preset, "inner");
    assert.equal(parseHash("#preset=nonexistent&scale=bogus").scale, "orrery");
  });

  // Parses all valid preset, scale, days, seed, still, integrator, and camera hash parameters.
  it("parses valid preset scale days seed still integrator and cam parameters", () => {
    const parsed = parseHash(
      "#preset=showdown&scale=true&days=365&seed=99&still=1&integrator=rk4&cam=45,25,18",
    );
    assert.deepEqual(parsed, {
      preset: "showdown",
      scale: "true",
      days: 365,
      seed: 99,
      still: true,
      integrator: "rk4",
      cam: [45, 25, 18],
      inclination: null,
    });
  });

  // Parses valid Kozai preset and inclination parameter and rejects out-of-range inclinations.
  it("parses kozai preset and valid inclination while rejecting out of range values", () => {
    const valid = parseHash("#preset=kozai&inclination=50&still=1");
    assert.equal(valid.preset, "kozai");
    assert.equal(valid.inclination, 50);
    assert.equal(valid.still, true);

    assert.equal(parseHash("#preset=kozai&inclination=-5").inclination, null);
    assert.equal(parseHash("#preset=kozai&inclination=200").inclination, null);
    assert.equal(parseHash("#preset=kozai&inclination=abc").inclination, null);
  });

  // Rejects unknown integrators, non-positive days, and incomplete camera tuples cleanly.
  it("ignores unknown integrators negative days and malformed camera tuples", () => {
    const parsed = parseHash("#preset=trojans&days=-10&integrator=bogus&cam=10,20&play=0");
    assert.equal(parsed.preset, "trojans");
    assert.equal(parsed.days, 0);
    assert.equal(parsed.integrator, null);
    assert.equal(parsed.cam, null);
    assert.equal(parsed.still, true);
  });
});

describe("stepButtonLabel", () => {
  // Formats long-timescale year steps for resonance and showdown and day steps for inner presets.
  it("formats year labels for outer presets and day labels for inner presets", () => {
    assert.equal(stepButtonLabel("inner"), `+${PRESET_META.inner.stepDays} d`);
    assert.equal(stepButtonLabel("hohmann"), "+25 d");
    assert.equal(stepButtonLabel("trojans"), "+180 d");
    assert.equal(stepButtonLabel("resonance"), "+10 yr");
    assert.equal(stepButtonLabel("showdown"), "+5 yr");
    assert.equal(stepButtonLabel("kozai"), "+500 yr");
    assert.equal(stepButtonLabel("unknown"), `+${PRESET_META.inner.stepDays} d`);
  });
});

describe("currentRateDaysPerSec", () => {
  // Scales preset default simulation rate linearly from slider midpoint 35 with lower clamp at 1.
  it("scales default preset rate linearly from slider value", () => {
    assert.equal(currentRateDaysPerSec("inner", 35), PRESET_META.inner.defaultRate);
    assert.equal(currentRateDaysPerSec("hohmann", 70), PRESET_META.hohmann.defaultRate * 2);
    assert.ok(currentRateDaysPerSec("inner", 0) > 0);
    assert.equal(currentRateDaysPerSec("unknown", "bad"), PRESET_META.inner.defaultRate);
  });
});

describe("formatRateLabel", () => {
  // Switches cleanly from days per second to years per second above 730 days per second.
  it("formats slow rates in days per second and fast rates in years per second", () => {
    assert.equal(formatRateLabel(18), "18 d/s");
    assert.equal(formatRateLabel(360), "360 d/s");
    assert.equal(formatRateLabel(730.5), "2.0 yr/s");
    assert.equal(formatRateLabel(14610), "40.0 yr/s");
  });
});
