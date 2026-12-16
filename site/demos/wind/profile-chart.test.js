import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { computeProfileLayout, drawProfileChart } from "./profile-chart.js";

const SAMPLE = {
  scene: "ridge",
  profile_z: [0.5, 10, 50, 120],
  profile_center: [4.0, 13.5, 16.2, 18.0],
  profile_downwind: [2.0, 7.2, 11.5, 15.0],
  profile_log_law: [3.2, 10.0, 13.8, 16.0],
};

describe("computeProfileLayout", () => {
  // Maps higher speeds rightward and higher altitudes upward within plot bounds.
  it("projects vertical speed profiles into canvas coordinates", () => {
    const layout = computeProfileLayout(SAMPLE, 320, 200);
    assert.equal(layout.series.center.length, 4);
    assert.equal(layout.series.downwind.length, 4);
    assert.equal(layout.series.logLaw.length, 4);

    // Higher z maps to smaller y (top of canvas).
    assert.ok(layout.series.center[3].y < layout.series.center[0].y);
    // Higher speed maps to larger x (right of canvas).
    assert.ok(layout.series.center[3].x > layout.series.center[0].x);
    // Crest speed at 10 m exceeds downwind lee speed.
    assert.ok(layout.series.center[1].x > layout.series.downwind[1].x);
  });

  // Handles missing or empty profile arrays safely without NaN coordinates.
  it("handles empty profile data safely", () => {
    const layout = computeProfileLayout({}, 280, 160);
    assert.equal(layout.series.center.length, 0);
    assert.ok(Number.isFinite(layout.maxU) && layout.maxU >= 4);
  });
});

describe("drawProfileChart", () => {
  // Strokes gridlines, axis box, legend, and all three vertical profile curves.
  it("renders curves and legend onto a 2D canvas context", () => {
    let strokes = 0;
    let labels = [];
    const ctx = {
      clearRect() {},
      fillRect() {},
      strokeRect() {},
      beginPath() {},
      moveTo() {},
      lineTo() {},
      stroke() { strokes += 1; },
      save() {},
      restore() {},
      setLineDash() {},
      fillText(t) { labels.push(t); },
    };
    const canvas = { width: 300, height: 185, getContext: () => ctx };
    drawProfileChart(canvas, SAMPLE);
    assert.ok(strokes >= 8, `expected grid + 3 curves, got ${strokes}`);
    assert.ok(labels.includes("Crest"));
    assert.ok(labels.includes("Lee"));
    assert.ok(labels.includes("Log-law"));
  });
});
