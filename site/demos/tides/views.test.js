import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { MONTH_EPOCH } from "./state.js";
import { prepareCanvas } from "./canvas-utils.js";
import { drawOrbitBulgeView } from "./orbit-bulge-view.js";
import { drawHarbourWallView } from "./harbour-wall-view.js";
import {
  drawCoastComparisonChart,
  drawLatitudeComparisonChart,
  drawMonthTideChart,
} from "./tide-chart-view.js";
import {
  buildTideTableRows,
  renderConstituentBars,
  renderTideTable,
  upcomingExtrema,
} from "./tide-table-view.js";

function mockCanvas() {
  const ops = [];
  const grad = { addColorStop() {} };
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "",
    setTransform() {},
    save() {},
    restore() {},
    setLineDash() {},
    createLinearGradient: () => grad,
    createRadialGradient: () => grad,
    fillRect(...a) {
      ops.push(["fillRect", a]);
    },
    strokeRect(...a) {
      ops.push(["strokeRect", a]);
    },
    beginPath() {},
    closePath() {},
    moveTo() {},
    lineTo() {},
    arc(...a) {
      ops.push(["arc", a]);
    },
    fill() {
      ops.push(["fill"]);
    },
    stroke() {
      ops.push(["stroke"]);
    },
    fillText(text) {
      ops.push(["text", text]);
    },
  };
  return {
    width: 0,
    height: 0,
    getBoundingClientRect: () => ({ width: 540, height: 290 }),
    getContext: () => ctx,
    ops,
  };
}

const SAMPLE_RING = {
  elongationDeg: 180,
  moonSubLonDeg: 0,
  sunSubLonDeg: 180,
  moonDecDeg: 0.5,
  sunDecDeg: -2.0,
  equatorRangeM: 0.78,
  latitudeRangeM: 0.19,
  points: [
    { lonDeg: -180, lunarM: 0.1, solarM: 0.05, totalM: 0.15, equatorTotalM: 0.5 },
    { lonDeg: -90, lunarM: -0.05, solarM: -0.02, totalM: -0.07, equatorTotalM: -0.25 },
    { lonDeg: 0, lunarM: 0.1, solarM: 0.05, totalM: 0.15, equatorTotalM: 0.5 },
    { lonDeg: 90, lunarM: -0.05, solarM: -0.02, totalM: -0.07, equatorTotalM: -0.25 },
  ],
};

const SAMPLE_SNAP = {
  currentHeightM: 2.75,
  datumOffsetM: 1.563,
  formNumber: 0.16,
  elongationDeg: 180,
  curve: [
    { hours: 0, heightM: 0.2 },
    { hours: 6, heightM: 3.2 },
    { hours: 12, heightM: 0.1 },
    { hours: 24, heightM: 3.3 },
  ],
  extrema: [
    { kind: "low", hours: 0.5, heightM: 0.2 },
    { kind: "high", hours: 6.2, heightM: 3.2 },
    { kind: "low", hours: 12.4, heightM: 0.1 },
    { kind: "high", hours: 18.6, heightM: 3.3 },
  ],
  lunarDays: [
    { hours: 0, elongationDeg: 179 },
    { hours: 24, elongationDeg: 191 },
  ],
};

describe("visual view components", () => {
  // Resizes canvas backing pixels and resets 2D transform cleanly via prepareCanvas.
  it("prepares canvas backing buffer dimensions and 2d context", () => {
    const canvas = mockCanvas();
    const { ctx, width, height } = prepareCanvas(canvas, 500, 260);
    assert.ok(ctx);
    assert.equal(width, 540);
    assert.equal(height, 290);
    assert.equal(canvas.width, 540);
    assert.equal(canvas.height, 290);
  });

  // Renders Earth-Moon-Sun orbital bulge diagram with optional high-latitude overlay.
  it("draws orbit bulge view with equator and latitude legends", () => {
    const canvas = mockCanvas();
    drawOrbitBulgeView(canvas, SAMPLE_RING, { compareLatitude: 65, observerLonDeg: -71 });
    const texts = canvas.ops.filter((o) => o[0] === "text").map((o) => o[1]);
    assert.ok(texts.includes("Earth"));
    assert.ok(texts.includes("Moon"));
    assert.ok(texts.includes("Sun"));
    assert.ok(texts.some((t) => t.includes("65° N")));
  });

  // Renders harbour wall tide staff gauge with MSL and current MLLW readout.
  it("draws harbour wall view with current height and datum labels", () => {
    const canvas = mockCanvas();
    drawHarbourWallView(canvas, SAMPLE_SNAP, { stationLabel: "Boston, MA" });
    const texts = canvas.ops.filter((o) => o[0] === "text").map((o) => o[1]);
    assert.ok(texts.some((t) => t.includes("2.75 m MLLW")));
    assert.ok(texts.some((t) => t.includes("MSL")));
  });

  // Renders monthly harmonic chart, latitude comparison chart, and three-coast chart.
  it("draws month latitude and coast comparison charts", () => {
    const c1 = mockCanvas();
    drawMonthTideChart(c1, SAMPLE_SNAP, 6);
    assert.ok(c1.ops.some((o) => o[0] === "stroke"));

    const c2 = mockCanvas();
    drawLatitudeComparisonChart(c2, SAMPLE_RING, 65);
    const t2 = c2.ops.filter((o) => o[0] === "text").map((o) => o[1]);
    assert.ok(t2.some((t) => t.includes("65° N")));

    const c3 = mockCanvas();
    drawCoastComparisonChart(c3, {
      boston: SAMPLE_SNAP,
      sanFrancisco: SAMPLE_SNAP,
      pensacola: SAMPLE_SNAP,
    });
    const t3 = c3.ops.filter((o) => o[0] === "text").map((o) => o[1]);
    assert.ok(t3.some((t) => t.includes("Boston")));
    assert.ok(t3.some((t) => t.includes("Pensacola")));
  });

  // Builds upcoming high/low rows and renders HTML table and constituent bars.
  it("renders tide schedule table and harmonic constituent bars", () => {
    const next = upcomingExtrema(SAMPLE_SNAP.extrema, 5.0, 2);
    assert.equal(next.length, 2);
    assert.equal(next[0].kind, "high");

    const rows = buildTideTableRows(SAMPLE_SNAP.extrema, MONTH_EPOCH, 5.0, 2);
    assert.equal(rows[0].kind, "High");
    assert.equal(rows[0].height, "3.20 m");

    const tbody = { innerHTML: "" };
    renderTideTable(tbody, SAMPLE_SNAP.extrema, MONTH_EPOCH, 5.0);
    assert.ok(tbody.innerHTML.includes("pill-high"));
    assert.ok(tbody.innerHTML.includes("3.20 m"));

    const bars = { innerHTML: "" };
    renderConstituentBars(bars, [
      { code: "M2", periodHours: 12.4206, amplitudeM: 1.367, phaseDeg: 108.9 },
      { code: "K1", periodHours: 23.9345, amplitudeM: 0.141, phaseDeg: 200.6 },
    ]);
    assert.ok(bars.innerHTML.includes("bar-semidiurnal"));
    assert.ok(bars.innerHTML.includes("bar-diurnal"));
  });
});
