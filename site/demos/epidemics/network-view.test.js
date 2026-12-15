import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { drawVillage, pickVillager } from "./network-view.js";

function makeFakeCanvas() {
  const ops = [];
  const ctx = {
    save: () => {},
    restore: () => {},
    scale: () => {},
    clearRect: () => ops.push("clear"),
    fillRect: () => ops.push("fillRect"),
    beginPath: () => {},
    moveTo: () => {},
    lineTo: () => {},
    arc: () => ops.push("arc"),
    fill: () => {},
    stroke: () => ops.push("stroke"),
    fillText: (t) => ops.push(["text", t]),
  };
  return {
    ops,
    clientWidth: 760,
    clientHeight: 475,
    width: 0,
    height: 0,
    getContext: () => ctx,
  };
}

function sampleGeom() {
  return {
    nodeCount: 4,
    edgeCount: 3,
    positions: new Float32Array([
      0.0, 0.0, 3,
      0.5, 0.0, 1,
      -0.5, 0.0, 1,
      0.0, 0.5, 1,
    ]),
    edges: new Uint32Array([0, 1, 0, 2, 0, 3]),
  };
}

function sampleSnap() {
  return {
    statuses: new Uint8Array([2, 0, 3, 4 | 0x80]),
    cmpStatuses: new Uint8Array([4, 2, 0, 1 | 0x80]),
    readouts: {
      population: 150,
      r0: 2.5,
      meanDegree: 8.0,
      infected: 12,
      recovered: 40,
      vaccinated: 20,
      totalEverInfected: 52,
      peakInfected: 24,
      cmpTotalEverInfected: 18,
      cmpPeakInfected: 7,
    },
  };
}

describe("drawVillage", () => {
  // Renders both single-village and side-by-side comparison layouts and returns hit geometry.
  it("draws single and split comparison layouts with hit-test metadata", () => {
    const singleCanvas = makeFakeCanvas();
    const singleHit = drawVillage(singleCanvas, sampleGeom(), sampleSnap(), {
      scene: "well-mixed",
      seed: 12,
      vax: 0,
      dist: 1,
      isolate: 0,
      strategy: "targeted",
    });
    assert.equal(singleHit.split, false);
    assert.equal(singleHit.panels.length, 1);
    assert.ok(singleCanvas.ops.includes("arc"));

    const splitCanvas = makeFakeCanvas();
    const splitHit = drawVillage(splitCanvas, sampleGeom(), sampleSnap(), {
      scene: "vaccination",
      seed: 19,
      vax: 0.2,
      dist: 1,
      isolate: 0,
      strategy: "ring",
    });
    assert.equal(splitHit.split, true);
    assert.equal(splitHit.panels.length, 2);
  });
});

describe("pickVillager", () => {
  // Maps canvas pointer coordinates to the closest villager id in single or split panels.
  it("picks the nearest villager within hit radius and returns null far away", () => {
    const geom = sampleGeom();
    const hit = {
      split: true,
      halfW: 380,
      panels: [
        { cx: 190, cy: 240, radius: 150 },
        { cx: 570, cy: 240, radius: 150 },
      ],
    };
    assert.equal(pickVillager(hit, geom, 191, 239), 0);
    assert.equal(pickVillager(hit, geom, 570 + 75, 240), 1);
    assert.equal(pickVillager(hit, geom, 10, 10), null);
    assert.equal(pickVillager(null, geom, 190, 240), null);
  });
});
