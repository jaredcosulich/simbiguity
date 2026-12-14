import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  drawChronologyChart,
  drawCrossDateCores,
  drawEndGrainCanvas,
  drawPlankCanvas,
  renderTrunkView,
  writeRingsReadouts,
} from "./rings-view.js";

function makeSampleData(overrides = {}) {
  return {
    species: "oak",
    speciesName: "Oak",
    companionSpecies: "pine",
    companionName: "Pine",
    years: 10,
    droughtStart: 4,
    droughtEnd: 7,
    droughtSeverity: 0.85,
    totalRadiusMm: 220.0,
    meanWidthMm: 2.2,
    droughtMeanMm: 0.9,
    normalMeanMm: 2.6,
    droughtRatio: 0.35,
    droughtLatewoodPct: 62.0,
    normalLatewoodPct: 44.0,
    year10Mm: 4.1,
    year80Mm: 1.6,
    ageTrendRatio: 0.39,
    droughtR0: 0.42,
    droughtR1: 0.54,
    trueOffset: 2,
    recoveredOffset: 2,
    offsetError: 0,
    correlation: 0.942,
    sampleLen: 5,
    widthsMm: [3.2, 3.0, 2.8, 2.7, 0.8, 0.9, 0.9, 2.5, 2.4, 2.3],
    latewood: [0.35, 0.36, 0.38, 0.4, 0.68, 0.65, 0.66, 0.42, 0.41, 0.43],
    stdA: [1.1, 1.05, 1.0, 1.02, 0.45, 0.48, 0.5, 1.08, 1.04, 1.02],
    widthsBMm: [2.9, 2.8, 0.85, 0.95, 0.9],
    latewoodB: [0.4, 0.41, 0.66, 0.64, 0.67],
    stdB: [1.01, 1.03, 0.47, 0.5, 0.52],
    ...overrides,
  };
}

function makeFakeCanvas(width = 320, height = 200) {
  const ops = [];
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    clearRect: (...a) => ops.push(["clearRect", ...a]),
    fillRect: (...a) => ops.push(["fillRect", ...a]),
    strokeRect: (...a) => ops.push(["strokeRect", ...a]),
    drawImage: (...a) => ops.push(["drawImage", ...a]),
    putImageData: (...a) => ops.push(["putImageData", ...a]),
    save: () => ops.push(["save"]),
    restore: () => ops.push(["restore"]),
    beginPath: () => ops.push(["beginPath"]),
    arc: (...a) => ops.push(["arc", ...a]),
    moveTo: (...a) => ops.push(["moveTo", ...a]),
    lineTo: (...a) => ops.push(["lineTo", ...a]),
    stroke: () => ops.push(["stroke"]),
    fill: () => ops.push(["fill"]),
    setLineDash: (d) => ops.push(["setLineDash", d]),
    fillText: (t, x, y) => ops.push(["fillText", t, x, y]),
    measureText: (t) => ({ width: t.length * 6 }),
  };
  return { width, height, ops, getContext: () => ctx };
}

function withFakeOffscreenGlobals(fn) {
  const prevDoc = globalThis.document;
  const prevImageData = globalThis.ImageData;
  globalThis.document = {
    createElement: () => makeFakeCanvas(4, 4),
  };
  globalThis.ImageData = class {
    constructor(data, width, height) {
      this.data = data;
      this.width = width;
      this.height = height;
    }
  };
  try {
    return fn();
  } finally {
    globalThis.document = prevDoc;
    globalThis.ImageData = prevImageData;
  }
}

describe("writeRingsReadouts", () => {
  // Formats dendrochronology readout fields with and without an active drought band.
  it("formats dendrochronology readouts for drought and drought-free states", () => {
    const ids = [
      "tr-species",
      "tr-radius",
      "tr-mean",
      "tr-drought",
      "tr-latewood",
      "tr-age-trend",
      "tr-companion",
      "tr-offset",
      "tr-corr",
    ];
    const els = new Map(ids.map((id) => [id, { textContent: "" }]));
    const doc = { getElementById: (id) => els.get(id) ?? null };

    writeRingsReadouts(doc, makeSampleData());
    assert.equal(els.get("tr-species").textContent, "Oak (10 rings)");
    assert.equal(els.get("tr-radius").textContent, "22.0 cm (Ø 44.0 cm)");
    assert.equal(els.get("tr-mean").textContent, "2.20 mm/yr");
    assert.ok(els.get("tr-drought").textContent.includes("0.35×"));
    assert.ok(els.get("tr-latewood").textContent.includes("62% drought"));
    assert.equal(els.get("tr-offset").textContent, "+2 yr (true +2 yr · err 0 yr)");
    assert.equal(els.get("tr-corr").textContent, "r = 0.942");

    writeRingsReadouts(doc, makeSampleData({ droughtSeverity: 0 }));
    assert.equal(els.get("tr-drought").textContent, "No drought applied");
    assert.equal(els.get("tr-latewood").textContent, "44%");
  });
});

describe("drawEndGrainCanvas", () => {
  // Draws end-grain pixels plus drought callout and scale bar, and exits safely on null inputs.
  it("draws end-grain disc with drought callout and guards missing canvas", () => {
    drawEndGrainCanvas(null, null, 4, makeSampleData());
    const canvas = makeFakeCanvas(360, 360);
    const rgba = new Uint8ClampedArray(4 * 4 * 4);
    withFakeOffscreenGlobals(() => {
      drawEndGrainCanvas(canvas, rgba, 4, makeSampleData());
    });
    assert.ok(canvas.ops.some(([k]) => k === "drawImage"));
    assert.ok(canvas.ops.some(([k, t]) => k === "fillText" && String(t).includes("Drought yrs")));
    assert.ok(canvas.ops.some(([k, t]) => k === "fillText" && String(t).includes("cm")));
  });
});

describe("drawPlankCanvas", () => {
  // Draws sawn plank pixels with drought bracket and pith-to-bark labels.
  it("draws sawn plank texture with pith bark and drought labels", () => {
    drawPlankCanvas(null, null, 4, makeSampleData());
    const canvas = makeFakeCanvas(440, 275);
    const rgba = new Uint8ClampedArray(4 * 4 * 4);
    withFakeOffscreenGlobals(() => {
      drawPlankCanvas(canvas, rgba, 4, makeSampleData());
    });
    assert.ok(canvas.ops.some(([k]) => k === "drawImage"));
    assert.ok(canvas.ops.some(([k, t]) => k === "fillText" && t === "Pith (yr 1)"));
    assert.ok(canvas.ops.some(([k, t]) => k === "fillText" && String(t).includes("Bark")));
  });
});

describe("drawCrossDateCores", () => {
  // Renders aligned Tree A and Tree B increment cores with shared drought highlight.
  it("draws both aligned increment core strips and labels", () => {
    drawCrossDateCores(null, null);
    const canvas = makeFakeCanvas(680, 120);
    drawCrossDateCores(canvas, makeSampleData());
    assert.ok(canvas.ops.some(([k, t]) => k === "fillText" && String(t).includes("Tree A")));
    assert.ok(canvas.ops.some(([k, t]) => k === "fillText" && String(t).includes("Tree B")));
  });
});

describe("drawChronologyChart", () => {
  // Renders raw ring-width bars in end-grain mode and overlaid standardised series in cross-date mode.
  it("draws raw bar chart and standardised cross-date overlay", () => {
    drawChronologyChart(null, null, "end-grain");
    const rawCanvas = makeFakeCanvas(680, 165);
    drawChronologyChart(rawCanvas, makeSampleData(), "end-grain");
    assert.ok(rawCanvas.ops.filter(([k]) => k === "fillRect").length >= 10);

    const crossCanvas = makeFakeCanvas(680, 165);
    drawChronologyChart(crossCanvas, makeSampleData(), "cross-date");
    assert.ok(crossCanvas.ops.filter(([k]) => k === "stroke").length >= 3);
  });
});

describe("renderTrunkView", () => {
  // Orchestrates computeRings, end-grain and plank bakes, canvases, and readouts from state.
  it("computes rings bakes textures and updates every trunk canvas and readout", () => {
    const calls = [];
    const data = makeSampleData();
    const sim = {
      computeRings: (opts) => {
        calls.push(["computeRings", opts]);
        return data;
      },
      bakeEndGrain: (sz) => {
        calls.push(["bakeEndGrain", sz]);
        return new Uint8ClampedArray(sz * sz * 4);
      },
      bakePlank: (sz) => {
        calls.push(["bakePlank", sz]);
        return new Uint8ClampedArray(sz * sz * 4);
      },
    };
    const els = new Map([
      ["trunk-disc", makeFakeCanvas(360, 360)],
      ["trunk-plank", makeFakeCanvas(440, 275)],
      ["cross-date-cores", makeFakeCanvas(680, 120)],
      ["rings-chart", makeFakeCanvas(680, 165)],
      ["tr-species", { textContent: "" }],
    ]);
    const doc = { getElementById: (id) => els.get(id) ?? null };
    const out = withFakeOffscreenGlobals(() =>
      renderTrunkView(doc, sim, {
        species: "oak",
        droughtStart: 40,
        droughtSeverity: 0.85,
        sampleShift: 24,
        trunkView: "end-grain",
      }),
    );
    assert.equal(out, data);
    assert.equal(calls.length, 3);
    assert.equal(calls[0][1].species, "oak");
    assert.equal(els.get("tr-species").textContent, "Oak (10 rings)");
  });
});
