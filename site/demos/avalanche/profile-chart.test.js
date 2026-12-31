import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawProfileChart } from "./profile-chart.js";

function makeMockCanvas() {
  const ops = [];
  const ctx = {
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 0,
    font: "",
    textAlign: "",
    clearRect: (...a) => ops.push(["clearRect", a]),
    fillRect: (...a) => ops.push(["fillRect", a]),
    beginPath: () => ops.push(["beginPath"]),
    closePath: () => ops.push(["closePath"]),
    moveTo: (...a) => ops.push(["moveTo", a]),
    lineTo: (...a) => ops.push(["lineTo", a]),
    fill: () => ops.push(["fill", ctx.fillStyle]),
    stroke: () => ops.push(["stroke", ctx.strokeStyle]),
    fillText: (text) => ops.push(["fillText", text]),
  };
  return {
    width: 300,
    height: 186,
    getContext: (kind) => (kind === "2d" ? ctx : null),
    ops,
  };
}

describe("drawProfileChart", () => {
  // Returns safely without throwing when canvas or profile data is missing or too short.
  it("ignores missing canvas or incomplete profile data", () => {
    drawProfileChart(null, null);
    const canvas = makeMockCanvas();
    drawProfileChart(canvas, { profile: [[0, 2600, 0, 0, 0, 0]] });
    assert.equal(canvas.ops.length, 0);
  });

  // Renders bedrock silhouette, dense granular lobe, powder cloud envelope, and axis labels.
  it("draws terrain dense core powder envelope and labels for dry and rock presets", () => {
    const profile = [
      [4, 2750, 0.2, 5.0, 8.0, 9.0],
      [256, 2580, 2.4, 34.0, 24.0, 80.0],
      [508, 2510, 0.0, 0.0, 0.0, 0.0],
    ];
    const dryCanvas = makeMockCanvas();
    drawProfileChart(dryCanvas, { preset: "dry", profile });
    const fills = dryCanvas.ops.filter((op) => op[0] === "fill").map((op) => op[1]);
    assert.ok(fills.includes("#1c6ea4"), "dry snow dense lobe should render alpine blue");
    assert.ok(fills.includes("#8a99a8"), "bedrock silhouette should be filled");
    const texts = dryCanvas.ops.filter((op) => op[0] === "fillText").map((op) => op[1]);
    assert.ok(texts.includes("0 m (Crown)"));
    assert.ok(texts.includes("508 m (Valley)"));

    const rockCanvas = makeMockCanvas();
    drawProfileChart(rockCanvas, { preset: "rock", profile });
    const rockFills = rockCanvas.ops.filter((op) => op[0] === "fill").map((op) => op[1]);
    assert.ok(rockFills.includes("#6d5846"), "rockslide preset lobe should render brown talus");
  });

  // Draws crimson CoM and dashed amber block-prediction markers plus legend when telemetry provides them.
  it("draws centre of mass and block prediction markers with legend", () => {
    const profile = [
      [4, 2750, 0.2, 5.0, 8.0, 9.0],
      [160, 2630, 2.4, 24.0, 18.0, 50.0],
      [508, 2510, 0.0, 0.0, 0.0, 0.0],
    ];
    const canvas = makeMockCanvas();
    const ctx = canvas.getContext("2d");
    ctx.setLineDash = (d) => canvas.ops.push(["setLineDash", d]);
    ctx.arc = (...a) => canvas.ops.push(["arc", a]);

    drawProfileChart(canvas, {
      preset: "dry",
      profile,
      centerOfMassXM: 145.0,
      blockPredictedXM: 148.5,
    });

    const fills = canvas.ops.filter((op) => op[0] === "fill").map((op) => op[1]);
    const strokes = canvas.ops.filter((op) => op[0] === "stroke").map((op) => op[1]);
    const texts = canvas.ops.filter((op) => op[0] === "fillText").map((op) => op[1]);
    const dashes = canvas.ops.filter((op) => op[0] === "setLineDash");
    const arcs = canvas.ops.filter((op) => op[0] === "arc");
    assert.ok(fills.includes("#c81e1e"), "CoM marker should be filled crimson");
    assert.ok(fills.includes("#fff8eb"), "block diamond should be filled pale amber");
    assert.ok(strokes.includes("#d97706"), "block prediction line should stroke amber");
    assert.ok(texts.includes("● CoM"), "legend should label centre of mass");
    assert.ok(texts.includes("◇ Block"), "legend should label block prediction");
    assert.equal(dashes.length, 2, "dashed block line should set and clear dash");
    assert.equal(arcs.length, 1, "CoM dot should call arc when available");

    // Without arc/setLineDash (fallback path) and without CoM fields (default legend).
    const fallbackCanvas = makeMockCanvas();
    drawProfileChart(fallbackCanvas, { preset: "dry", profile, centerOfMassXM: 145.0 });
    const fbFills = fallbackCanvas.ops.filter((op) => op[0] === "fill").map((op) => op[1]);
    assert.ok(fbFills.includes("#c81e1e"), "fallback CoM marker should still draw crimson diamond");
  });
});
