import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  drawChart,
  drawHohmannChart,
  drawKeplerChart,
  drawKozaiChart,
  drawResonanceChart,
  drawShowdownChart,
  drawTrojansChart,
} from "./charts.js";

function makeCanvas() {
  const ops = [];
  const ctx = {
    clearRect: (...a) => ops.push(["clearRect", ...a]),
    fillRect: (...a) => ops.push(["fillRect", ...a]),
    beginPath: () => ops.push(["beginPath"]),
    moveTo: (...a) => ops.push(["moveTo", ...a]),
    lineTo: (...a) => ops.push(["lineTo", ...a]),
    stroke: () => ops.push(["stroke"]),
    fillText: (t) => ops.push(["fillText", t]),
    setLineDash: (d) => ops.push(["setLineDash", d]),
  };
  return { width: 314, height: 196, getContext: () => ctx, ctx, ops };
}

function baseReadouts(preset) {
  return {
    preset,
    mercuryPeriKmS: 58.98,
    mercurySpeedKmS: 47.36,
    mercuryAphKmS: 38.86,
    equalAreaSpread: 1.2e-15,
    hohmannDv1KmS: 2.945,
    hohmannDv2KmS: 2.649,
    hohmannTotalKmS: 5.594,
    hohmannTimeDays: 258.87,
    hohmannRemainingDays: 123.87,
    craftRadiusAu: 1.312,
    craftSpeedKmS: 24.8,
    craftStatus: "Coasting on transfer ellipse",
    trojansBound: 32,
    trojansTotal: 32,
    l1Escaped: 14,
    l1Total: 16,
    jupiterMu: 9.537e-4,
    sunEarthL1Km: 1.4976e6,
    resonanceSeries: [
      [0, 240],
      [10000, 110],
      [20000, 250],
    ],
    showdownSeries: [
      [0, 1e-12, 1e-12, 1e-12],
      [20, 4e-10, 2e-7, 5e-5],
      [40, 5e-10, 2e-7, 2e-4],
    ],
    kozaiPredictedEMax: 0.8381,
    kozaiSeries: [
      [0, 0.01, 65.0],
      [2500, 0.838, 39.2],
      [5000, 0.02, 64.9],
    ],
  };
}

describe("drawChart", () => {
  // Dispatches cleanly across all six presets and safely ignores null canvas or readouts.
  it("draws every preset chart without error and ignores null inputs", () => {
    drawChart(null, null);
    for (const preset of ["inner", "hohmann", "trojans", "resonance", "showdown", "kozai"]) {
      const c = makeCanvas();
      drawChart(c, baseReadouts(preset));
      assert.ok(c.ops.some((o) => o[0] === "fillRect"));
      assert.ok(c.ops.some((o) => o[0] === "fillText"));
    }
  });
});

describe("drawKeplerChart", () => {
  // Plots Mercury perihelion, current, and aphelion speed bars plus the equal-area spread label.
  it("renders Mercury speed bars and 12-wedge equal-area spread", () => {
    const c = makeCanvas();
    drawKeplerChart(c.ctx, c.width, c.height, baseReadouts("inner"));
    const texts = c.ops.filter((o) => o[0] === "fillText").map((o) => o[1]);
    assert.ok(texts.some((t) => t.includes("Perihelion")));
    assert.ok(texts.some((t) => t.includes("equal-area spread")));
  });
});

describe("drawHohmannChart", () => {
  // Plots transit progress bar, delta-v budget split, and spacecraft heliocentric status.
  it("renders transit progress delta-v split and craft status", () => {
    const c = makeCanvas();
    drawHohmannChart(c.ctx, c.width, c.height, baseReadouts("hohmann"));
    const texts = c.ops.filter((o) => o[0] === "fillText").map((o) => o[1]);
    assert.ok(texts.some((t) => t.includes("Transit progress")));
    assert.ok(texts.some((t) => t.includes("5.59 km/s")));
    assert.ok(texts.some((t) => t.includes("Coasting")));
  });
});

describe("drawTrojansChart", () => {
  // Plots bound L4/L5 Trojans vs escaped L1 swarm bars and Routh stability criterion.
  it("renders Trojan bound fraction L1 escape fraction and Routh threshold", () => {
    const c = makeCanvas();
    drawTrojansChart(c.ctx, c.width, c.height, baseReadouts("trojans"));
    const texts = c.ops.filter((o) => o[0] === "fillText").map((o) => o[1]);
    assert.ok(texts.some((t) => t.includes("32/32")));
    assert.ok(texts.some((t) => t.includes("14/16")));
    assert.ok(texts.some((t) => t.includes("0.03852")));
  });
});

describe("drawResonanceChart", () => {
  // Draws 180-degree dashed libration centerline and plots the sampled phi trajectory.
  it("draws 180-degree reference line and resonance libration series", () => {
    const c = makeCanvas();
    drawResonanceChart(c.ctx, c.width, c.height, baseReadouts("resonance"));
    assert.ok(c.ops.some((o) => o[0] === "setLineDash" && o[1].length === 2));
    const texts = c.ops.filter((o) => o[0] === "fillText").map((o) => o[1]);
    assert.ok(texts.some((t) => t === "180°"));
    assert.ok(texts.some((t) => t.includes("20000 yr")));
  });
});

describe("drawShowdownChart", () => {
  // Draws log-scale energy grid and legends for RK4, Leapfrog, and Yoshida4.
  it("draws log10 energy grid and all three integrator curves", () => {
    const c = makeCanvas();
    drawShowdownChart(c.ctx, c.width, c.height, baseReadouts("showdown"));
    const texts = c.ops.filter((o) => o[0] === "fillText").map((o) => o[1]);
    assert.ok(texts.includes("RK4"));
    assert.ok(texts.includes("Leapfrog"));
    assert.ok(texts.includes("Yoshida4"));
  });
});

describe("drawKozaiChart", () => {
  // Plots eccentricity and inclination series with dashed e_max and critical inclination markers.
  it("draws eccentricity inclination curves and predicted peak marker", () => {
    const c = makeCanvas();
    drawKozaiChart(c.ctx, c.width, c.height, baseReadouts("kozai"));
    assert.ok(c.ops.some((o) => o[0] === "setLineDash" && o[1].length === 2));
    const texts = c.ops.filter((o) => o[0] === "fillText").map((o) => o[1]);
    assert.ok(texts.some((t) => t.includes("e_max 0.838")));
    assert.ok(texts.includes("e(t)"));
    assert.ok(texts.includes("i(t)"));
    assert.ok(texts.some((t) => t.includes("5000 yr")));

    const below = makeCanvas();
    drawKozaiChart(below.ctx, below.width, below.height, {
      ...baseReadouts("kozai"),
      kozaiPredictedEMax: 0,
      kozaiSeries: [],
    });
    const belowTexts = below.ops.filter((o) => o[0] === "fillText").map((o) => o[1]);
    assert.ok(!belowTexts.some((t) => t.includes("e_max 0.000")));
  });
});
