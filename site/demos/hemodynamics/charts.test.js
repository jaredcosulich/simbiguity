import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawBalloonChart, drawPolyline, drawPulseChart, prepCanvas } from "./charts.js";
import { drawTimelineChart } from "./timeline-chart.js";
import { defaultState } from "./state.js";

function makeMockCanvas(width = 640, height = 220) {
  const ops = [];
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "",
    lineJoin: "",
    lineCap: "",
    setTransform: (...args) => ops.push(["setTransform", ...args]),
    clearRect: (...args) => ops.push(["clearRect", ...args]),
    fillRect: (...args) => ops.push(["fillRect", ...args]),
    strokeRect: (...args) => ops.push(["strokeRect", ...args]),
    beginPath: () => ops.push(["beginPath"]),
    closePath: () => ops.push(["closePath"]),
    moveTo: (x, y) => ops.push(["moveTo", x, y]),
    lineTo: (x, y) => ops.push(["lineTo", x, y]),
    arc: (...args) => ops.push(["arc", ...args]),
    stroke: () => ops.push(["stroke"]),
    fill: () => ops.push(["fill"]),
    fillText: (text, x, y) => ops.push(["fillText", text, x, y]),
    setLineDash: (dash) => ops.push(["setLineDash", dash]),
    save: () => ops.push(["save"]),
    restore: () => ops.push(["restore"]),
  };
  const canvas = {
    width: 0,
    height: 0,
    getBoundingClientRect: () => ({ width, height }),
    getContext: () => ctx,
  };
  return { canvas, ctx, ops };
}

describe("prepCanvas", () => {
  // Sizes backing store with DPR scaling and paints background fill cleanly.
  it("sizes canvas backing store and fills background", () => {
    const prevWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 2 };
    try {
      const { canvas, ops } = makeMockCanvas(500, 200);
      const res = prepCanvas(canvas);
      assert.equal(res.w, 500);
      assert.equal(res.h, 200);
      assert.equal(canvas.width, 1000);
      assert.equal(canvas.height, 400);
      assert.ok(ops.some(([op]) => op === "fillRect"));
    } finally {
      globalThis.window = prevWindow;
    }
  });
});

describe("drawPolyline", () => {
  // Strokes a polyline path when at least two points are supplied and skips single-point input.
  it("strokes multi point paths and ignores too short arrays", () => {
    const { ctx, ops } = makeMockCanvas();
    drawPolyline(ctx, [10], [20], "#ff0000");
    assert.equal(ops.length, 0);

    drawPolyline(ctx, [0, 50, 100], [10, 40, 20], "#b91c1c", 2.5, [4, 2]);
    assert.ok(ops.some(([op]) => op === "moveTo"));
    assert.ok(ops.filter(([op]) => op === "lineTo").length === 2);
    assert.ok(ops.some(([op]) => op === "stroke"));
  });
});

describe("drawTimelineChart", () => {
  // Renders events mode, peak annotations and deconvolution curve and returns click geometry.
  it("renders event timeline curves annotations and returns plot geometry", () => {
    const prevWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      const { canvas, ops } = makeMockCanvas(720, 210);
      const state = { ...defaultState("single"), showDeconvolution: true };
      const geom = drawTimelineChart(canvas, {
        state,
        durationS: 34.0,
        dtS: 1.0,
        hrfSeries: [0, 0.01, 0.08, 0.16, 0.11, 0.02, -0.02, -0.01],
        balloonBoldPct: [0, 0.1, 0.9, 2.1, 1.4, 0.3, -0.2, -0.05],
        deconvSeries: [0, 0, 0, 0, 1.0, 0, 0, 0],
        peakInfo: { peakTime: 9.0, peakVal: 0.16, troughTime: 19.5, troughVal: -0.02 },
      });
      assert.equal(geom.padLeft, 54);
      assert.equal(geom.durationS, 34.0);
      assert.ok(geom.plotWidth > 600);
      assert.ok(ops.some(([op, text]) => op === "fillText" && String(text).includes("Peak 9.0s")));
      assert.ok(ops.some(([op, text]) => op === "fillText" && String(text).includes("Undershoot")));
    } finally {
      globalThis.window = prevWindow;
    }
  });

  // Renders sustained block mode and empty-events guidance prompt without throwing.
  it("renders sustained block and empty events prompt", () => {
    const prevWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      const blockMock = makeMockCanvas(600, 200);
      drawTimelineChart(blockMock.canvas, {
        state: defaultState("block"),
        durationS: 34.0,
        dtS: 1.0,
        hrfSeries: [0, 0.2, 0.5, 0.8],
        balloonBoldPct: [0, 0.5, 1.5, 2.0],
        deconvSeries: null,
        peakInfo: { peakTime: 15.0, peakVal: 0.8, troughTime: 15.0, troughVal: 0.8 },
      });
      assert.ok(
        blockMock.ops.some(([op, text]) => op === "fillText" && String(text).includes("Sustained block")),
      );

      const emptyMock = makeMockCanvas(600, 200);
      drawTimelineChart(emptyMock.canvas, {
        state: { ...defaultState("single"), events: [] },
        durationS: 34.0,
        dtS: 1.0,
        hrfSeries: [0, 0, 0],
        balloonBoldPct: [0, 0, 0],
        deconvSeries: null,
        peakInfo: { peakTime: 0, peakVal: 0, troughTime: 0, troughVal: 0 },
      });
      assert.ok(
        emptyMock.ops.some(([op, text]) => op === "fillText" && String(text).includes("Click anywhere")),
      );
    } finally {
      globalThis.window = prevWindow;
    }
  });
});

describe("drawBalloonChart", () => {
  // Plots flow, venous volume and deoxyhaemoglobin traces with baseline reference line.
  it("draws flow volume and deoxyhaemoglobin traces", () => {
    const prevWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      const { canvas, ops } = makeMockCanvas(480, 180);
      drawBalloonChart(canvas, {
        durationS: 34.0,
        dtS: 1.0,
        flow: [1.0, 1.25, 1.45, 1.1],
        volume: [1.0, 1.06, 1.13, 1.05],
        deoxyHb: [1.0, 0.94, 0.88, 0.96],
      });
      assert.ok(ops.filter(([op]) => op === "stroke").length >= 4);
      assert.ok(ops.some(([op, text]) => op === "fillText" && text === "1.00"));
    } finally {
      globalThis.window = prevWindow;
    }
  });
});

describe("drawPulseChart", () => {
  // Plots active arterial pressure waveform, compliant reference and pulse-pressure label.
  it("draws arterial pressure waveform reference curve and pulse pressure label", () => {
    const prevWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      const { canvas, ops } = makeMockCanvas(480, 180);
      drawPulseChart(canvas, {
        durationS: 2.6,
        dtS: 0.5,
        arterialPressure: [70, 138, 82, 70, 138, 82],
        referencePressure: [80, 122, 92, 80, 122, 92],
        metrics: { systolic: 138, diastolic: 70, mean: 95, pulsePressure: 68, tau: 0.71 },
      });
      assert.ok(ops.some(([op, text]) => op === "fillText" && text === "ΔP = 68 mmHg"));
      assert.ok(ops.filter(([op]) => op === "stroke").length >= 4);
    } finally {
      globalThis.window = prevWindow;
    }
  });
});
