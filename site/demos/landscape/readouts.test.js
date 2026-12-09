import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { formatHour, readoutText, writeReadouts } from "./readouts.js";

describe("formatHour", () => {
  // Formats whole solar hours as zero-padded HH:MM clock strings.
  it("formats whole hours with zero padding", () => {
    assert.equal(formatHour(6.0), "06:00");
    assert.equal(formatHour(12.0), "12:00");
  });

  // Converts fractional hours into rounded minutes including sunset 17.75.
  it("formats fractional hours as minutes", () => {
    assert.equal(formatHour(17.75), "17:45");
    assert.equal(formatHour(6.3), "06:18");
  });

  // Wraps 24:00 cleanly back to 00:00.
  it("wraps midnight hours cleanly", () => {
    assert.equal(formatHour(24.0), "00:00");
  });
});

describe("readoutText", () => {
  // Formats eye position, elevation, sun angle, aerial transmittance, clipmap and instances.
  it("formats all landscape readout lines", () => {
    const text = readoutText({
      eye: { x: 12.4, y: 60.25, z: -45.8 },
      groundY: 58.6,
      hour: 12.0,
      sunElevationDeg: 44.8,
      turbidity: 2.0,
      transmittance10kmG: 0.874,
      transmittance4km: [0.952, 0.901, 0.784],
      clipmapRings: 7,
      clipmapVertices: 16807,
      lod0Count: 42,
      lodCoarseCount: 185,
      impostorCount: 1420,
    });
    assert.equal(text["r-pos"], "12 m, -46 m");
    assert.equal(text["r-alt"], "60.3 m (ground 58.6 m)");
    assert.equal(text["r-sun"], "12:00 (44.8°)");
    assert.equal(text["r-t4"], "R 95.2% · G 90.1% · B 78.4%");
    assert.equal(text["r-t10"], "87.4%");
    assert.equal(text["r-clipmap"], "7 rings · 16,807 verts");
    assert.equal(text["r-inst"], "42 near · 185 mid · 1420 impostors");
  });

  // Formats zero instances cleanly for the empty flat world.
  it("formats zero instances in an empty world", () => {
    const text = readoutText({
      eye: { x: 0, y: 1.7, z: 0 },
      groundY: 0,
      hour: 17.75,
      sunElevationDeg: 3.2,
      turbidity: 2.0,
      transmittance10kmG: 0.88,
      transmittance4km: [0.96, 0.91, 0.8],
      clipmapRings: 7,
      clipmapVertices: 16807,
      lod0Count: 0,
      lodCoarseCount: 0,
      impostorCount: 0,
    });
    assert.equal(text["r-inst"], "0 near · 0 mid · 0 impostors");
    assert.equal(text["r-sun"], "17:45 (3.2°)");
  });
});

describe("writeReadouts", () => {
  // Writes each formatted readout string into its matching DOM element and skips missing ids.
  it("updates present DOM elements and skips absent ids", () => {
    const els = { "r-pos": { textContent: "" }, "r-sun": { textContent: "" } };
    const doc = { getElementById: (id) => els[id] ?? null };
    writeReadouts(doc, { "r-pos": "0 m, 0 m", "r-sun": "12:00 (45.0°)", "r-missing": "ignored" });
    assert.equal(els["r-pos"].textContent, "0 m, 0 m");
    assert.equal(els["r-sun"].textContent, "12:00 (45.0°)");
  });
});
