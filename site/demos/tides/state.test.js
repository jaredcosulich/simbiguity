import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  BULGE_EPOCH,
  MONTH_EPOCH,
  applyPreset,
  clampNumber,
  classifyFormNumber,
  classifySpringNeap,
  dateFromHourOffset,
  defaultState,
  formatHash,
  parseHash,
} from "./state.js";

describe("parseHash and formatHash", () => {
  // Returns default Boston spring-tide month view on empty hash.
  it("returns default state for empty hash", () => {
    const s = parseHash("");
    assert.deepEqual(s, defaultState());
  });

  // Parses panel, preset, station, hour, day, and latitude from URL hash with clamping.
  it("parses panels presets stations and clamped parameters", () => {
    const bulges = parseHash("#panel=bulges&lat=70&hour=18");
    assert.equal(bulges.panel, "bulges");
    assert.equal(bulges.latitude, 70);
    assert.equal(bulges.hour, 18);

    const clamped = parseHash("#panel=bulges&lat=120&hour=-10&station=pensacola");
    assert.equal(clamped.latitude, 85);
    assert.equal(clamped.hour, 0);
    assert.equal(clamped.station, "pensacola");

    const fromDay = parseHash("#panel=month&day=10");
    assert.equal(fromDay.hour, 240);
  });

  // Round-trips state through formatHash and parseHash cleanly.
  it("round-trips state across all three panels", () => {
    for (const s of [
      { panel: "month", preset: "neap-quarter", station: "san-francisco", hour: 414, latitude: 42 },
      { panel: "bulges", preset: "equator-vs-polar", station: "boston", hour: 12, latitude: 65 },
      { panel: "coasts", preset: "coast-compare", station: "boston", hour: 120, latitude: 42 },
    ]) {
      const parsed = parseHash(formatHash(s));
      assert.equal(parsed.panel, s.panel);
      assert.equal(parsed.preset, s.preset);
      assert.equal(parsed.hour, s.hour);
    }
  });
});

describe("applyPreset and helpers", () => {
  // Applies named presets and preserves current state when preset key is unknown.
  it("applies valid presets and ignores unknown keys", () => {
    const start = defaultState();
    const neap = applyPreset(start, "neap-quarter");
    assert.equal(neap.panel, "month");
    assert.equal(neap.hour, 414);

    const same = applyPreset(neap, "nonexistent");
    assert.deepEqual(same, neap);
  });

  // Clamps finite numbers and falls back on NaN or Infinity.
  it("clamps numbers and rejects non-finite inputs", () => {
    assert.equal(clampNumber(50, 0, 85, 10), 50);
    assert.equal(clampNumber(-5, 0, 85, 10), 0);
    assert.equal(clampNumber(Number.NaN, 0, 85, 10), 10);
  });

  // Converts hour offsets accurately across month boundaries in UTC.
  it("converts hour offsets from epoch into UTC dates", () => {
    const dt = dateFromHourOffset(MONTH_EPOCH, 24 * 10 + 15.5);
    assert.equal(dt.year, 2025);
    assert.equal(dt.month, 7);
    assert.equal(dt.day, 11);
    assert.ok(Math.abs(dt.hours - 15.5) < 1e-6);

    const eq = dateFromHourOffset(BULGE_EPOCH, 12);
    assert.equal(eq.month, 3);
    assert.equal(eq.day, 14);
    assert.equal(eq.hours, 12);
  });

  // Classifies lunar elongation into New, Quarter, Full and spring or neap regimes.
  it("classifies spring and neap regimes from lunar elongation", () => {
    assert.equal(classifySpringNeap(2).regime, "Spring tide");
    assert.equal(classifySpringNeap(2).phaseName, "New Moon");
    assert.equal(classifySpringNeap(182).regime, "Spring tide");
    assert.equal(classifySpringNeap(182).phaseName, "Full Moon");
    assert.equal(classifySpringNeap(90).regime, "Neap tide");
    assert.equal(classifySpringNeap(90).phaseName, "First Quarter");
    assert.equal(classifySpringNeap(270).regime, "Neap tide");
    assert.equal(classifySpringNeap(45).regime, "Mid-cycle");
  });

  // Classifies Courtier form numbers across all four tidal regimes.
  it("classifies courtier form number across tidal regimes", () => {
    assert.equal(classifyFormNumber(0.16), "Semidiurnal");
    assert.equal(classifyFormNumber(0.84), "Mixed semidiurnal");
    assert.equal(classifyFormNumber(2.1), "Mixed diurnal");
    assert.equal(classifyFormNumber(8.9), "Diurnal");
  });
});
