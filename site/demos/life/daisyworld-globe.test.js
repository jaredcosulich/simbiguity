import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  buildDaisyPatches,
  drawDaisyworldGlobe,
  temperatureHaloColor,
} from "./daisyworld-globe.js";

function makeMockCanvas(width = 320, height = 190) {
  const calls = [];
  const makeGrad = () => ({ addColorStop: () => {} });
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    font: "",
    textAlign: "left",
    save: () => calls.push("save"),
    restore: () => calls.push("restore"),
    scale: () => calls.push("scale"),
    clip: () => calls.push("clip"),
    beginPath: () => calls.push("beginPath"),
    arc: () => calls.push("arc"),
    fill: () => calls.push("fill"),
    stroke: () => calls.push("stroke"),
    fillRect: () => calls.push("fillRect"),
    fillText: (text) => calls.push(["fillText", text]),
    createLinearGradient: makeGrad,
    createRadialGradient: makeGrad,
  };
  return {
    clientWidth: width,
    clientHeight: height,
    width: 0,
    height: 0,
    getContext: (kind) => (kind === "2d" ? ctx : null),
    calls,
  };
}

describe("buildDaisyPatches", () => {
  // Zero coverages produce only bare patches with deterministic unit-hemisphere coordinates.
  it("returns all bare patches when daisy coverages are zero", () => {
    const patches = buildDaisyPatches(0, 0, 50);
    assert.equal(patches.length, 50);
    assert.equal(patches.filter((p) => p.kind !== "bare").length, 0);
    assert.deepEqual(patches, buildDaisyPatches(0, 0, 50));
  });

  // Positive coverages assign exact rounded counts of black and white patches and clamp sums above 1.
  it("assigns black and white patch counts matching coverage fractions", () => {
    const mix = buildDaisyPatches(0.25, 0.45, 100);
    assert.equal(mix.filter((p) => p.kind === "black").length, 25);
    assert.equal(mix.filter((p) => p.kind === "white").length, 45);
    assert.equal(mix.filter((p) => p.kind === "bare").length, 30);

    const clamped = buildDaisyPatches(0.8, 0.5, 40);
    assert.equal(clamped.filter((p) => p.kind === "black").length, 32);
    assert.equal(clamped.filter((p) => p.kind === "white").length, 8);
  });
});

describe("temperatureHaloColor", () => {
  // Temperature regimes map cleanly to freezing blue, temperate emerald, warm amber, and hot red halos.
  it("maps cold temperate warm and scorching temperatures to distinct halo colors", () => {
    const cold = temperatureHaloColor(-10);
    const temperate = temperatureHaloColor(22.5);
    const warm = temperatureHaloColor(40);
    const hot = temperatureHaloColor(60);
    assert.notEqual(cold, temperate);
    assert.notEqual(temperate, warm);
    assert.notEqual(warm, hot);
    assert.ok(cold.startsWith("rgba("));
    assert.ok(hot.startsWith("rgba("));
  });
});

describe("drawDaisyworldGlobe", () => {
  // Missing canvas or missing 2d context exits cleanly without throwing.
  it("returns safely when canvas or 2d context is absent", () => {
    assert.doesNotThrow(() => drawDaisyworldGlobe(null, {}));
    assert.doesNotThrow(() => drawDaisyworldGlobe({ getContext: () => null }, {}));
  });

  // Rendering populates canvas dimensions, draws daisies when alive, and formats telemetry labels.
  it("renders star planet daisies and telemetry across alive lifeless cold and hot states", () => {
    const aliveCanvas = makeMockCanvas(320, 190);
    drawDaisyworldGlobe(aliveCanvas, {
      luminosity: 1.0,
      planet_temp_c: 22.5,
      planetary_albedo: 0.55,
      black_coverage: 0.25,
      white_coverage: 0.45,
      lifeless: false,
    });
    assert.equal(aliveCanvas.width, 320);
    assert.equal(aliveCanvas.height, 190);
    const texts = aliveCanvas.calls.filter((c) => Array.isArray(c) && c[0] === "fillText");
    assert.equal(texts.length, 2);
    assert.ok(texts[0][1].includes("1.00"));
    assert.ok(texts[1][1].includes("22.5"));

    const lifelessCanvas = makeMockCanvas(320, 190);
    drawDaisyworldGlobe(lifelessCanvas, {
      luminosity: 1.62,
      planet_temp_c: 62.0,
      planetary_albedo: 0.5,
      black_coverage: 0.5,
      white_coverage: 0.5,
      lifeless: true,
    });
    const coldCanvas = makeMockCanvas(320, 190);
    drawDaisyworldGlobe(coldCanvas, {
      luminosity: 0.55,
      planet_temp_c: -12.0,
      planetary_albedo: 0.5,
      black_coverage: 0,
      white_coverage: 0,
      lifeless: false,
    });
    // Alive globe draws many more arcs (daisies) than a lifeless globe
    const aliveArcs = aliveCanvas.calls.filter((c) => c === "arc").length;
    const lifelessArcs = lifelessCanvas.calls.filter((c) => c === "arc").length;
    assert.ok(aliveArcs > lifelessArcs + 100);
    assert.ok(coldCanvas.calls.includes("stroke"));
  });
});
