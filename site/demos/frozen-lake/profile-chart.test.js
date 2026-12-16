import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawProfileChart } from "./profile-chart.js";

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
    save: () => ops.push(["save"]),
    restore: () => ops.push(["restore"]),
    setLineDash: (d) => ops.push(["setLineDash", d]),
  };
  return { width: 306, height: 196, getContext: () => ctx, ops };
}

describe("drawProfileChart", () => {
  // Plots freshwater temperature profile with the 3.98 C max-density marker and ice band.
  it("draws freshwater temperature profile with 3.98 C marker and ice band", () => {
    const canvas = makeCanvas();
    drawProfileChart(canvas, {
      depthM: 12,
      freezingPointC: 0.0,
      totalIceCm: 18.0,
      isPolar: false,
      salinityPsu: 0.0,
      profile: [
        [0, 0.0, 0.0],
        [6, 2.5, 0.0],
        [12, 3.98, 0.0],
      ],
    });
    const texts = canvas.ops.filter((o) => o[0] === "fillText").map((o) => o[1]);
    assert.ok(texts.some((t) => t.includes("3.98 °C")));
    assert.ok(canvas.ops.filter((o) => o[0] === "fillRect").length >= 2);
  });

  // Plots polar temperature profile with freezing-point annotation and dashed salinity overlay.
  it("draws polar freezing point label and dashed salinity overlay", () => {
    const canvas = makeCanvas();
    drawProfileChart(canvas, {
      depthM: 12,
      freezingPointC: -1.92,
      totalIceCm: 28.0,
      isPolar: true,
      salinityPsu: 35.0,
      profile: [
        [0, -1.92, 36.1],
        [6, -1.85, 35.3],
        [12, -1.8, 35.0],
      ],
    });
    const texts = canvas.ops.filter((o) => o[0] === "fillText").map((o) => o[1]);
    assert.ok(texts.some((t) => t.includes("T_f -1.92 °C")));
    const dashes = canvas.ops.filter((o) => o[0] === "setLineDash");
    assert.ok(dashes.length >= 2);
  });

  // Returns quietly when canvas or profile data is missing or too short.
  it("returns early for missing canvas or empty profile", () => {
    const canvas = makeCanvas();
    drawProfileChart(null, null);
    drawProfileChart(canvas, { profile: [[0, 0, 0]] });
    assert.equal(canvas.ops.length, 0);
  });
});
