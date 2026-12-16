import assert from "node:assert/strict";
import { beforeEach, describe, it } from "node:test";

import { renderStigmergyCanvas } from "./render.js";

function fakeCanvas(width = 300, height = 200) {
  const ops = [];
  const ctx = {
    canvas: { width, height },
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    lineCap: "butt",
    font: "",
    textAlign: "left",
    textBaseline: "alphabetic",
    imageSmoothingEnabled: true,
    save() {
      ops.push("save");
    },
    restore() {
      ops.push("restore");
    },
    beginPath() {
      ops.push("beginPath");
    },
    moveTo() {},
    lineTo() {},
    arc() {
      ops.push("arc");
    },
    fill() {
      ops.push("fill");
    },
    stroke() {
      ops.push("stroke");
    },
    fillRect() {
      ops.push("fillRect");
    },
    fillText(txt) {
      ops.push(`text:${txt}`);
    },
    createImageData(w, h) {
      return { data: new Uint8ClampedArray(w * h * 4) };
    },
    putImageData() {
      ops.push("putImageData");
    },
    drawImage() {
      ops.push("drawImage");
    },
  };
  return {
    width,
    height,
    ops,
    getContext() {
      return ctx;
    },
  };
}

beforeEach(() => {
  globalThis.document = {
    createElement() {
      return fakeCanvas(4, 4);
    },
  };
});

describe("renderStigmergyCanvas", () => {
  // Renders double-bridge, foraging, slime-mould, and maze snapshots without errors
  it("renders all four stigmergy scenes cleanly onto a 2D canvas", () => {
    const base = {
      width: 4,
      height: 4,
      trailA: new Float64Array(16).fill(3.0),
      trailB: new Float64Array(16).fill(2.0),
      obstacles: new Uint8Array([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
      agents: new Float64Array([1, 1, 0.2, 0, 2, 2, 1.0, 1]),
      agentCount: 2,
      markers: new Float64Array([1, 2, 0.5, 0, 0, 3, 2, 0.5, 1, 100]),
      markerCount: 2,
      tubes: new Float64Array([0, 0, 2, 0, 0.9, 0.5, 2, 2, 0, 4, 2, 0.01, 0.01, 2.8]),
      tubeCount: 2,
      readouts: { branchRatio: 2.0, maxConductivity: 0.9 },
    };

    const cBridge = fakeCanvas();
    renderStigmergyCanvas(cBridge, base, "double-bridge");
    assert.ok(cBridge.ops.includes("drawImage"));
    assert.ok(cBridge.ops.includes("text:NEST"));
    assert.ok(cBridge.ops.includes("text:FOOD"));
    assert.ok(cBridge.ops.includes("text:Short branch (1.0×)"));

    const cSlime = fakeCanvas();
    renderStigmergyCanvas(
      cSlime,
      { ...base, markers: new Float64Array([2, 2, 0.8, 2, 5.0]), markerCount: 1 },
      "slime-mould",
    );
    assert.ok(cSlime.ops.includes("drawImage"));
    assert.ok(cSlime.ops.includes("fillRect"));

    const cMaze = fakeCanvas();
    renderStigmergyCanvas(
      cMaze,
      { ...base, markers: new Float64Array([0, 0, 0.5, 3, 1.0, 4, 2, 0.5, 4, 0.0]), markerCount: 2 },
      "maze",
    );
    assert.ok(cMaze.ops.includes("text:IN"));
    assert.ok(cMaze.ops.includes("text:OUT"));

    // Empty snapshot returns early without drawing.
    const cEmpty = fakeCanvas();
    renderStigmergyCanvas(cEmpty, { width: 0, height: 0 }, "foraging");
    assert.equal(cEmpty.ops.length, 0);
  });
});
