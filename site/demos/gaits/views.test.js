import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  GAIT_COLOURS,
  LEG_LABELS_BIPED,
  LEG_LABELS_QUAD,
  drawSpringSegment,
  drawStanceBars,
  resizeCanvas,
} from "./canvas-utils.js";
import { drawDiagramCard } from "./diagrams-view.js";
import { drawFootfallChart } from "./footfall-view.js";
import { drawAnimalScene } from "./scene-view.js";

function makeFakeCanvas(width = 600, height = 330) {
  const ops = [];
  const ctx = {
    strokeStyle: "",
    fillStyle: "",
    lineWidth: 1,
    lineCap: "",
    lineJoin: "",
    font: "",
    save: () => ops.push("save"),
    restore: () => ops.push("restore"),
    setTransform: () => ops.push("setTransform"),
    clearRect: () => ops.push("clearRect"),
    beginPath: () => ops.push("beginPath"),
    closePath: () => ops.push("closePath"),
    moveTo: () => ops.push("moveTo"),
    lineTo: () => ops.push("lineTo"),
    quadraticCurveTo: () => ops.push("quadraticCurveTo"),
    arc: () => ops.push("arc"),
    ellipse: () => ops.push("ellipse"),
    roundRect: () => ops.push("roundRect"),
    stroke: () => ops.push("stroke"),
    fill: () => ops.push("fill"),
    fillRect: () => ops.push("fillRect"),
    strokeRect: () => ops.push("strokeRect"),
    fillText: (text) => ops.push(["fillText", text]),
    setLineDash: () => ops.push("setLineDash"),
    createLinearGradient: () => ({ addColorStop: () => {} }),
    measureText: (text) => ({ width: text.length * 7 }),
  };
  return {
    ops,
    ctx,
    canvas: {
      width: 0,
      height: 0,
      getBoundingClientRect: () => ({ width, height }),
      getContext: () => ctx,
    },
  };
}

function makeSnapshot(species, gait) {
  const legCount = species === "human" ? 2 : 4;
  const legs = Array.from({ length: legCount }, (_, i) => ({
    hipX: 4.0 + (i < 2 ? 0.5 : -0.5),
    hipY: 1.2,
    kneeX: 4.05 + (i < 2 ? 0.5 : -0.5),
    kneeY: 0.6,
    footX: 4.1 + (i < 2 ? 0.5 : -0.5),
    footY: 0.0,
    hipRad: 0.1,
    kneeRad: 0.3,
    inContact: i % 2 === 0,
    phase: i * 0.25,
  }));
  const history = [
    { t: 0.0, x: 3.4, y: 1.22, speed: 3.6, contacts: new Array(legCount).fill(true) },
    { t: 0.2, x: 3.7, y: 1.18, speed: 3.6, contacts: new Array(legCount).fill(false) },
    { t: 0.4, x: 4.0, y: 1.25, speed: 3.6, contacts: legs.map((l) => l.inContact) },
  ];
  return {
    time: 2.4,
    position: { x: 4.0, y: 1.25, z: 0 },
    velocity: { x: 3.6, y: 0.1, z: 0 },
    speed: 3.6,
    targetSpeed: 3.6,
    froude: gait === "walk" ? 0.2 : 1.1,
    gait,
    dutyFactor: gait === "walk" ? 0.65 : 0.42,
    strideFreqHz: 1.7,
    pitchRad: 0.05,
    legLength: species === "dog" ? 0.45 : species === "human" ? 0.9 : 1.35,
    torsoLength: species === "human" ? 0 : 1.5,
    terrainKind: species === "dog" ? 1 : 0,
    legCount,
    legs,
    history,
  };
}

describe("gaits canvas views", () => {
  // Sizes DPR canvas backing store and draws spring coils and stance bar plots cleanly.
  it("resizes canvas draws spring coil and draws stance bars", () => {
    const prevWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 2 };
    try {
      const fake = makeFakeCanvas(500, 300);
      const { w, h } = resizeCanvas(fake.canvas, 300);
      assert.equal(w, 500);
      assert.equal(h, 300);
      assert.equal(fake.canvas.width, 1000);
      assert.equal(fake.canvas.height, 600);

      drawSpringSegment(fake.ctx, 0, 0, 0, 5, "#000"); // too short -> no-op
      const before = fake.ops.length;
      drawSpringSegment(fake.ctx, 0, 0, 0, 60, "#c2410c");
      assert.ok(fake.ops.length > before);

      drawStanceBars(fake.ctx, makeSnapshot("horse", "trot").history, {
        legCount: 4,
        labels: LEG_LABELS_QUAD,
        colours: ["#1d4ed8", "#60a5fa", "#0f766e", "#5eead4"],
        padL: 40,
        padT: 20,
        plotW: 400,
        plotH: 150,
        showLaneGuides: true,
      });
      assert.ok(fake.ops.includes("roundRect"));
      assert.equal(LEG_LABELS_BIPED.length, 2);
      assert.ok(GAIT_COLOURS.gallop);
    } finally {
      globalThis.window = prevWindow;
    }
  });

  // Renders horse, human, and dog animal scenes, live footfall charts, and diagram cards.
  it("renders horse human dog scenes footfall charts and diagram cards", () => {
    const prevWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      for (const [species, gait] of [
        ["horse", "trot"],
        ["human", "run"],
        ["dog", "gallop"],
        ["horse", "walk"],
      ]) {
        const snap = makeSnapshot(species, gait);
        const scene = makeFakeCanvas(620, 330);
        drawAnimalScene(scene.canvas, snap, {
          species,
          groundAt: (x) => (species === "dog" ? 0.1 * Math.sin(x) : 0),
        });
        assert.ok(scene.ops.includes("stroke"));
        assert.ok(scene.ops.includes("roundRect"));

        const chart = makeFakeCanvas(460, 330);
        drawFootfallChart(chart.canvas, snap);
        assert.ok(chart.ops.includes("fillRect"));
        assert.ok(chart.ops.includes("strokeRect"));
      }

      const card = makeFakeCanvas(480, 225);
      drawDiagramCard(card.canvas, {
        gait: "trot",
        speed: 3.8,
        froude: 1.09,
        dutyFactor: 0.42,
        samples: [
          { t: 0, contacts: [true, false, false, true] },
          { t: 0.25, contacts: [false, false, false, false] },
          { t: 0.5, contacts: [false, true, true, false] },
        ],
      });
      assert.ok(card.ops.includes("roundRect"));
      assert.ok(
        card.ops.some((op) => Array.isArray(op) && op[0] === "fillText" && op[1] === "Trot"),
      );
    } finally {
      globalThis.window = prevWindow;
    }
  });
});
