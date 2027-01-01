import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  SOURCE_IDS,
  SOURCE_PRESETS,
  formatClockReadout,
  formatDropReadout,
  formatWaveReadout,
  normalizeSource,
} from "./source-presets.js";

describe("SOURCE_PRESETS", () => {
  // All five simulation sound sources are registered in display order with valid kinds and positive power.
  it("lists all five simulation sound source presets", () => {
    assert.deepEqual(SOURCE_IDS, ["clock", "string", "piano", "open-pipe", "stopped-pipe"]);
    for (const id of SOURCE_IDS) {
      const preset = SOURCE_PRESETS[id];
      assert.equal(preset.id, id);
      assert.ok(preset.powerDb > 0);
      assert.ok(preset.gainScale > 0);
    }
  });
});

describe("normalizeSource", () => {
  // Known source ids pass through unchanged.
  it("preserves valid source ids", () => {
    assert.equal(normalizeSource("clock"), "clock");
    assert.equal(normalizeSource("string"), "string");
    assert.equal(normalizeSource("piano"), "piano");
    assert.equal(normalizeSource("open-pipe"), "open-pipe");
    assert.equal(normalizeSource("stopped-pipe"), "stopped-pipe");
  });

  // Unknown, empty, null, or prototype-property names fall back safely to clock.
  it("falls back to clock for unknown or empty values", () => {
    assert.equal(normalizeSource(""), "clock");
    assert.equal(normalizeSource(null), "clock");
    assert.equal(normalizeSource(undefined), "clock");
    assert.equal(normalizeSource("flute"), "clock");
    assert.equal(normalizeSource("toString"), "clock");
  });
});

describe("formatWaveReadout", () => {
  // Measured fundamental frequency is preferred when positive and finite.
  it("formats measured fundamental pitch and sample count", () => {
    const text = formatWaveReadout({
      label: "Guitar string 110 Hz (waves)",
      fundamentalHz: 110.24,
      predictedHz: 110.0,
      sampleCount: 88200,
    });
    assert.equal(text, "Guitar string 110 Hz (waves) · 110.2 Hz (88,200 samples)");
  });

  // Falls back to predicted resonance when measured fundamental is zero or NaN.
  it("falls back to predicted pitch when measured fundamental is unavailable", () => {
    const text = formatWaveReadout({
      label: "Open organ pipe (waves)",
      fundamentalHz: 0,
      predictedHz: 263.84,
      sampleCount: 44100,
    });
    assert.equal(text, "Open organ pipe (waves) · 263.8 Hz (44,100 samples)");
  });

  // Handles non-finite pitch and sample count gracefully without throwing.
  it("handles non-finite pitch and count gracefully", () => {
    const text = formatWaveReadout({
      label: "Test wave",
      fundamentalHz: Number.NaN,
      predictedHz: Number.NaN,
      sampleCount: Number.NaN,
    });
    assert.equal(text, "Test wave · – Hz (0 samples)");
  });
});

describe("formatClockReadout", () => {
  // Formats measured pendulum length, beat interval, and cumulative ticks.
  it("formats measured length beat interval and tick count", () => {
    const text = formatClockReadout({ lengthM: 0.9936, intervalS: 1.0012, totalTicks: 4 });
    assert.equal(text, "Pendulum escapement (L = 0.994 m, 1.001 s beat, 4 ticks)");
  });

  // Uses nominal 1.000 s beat and default length when interval or length is absent.
  it("uses nominal beat and default length before the first measured interval", () => {
    const text = formatClockReadout({ lengthM: 0, intervalS: 0, totalTicks: 1 });
    assert.equal(text, "Pendulum escapement (L = 0.994 m, 1.000 s nominal, 1 ticks)");
  });

  // Handles non-finite numeric fields safely.
  it("sanitizes non-finite clock fields", () => {
    const text = formatClockReadout({ lengthM: Number.NaN, intervalS: Number.NaN, totalTicks: Number.NaN });
    assert.equal(text, "Pendulum escapement (L = 0.994 m, 1.000 s nominal, 0 ticks)");
  });
});

describe("formatDropReadout", () => {
  // Returns a clear placeholder when drop is missing or recorded zero impacts.
  it("reports no impacts when drop is null or empty", () => {
    assert.equal(formatDropReadout(null), "no impacts recorded");
    assert.equal(formatDropReadout({ impactCount: 0, peakImpulse: 0, peakSpeed: 0 }), "no impacts recorded");
  });

  // Formats singular impact without a trailing floor suffix when no floor label is given.
  it("formats a single impact without floor label", () => {
    const text = formatDropReadout({ impactCount: 1, peakImpulse: 4.125, peakSpeed: 3.94 });
    assert.equal(text, "1 rigid-body impact · peak 4.13 N·s (3.9 m/s)");
  });

  // Formats multiple bounces with the listener room floor material label appended.
  it("formats multiple impacts with room floor label", () => {
    const text = formatDropReadout({ impactCount: 3, peakImpulse: 5.4, peakSpeed: 4.43 }, "wool carpet");
    assert.equal(text, "3 rigid-body impacts · peak 5.40 N·s (4.4 m/s) onto wool carpet");
  });
});
