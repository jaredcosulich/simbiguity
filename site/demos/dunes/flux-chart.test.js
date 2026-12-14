import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { computeFluxChartLayout, drawFluxChart } from "./flux-chart.js";

const SAMPLE = {
  is_snow: false,
  saltating: true,
  u_star: 0.48,
  u_star_t: 0.23,
  flux_kg_m_s: 0.0248,
  curve_u: [0.0, 0.2, 0.4, 0.6, 0.8],
  curve_q_active: [0.0, 0.0, 0.0144, 0.0486, 0.115],
  curve_q_sand: [0.0, 0.0, 0.0144, 0.0486, 0.115],
  curve_q_snow: [0.0, 0.0021, 0.0168, 0.0567, 0.134],
};

describe("computeFluxChartLayout", () => {
  // Projects higher friction velocity rightward and higher flux upward within canvas bounds.
  it("projects flux curves threshold marker and operating point into canvas coordinates", () => {
    const layout = computeFluxChartLayout(SAMPLE, 300, 185);
    assert.equal(layout.series.active.length, 5);
    assert.equal(layout.series.sand.length, 5);
    assert.equal(layout.series.snow.length, 5);

    // Higher u* maps to larger x, higher flux maps to smaller y (top of canvas).
    assert.ok(layout.series.active[4].x > layout.series.active[0].x);
    assert.ok(layout.series.active[4].y < layout.series.active[0].y);
    assert.ok(layout.thresholdX > layout.pad.left);
    assert.ok(layout.operatingPoint.x > layout.thresholdX);
  });

  // Handles missing or empty curve arrays safely without NaN coordinates.
  it("handles empty or missing readout curves safely", () => {
    const layout = computeFluxChartLayout({}, 260, 160);
    assert.equal(layout.series.active.length, 0);
    assert.ok(Number.isFinite(layout.maxU) && layout.maxU >= 0.8);
    assert.ok(Number.isFinite(layout.maxQ) && layout.maxQ > 0);
    assert.ok(Number.isFinite(layout.thresholdX));
  });
});

describe("drawFluxChart", () => {
  // Draws gridlines, threshold line, reference and active curves, operating dot, and legend for both sand and snow.
  it("renders curves threshold line operating point and legend onto 2D canvas", () => {
    const makeCtx = () => {
      const state = { strokes: 0, arcs: 0, texts: [] };
      const ctx = {
        clearRect() {},
        fillRect() {},
        strokeRect() {},
        beginPath() {},
        moveTo() {},
        lineTo() {},
        arc() { state.arcs += 1; },
        fill() {},
        stroke() { state.strokes += 1; },
        save() {},
        restore() {},
        setLineDash() {},
        fillText(t) { state.texts.push(t); },
      };
      return { ctx, state };
    };

    // Null guard returns cleanly.
    drawFluxChart(null, SAMPLE);
    drawFluxChart({ getContext: () => null }, SAMPLE);

    const sandRun = makeCtx();
    drawFluxChart({ width: 300, height: 185, getContext: () => sandRun.ctx }, SAMPLE);
    assert.ok(sandRun.state.strokes >= 10);
    assert.equal(sandRun.state.arcs, 1);
    assert.ok(sandRun.state.texts.includes("Active"));
    assert.ok(sandRun.state.texts.includes("Snow"));
    assert.ok(sandRun.state.texts.some((t) => t.startsWith("u*t=0.23")));

    const snowRun = makeCtx();
    drawFluxChart(
      { width: 300, height: 185, getContext: () => snowRun.ctx },
      { ...SAMPLE, is_snow: true, saltating: false, u_star: 0.12, u_star_t: 0.16, flux_kg_m_s: 0 },
    );
    assert.equal(snowRun.state.arcs, 1);
    assert.ok(snowRun.state.texts.includes("Sand"));
  });
});
