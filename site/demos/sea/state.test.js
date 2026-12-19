import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { PRESETS, beaufortLabel, formatHour, stateFromHash } from "./state.js";

describe("beaufortLabel", () => {
  // Maps calm through gale wind speeds onto the expected Beaufort force descriptors.
  it("classifies calm, moderate and gale wind speeds on the Beaufort scale", () => {
    assert.equal(beaufortLabel(1.0), "Force 1 (Light air)");
    assert.equal(beaufortLabel(3.2), "Force 2 (Light breeze)");
    assert.equal(beaufortLabel(5.0), "Force 3 (Gentle breeze)");
    assert.equal(beaufortLabel(7.0), "Force 4 (Moderate breeze)");
    assert.equal(beaufortLabel(9.0), "Force 5 (Fresh breeze)");
    assert.equal(beaufortLabel(12.0), "Force 6 (Strong breeze)");
    assert.equal(beaufortLabel(15.8), "Force 7 (Near gale)");
    assert.equal(beaufortLabel(19.0), "Force 8 (Gale)");
  });
});

describe("formatHour", () => {
  // Formats decimal solar hours as zero-padded HH:MM and clamps out-of-range inputs.
  it("formats decimal hours as zero-padded clock strings and clamps bounds", () => {
    assert.equal(formatHour(5.5), "05:30");
    assert.equal(formatHour(18.85), "18:51");
    assert.equal(formatHour(-3), "00:00");
    assert.equal(formatHour(28), "23:59");
  });
});

describe("stateFromHash", () => {
  // Empty or unknown hash falls back to the Sunset buoy preset with live time.
  it("defaults to the buoy preset when hash is empty or unknown", () => {
    const s = stateFromHash("");
    assert.equal(s.preset, "buoy");
    assert.equal(s.wind, PRESETS.buoy.wind);
    assert.equal(s.fixedTime, null);
    assert.equal(s.weatherWind, false);

    const unknown = stateFromHash("#preset=nonexistent");
    assert.equal(unknown.preset, "buoy");
  });

  // Named presets and explicit numeric overrides are parsed and clamped to safe bounds.
  it("applies preset defaults, clamps overrides and parses flags", () => {
    const s = stateFromHash("#preset=lake&wind=99&depth=0.1&fetch=50&hour=30&t=4.5&weather=1&nofloat=1");
    assert.equal(s.preset, "lake");
    assert.equal(s.wind, 20.0);
    assert.equal(s.depth, 1.0);
    assert.equal(s.fetch, 500);
    assert.equal(s.hour, 19.5);
    assert.equal(s.fixedTime, 4.5);
    assert.equal(s.weatherWind, true);
    assert.equal(s.noFloat, true);
  });

  // Non-numeric overrides fall back cleanly to the preset's defaults.
  it("ignores non-numeric hash values and keeps preset defaults", () => {
    const s = stateFromHash("#preset=gale&wind=abc&depth=&t=notanumber");
    assert.equal(s.preset, "gale");
    assert.equal(s.wind, PRESETS.gale.wind);
    assert.equal(s.depth, PRESETS.gale.depth);
    assert.equal(s.fixedTime, null);
  });

  // Parses simMode, gpuRes, and compare flags with safe defaults for invalid values.
  it("parses GPU compute simulation mode resolution and compare hash flags", () => {
    const cmp = stateFromHash("#preset=buoy&sim=gpu&res=512&compare=1");
    assert.equal(cmp.simMode, "gpu");
    assert.equal(cmp.gpuRes, 512);
    assert.equal(cmp.compare, true);

    const cpu = stateFromHash("#sim=cpu&res=999");
    assert.equal(cpu.simMode, "cpu");
    assert.equal(cpu.gpuRes, 1024);
    assert.equal(cpu.compare, false);
  });

  // Exposes calm sunset, backlit crests, and turquoise shore presets and clamps shore hash overrides.
  it("parses new sea presets and clamps coastal shore slope and position", () => {
    const calm = stateFromHash("#preset=sunset-calm&t=4.5");
    assert.equal(calm.preset, "sunset-calm");
    assert.equal(calm.wind, PRESETS["sunset-calm"].wind);
    assert.equal(calm.shoreSlope, 0.0);

    const crests = stateFromHash("#preset=crests&t=5.5");
    assert.equal(crests.preset, "crests");
    assert.equal(crests.wind, PRESETS.crests.wind);

    const shore = stateFromHash("#preset=shore&t=4.5");
    assert.equal(shore.preset, "shore");
    assert.ok(shore.shoreSlope > 0.05);
    assert.equal(shore.shoreZ, PRESETS.shore.shoreZ);

    const clamped = stateFromHash("#preset=shore&shore=2.0&shorez=-200");
    assert.equal(clamped.shoreSlope, 0.4);
    assert.equal(clamped.shoreZ, -80.0);
  });
});
