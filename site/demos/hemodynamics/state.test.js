import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  buildNeuralDrive,
  COMPLIANT_COMPLIANCE,
  defaultState,
  findPeakAndUndershoot,
  formatHash,
  parseHash,
  PRESETS,
  STIFF_COMPLIANCE,
  TIMELINE_DT_S,
  TIMELINE_DURATION_S,
  toggleEventAtTime,
} from "./state.js";

describe("defaultState", () => {
  // Single preset starts in events mode with one event at 4 s and compliant artery.
  it("builds default single preset state", () => {
    const s = defaultState("single");
    assert.equal(s.preset, "single");
    assert.equal(s.mode, "events");
    assert.deepEqual(s.events, [4.0]);
    assert.equal(s.compliance, COMPLIANT_COMPLIANCE);
    assert.equal(s.showDeconvolution, false);
  });

  // Unknown preset ids fall back safely to the single preset and clone the events array.
  it("falls back to single preset and clones events", () => {
    const a = defaultState("nonexistent");
    const b = defaultState("single");
    a.events.push(12.0);
    assert.equal(a.preset, "single");
    assert.deepEqual(b.events, [4.0]);
  });

  // Every defined preset supplies complete metadata and valid physical defaults.
  it("defines valid metadata for all five presets", () => {
    for (const key of ["single", "pair-1s", "pair-10s", "block", "stiff-artery"]) {
      const p = PRESETS[key];
      assert.ok(p.label.length > 0);
      assert.ok(p.summary.length > 0);
      assert.ok(p.compliance > 0);
      assert.ok(p.resistance > 0);
    }
    assert.equal(PRESETS["stiff-artery"].compliance, STIFF_COMPLIANCE);
  });
});

describe("parseHash", () => {
  // Empty or whitespace hash returns the default single preset state.
  it("returns default state for empty hash", () => {
    assert.deepEqual(parseHash(""), defaultState("single"));
    assert.deepEqual(parseHash("   "), defaultState("single"));
  });

  // Explicit preset, custom events, arterial parameters and deconv flag are parsed.
  it("parses preset events compliance resistance and deconv flag", () => {
    const s = parseHash("#preset=pair-10s&events=12,3.5,8&compliance=0.72&resistance=1.25&deconv=1");
    assert.equal(s.preset, "pair-10s");
    assert.equal(s.mode, "events");
    assert.deepEqual(s.events, [3.5, 8, 12]);
    assert.equal(s.compliance, 0.72);
    assert.equal(s.resistance, 1.25);
    assert.equal(s.showDeconvolution, true);
  });

  // Out-of-range numeric values clamp to valid bounds and invalid events are filtered.
  it("clamps extremes and filters invalid events", () => {
    const s = parseHash("#preset=block&events=-2,abc,5,999&compliance=99&resistance=0.01&restingVolumeMl=500");
    assert.equal(s.preset, "block");
    assert.equal(s.mode, "events");
    assert.deepEqual(s.events, [5]);
    assert.equal(s.compliance, 2.5);
    assert.equal(s.resistance, 0.6);
    assert.equal(s.restingVolumeMl, 150);
  });

  // Explicit block mode is preserved even when events parameter is absent.
  it("preserves sustained block mode and clamps block timing", () => {
    const s = parseHash("#preset=block&blockStart=30&blockDuration=0.2");
    assert.equal(s.mode, "block");
    assert.equal(s.blockStart, 24);
    assert.equal(s.blockDuration, 1);
  });
});

describe("formatHash", () => {
  // Unmodified preset serialises to a compact preset-only hash that round-trips.
  it("serialises clean preset state compactly", () => {
    const s = defaultState("stiff-artery");
    const h = formatHash(s);
    assert.equal(h, "#preset=stiff-artery");
    assert.deepEqual(parseHash(h), s);
  });

  // Modified events, compliance, resistance and deconvolution flag survive round-trip.
  it("serialises overrides and round trips cleanly", () => {
    const s = {
      ...defaultState("single"),
      events: [3.0, 9.5],
      compliance: 0.85,
      resistance: 1.3,
      showDeconvolution: true,
    };
    const h = formatHash(s);
    assert.ok(h.includes("events=3.0,9.5"));
    assert.ok(h.includes("compliance=0.85"));
    assert.ok(h.includes("resistance=1.30"));
    assert.ok(h.includes("deconv=1"));
    assert.deepEqual(parseHash(h), s);
  });

  // Mode override from block to events is written explicitly into the hash.
  it("writes mode when switching away from preset mode", () => {
    const s = { ...defaultState("block"), mode: "events", events: [6.0] };
    const h = formatHash(s);
    assert.ok(h.includes("mode=events"));
    assert.equal(parseHash(h).mode, "events");
  });
});

describe("toggleEventAtTime", () => {
  // Clicking far from existing events inserts a half-second snapped timestamp sorted ascending.
  it("inserts snapped event in sorted order", () => {
    const next = toggleEventAtTime([10.0], 4.2);
    assert.deepEqual(next, [4.0, 10.0]);
  });

  // Clicking within the snap window removes the existing nearby event.
  it("removes existing event within snap window", () => {
    const next = toggleEventAtTime([4.0, 10.0], 4.4);
    assert.deepEqual(next, [10.0]);
  });

  // Extreme click positions clamp safely inside the visible timeline track.
  it("clamps inserted events inside timeline bounds", () => {
    assert.deepEqual(toggleEventAtTime([], -5.0), [0.5]);
    assert.deepEqual(toggleEventAtTime([], 99.0), [TIMELINE_DURATION_S - 2.0]);
  });
});

describe("buildNeuralDrive", () => {
  // Brief events produce 0.5 s bursts with integrated area 0.5 per event.
  it("builds burst pulses for event mode", () => {
    const s = defaultState("single");
    const u = buildNeuralDrive(s, 10.0, 0.1);
    assert.equal(u.length, 101);
    assert.equal(u[0], 0);
    assert.equal(u[40], 1.0);
    assert.equal(u[44], 1.0);
    assert.equal(u[45], 0);
  });

  // Sustained block mode drives constant 0.205 amplitude across the block window.
  it("builds sustained plateau for block mode", () => {
    const s = defaultState("block");
    const u = buildNeuralDrive(s, TIMELINE_DURATION_S, TIMELINE_DT_S);
    const beforeIdx = Math.round(3.5 / TIMELINE_DT_S);
    const midIdx = Math.round(10.0 / TIMELINE_DT_S);
    const afterIdx = Math.round(18.0 / TIMELINE_DT_S);
    assert.equal(u[beforeIdx], 0);
    assert.equal(u[midIdx], 0.205);
    assert.equal(u[afterIdx], 0);
  });

  // Empty event list yields an all-zero neural drive array.
  it("returns zeros when no events are placed", () => {
    const s = { ...defaultState("single"), events: [] };
    const u = buildNeuralDrive(s, 5.0, 0.5);
    assert.ok(u.every((v) => v === 0));
  });
});

describe("findPeakAndUndershoot", () => {
  // Finds the global peak and the lowest post-peak undershoot with timestamps.
  it("locates peak and post peak undershoot timestamps", () => {
    const series = [0, 0.2, 0.9, 0.4, -0.1, -0.3, -0.05, 0];
    const res = findPeakAndUndershoot(series, 0.5);
    assert.equal(res.peakTime, 1.0);
    assert.equal(res.peakVal, 0.9);
    assert.equal(res.troughTime, 2.5);
    assert.equal(res.troughVal, -0.3);
  });

  // Empty or nullish series returns zeroed metrics without throwing.
  it("handles empty or nullish series safely", () => {
    assert.deepEqual(findPeakAndUndershoot([], 0.1), {
      peakTime: 0,
      peakVal: 0,
      troughTime: 0,
      troughVal: 0,
    });
    assert.deepEqual(findPeakAndUndershoot(null, 0.1), {
      peakTime: 0,
      peakVal: 0,
      troughTime: 0,
      troughVal: 0,
    });
  });

  // Pre-peak negative values are ignored when searching for the post-peak undershoot.
  it("ignores negative dips that occur before the peak", () => {
    const series = [-0.5, 0.1, 1.0, 0.2, -0.1];
    const res = findPeakAndUndershoot(series, 1.0);
    assert.equal(res.peakTime, 2.0);
    assert.equal(res.troughTime, 4.0);
    assert.equal(res.troughVal, -0.1);
  });
});
