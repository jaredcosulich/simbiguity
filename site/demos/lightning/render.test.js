import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { renderLightningCanvas, worldToCanvas } from "./render.js";
import { drawLightningSegments } from "./render-bolt.js";
import { drawRollingSphereOverlay, drawVillageStructures } from "./render-structures.js";

function makeMockCanvas(width = 640, height = 400) {
  const counts = {
    stroke: 0,
    fill: 0,
    fillRect: 0,
    drawImage: 0,
    fillText: [],
  };
  const grad = { addColorStop() {} };
  const ctx = {
    canvas: { width, height },
    fillStyle: "",
    strokeStyle: "",
    lineWidth: 1,
    lineCap: "",
    lineJoin: "",
    font: "",
    imageSmoothingEnabled: false,
    save() {},
    restore() {},
    beginPath() {},
    closePath() {},
    moveTo() {},
    lineTo() {},
    arc() {},
    setLineDash() {},
    fillRect() {
      counts.fillRect += 1;
    },
    fill() {
      counts.fill += 1;
    },
    stroke() {
      counts.stroke += 1;
    },
    drawImage() {
      counts.drawImage += 1;
    },
    createLinearGradient() {
      return grad;
    },
    createRadialGradient() {
      return grad;
    },
    fillText(text) {
      counts.fillText.push(text);
    },
  };
  return {
    counts,
    ctx,
    canvas: { width, height, getContext: () => ctx },
  };
}

function sampleSnapshot(overrides = {}) {
  return {
    width: 10,
    height: 10,
    cellSize: 10,
    potentials: new Float64Array(100).fill(0.5),
    segments: new Float64Array([
      45, 90, 45, 50, 1.0, 1.0,
      45, 50, 35, 30, 0.3, 0.0,
      45, 50, 45, 0, 1.0, 1.0,
    ]),
    segmentCount: 3,
    envelope: new Float64Array(10).fill(15),
    structures: new Float64Array([
      1, 42, 48, 40,
      2, 56, 68, 8.5,
      5, 80, 86, 16,
    ]),
    structureCount: 3,
    readouts: {
      contacted: true,
      strikeX: 45,
      strikeY: 40,
      struckStructureId: 1,
      houseProtected: true,
      sphereRadius: 45,
    },
    ...overrides,
  };
}

describe("Lightning renderer", () => {
  // worldToCanvas flips Y upward and fits world coordinates symmetrically inside padding
  it("maps world coordinates into canvas space with +Y pointing upward", () => {
    const pad = { left: 20, right: 20, top: 10, bottom: 10 };
    const bot = worldToCanvas(0, 0, 100, 100, 240, 220, pad);
    const top = worldToCanvas(100, 100, 100, 100, 240, 220, pad);
    assert.equal(bot.scale, 2);
    assert.equal(bot.x, 20);
    assert.equal(bot.y, 210);
    assert.equal(top.x, 220);
    assert.equal(top.y, 10);
  });

  // renderLightningCanvas renders storm, rod, eta, and lichtenberg scenes with optional overlays
  it("renders all four scenes with potential and rolling-sphere overlays", () => {
    const offCtx = {
      createImageData: (w, h) => ({ data: new Uint8ClampedArray(w * h * 4) }),
      putImageData() {},
    };
    const prevDoc = globalThis.document;
    globalThis.document = {
      createElement: () => ({ width: 0, height: 0, getContext: () => offCtx }),
    };
    try {
      for (const scene of ["storm", "rod", "eta", "lichtenberg"]) {
        const { canvas, counts } = makeMockCanvas();
        renderLightningCanvas(canvas, sampleSnapshot(), {
          scene,
          showField: true,
          showSphere: scene === "rod",
        });
        assert.equal(counts.drawImage, 1, `expected potential overlay in ${scene}`);
        assert.ok(counts.stroke > 0, `expected bolt strokes in ${scene}`);
        if (scene === "rod") {
          assert.ok(
            counts.fillText.some((t) => t.includes("R = 45 m")),
            "expected rolling-sphere radius label",
          );
        }
      }
    } finally {
      globalThis.document = prevDoc;
    }
  });

  // Extracted layer helpers draw structures, rolling-sphere arcs, and charred wood segments directly
  it("invokes drawRollingSphereOverlay, drawVillageStructures, and drawLightningSegments", () => {
    const { ctx, counts } = makeMockCanvas();
    const snap = sampleSnapshot();
    const map = (wx, wy) => worldToCanvas(wx, wy, 90, 90, 640, 400, { left: 10, right: 10, top: 10, bottom: 10 });
    drawRollingSphereOverlay(ctx, snap, map, 45, "rod");
    drawVillageStructures(ctx, snap, map, "storm");
    drawLightningSegments(ctx, snap, map, "lichtenberg");
    assert.ok(counts.stroke >= 6);
    assert.ok(counts.fillRect >= 2);
  });
});
