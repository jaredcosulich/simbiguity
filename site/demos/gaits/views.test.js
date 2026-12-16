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
import { drawFlyChart } from "./fly-chart.js";
import { drawFlyScene } from "./fly-view.js";
import { drawFootfallChart } from "./footfall-view.js";
import { computeSpeedTickPositions, formatPaddockHud, syncPaddockHud } from "./scene-view.js";
import { drawSwimChart } from "./swim-chart.js";
import { drawSwimTank } from "./swim-view.js";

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
    translate: () => ops.push("translate"),
    rotate: () => ops.push("rotate"),
    globalAlpha: 1,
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

  // Formats 3D paddock HUD badges, computes Froude slider tick positions, syncs HUD DOM, and draws footfall charts.
  it("formats paddock HUD ticks draws footfall charts and diagram cards", () => {
    const prevWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      const walkHud = formatPaddockHud({ gait: "walk", froude: 0.21 });
      assert.equal(walkHud.crossedHalf, false);
      assert.match(walkHud.badgeText, /WALK/);
      assert.match(walkHud.froudeStatus, /pendulum/i);

      const gallopHud = formatPaddockHud({ gait: "gallop", froude: 5.85 });
      assert.equal(gallopHud.crossedHalf, true);
      assert.match(gallopHud.badgeText, /GALLOP/);
      assert.match(gallopHud.froudeStatus, /spring-mass/i);

      const horseTicks = computeSpeedTickPositions("horse");
      assert.equal(horseTicks.length, 3);
      assert.ok(Math.abs(horseTicks[0].speed - 2.573) < 0.005);
      assert.ok(horseTicks[0].percent > 15 && horseTicks[0].percent < 20);

      const humanTicks = computeSpeedTickPositions("human");
      assert.ok(Math.abs(humanTicks[0].speed - 2.101) < 0.005);

      const badgeEl = { textContent: "", style: { background: "" } };
      const froudeEl = { textContent: "", dataset: {} };
      const fakeDoc = {
        getElementById: (id) =>
          id === "horse-hud-badge" ? badgeEl : id === "horse-hud-froude" ? froudeEl : null,
      };
      syncPaddockHud("horse", { gait: "trot", froude: 1.09 }, fakeDoc);
      assert.match(badgeEl.textContent, /TROT/);
      assert.equal(froudeEl.dataset.crossed, "true");

      for (const [species, gait] of [
        ["horse", "trot"],
        ["human", "run"],
        ["dog", "gallop"],
        ["horse", "walk"],
      ]) {
        const snap = { ...makeSnapshot(species, gait), species };
        // Compact wide strip under 3D paddock
        const wideStrip = makeFakeCanvas(900, 175);
        drawFootfallChart(wideStrip.canvas, snap);
        assert.ok(wideStrip.ops.includes("fillRect"));
        assert.ok(wideStrip.ops.includes("strokeRect"));

        // Narrow stacked layout fallback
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

  // Renders undulating fish tank, Strouhal chart, flapping bird scene, and Pennycuick chart.
  it("renders swim tank swim chart fly scene and fly chart canvases", () => {
    const prevWindow = globalThis.window;
    globalThis.window = { devicePixelRatio: 1 };
    try {
      const makeFish = (mode, strouhal) => ({
        time: 2.5,
        speed: 0.77,
        tailFreqHz: 4.0,
        tailAmpM: 0.06,
        strouhal,
        lengthM: 0.3,
        mode,
        midline: [
          { x: 0.0, y: 0.0 },
          { x: 0.15, y: 0.01 },
          { x: 0.3, y: -0.03 },
        ],
        envelope: [0.05, 0.35, 1.0],
      });

      const trout = makeFish("carangiform", 0.31);
      const eel = makeFish("anguilliform", 0.375);
      const tuna = makeFish("thunniform", 0.25);

      const tank = makeFakeCanvas(620, 330);
      drawSwimTank(tank.canvas, trout, eel, {
        primaryLabel: "Trout",
        secondaryLabel: "Eel",
        primaryKey: "trout",
        secondaryKey: "eel",
      });
      assert.ok(tank.ops.includes("roundRect"));
      assert.ok(tank.ops.includes("arc"));

      const tunaTank = makeFakeCanvas(620, 330);
      drawSwimTank(tunaTank.canvas, tuna, null);
      assert.ok(tunaTank.ops.includes("stroke"));

      const swimChart = makeFakeCanvas(460, 330);
      drawSwimChart(swimChart.canvas, trout, eel);
      assert.ok(swimChart.ops.includes("strokeRect"));

      const makeBird = (regime, stalled, airspeed) => ({
        time: 4.0,
        position: { x: 12.0, y: 5.0 },
        airspeed,
        minSpeed: 8.44,
        pennycuickHz: 7.72,
        activeHz: regime === "hover" ? 45.6 : 7.72,
        wingLoading: 65.4,
        wingspanM: 0.67,
        massKg: 0.4,
        bodyPitchRad: stalled ? -0.3 : 0.1,
        liftN: stalled ? 2.0 : 3.92,
        regime,
        stalled,
        wingAngles: { flapRad: 0.4, pitchRad: 0.1, sweepRad: 0.15, fold: 0.95, phase: 0.2 },
        history: [
          { t: 0.0, x: 0.0, y: 0.5, airspeed: 4.0, regime: "takeoff" },
          { t: 2.0, x: 20.0, y: 6.0, airspeed: 13.0, regime: "cruise" },
          { t: 4.0, x: 35.0, y: 5.0, airspeed, regime },
        ],
      });

      const pigeonScene = makeFakeCanvas(620, 330);
      drawFlyScene(pigeonScene.canvas, makeBird("stall", true, 5.8), { species: "pigeon" });
      assert.ok(pigeonScene.ops.includes("rotate"));
      assert.ok(pigeonScene.ops.includes("roundRect"));

      const humScene = makeFakeCanvas(620, 330);
      const humSnap = makeBird("hover", false, 0.0);
      humSnap.history = [
        { t: 0.0, x: 0.0, y: 1.5, airspeed: 0.0, regime: "hover" },
        { t: 2.0, x: 0.1, y: 1.5, airspeed: 0.0, regime: "hover" },
      ];
      drawFlyScene(humScene.canvas, humSnap, { species: "hummingbird" });
      assert.ok(humScene.ops.includes("ellipse"));

      const flyChart = makeFakeCanvas(460, 330);
      drawFlyChart(flyChart.canvas, makeBird("cruise", false, 13.5), { species: "pigeon" });
      assert.ok(flyChart.ops.includes("strokeRect"));
      assert.ok(flyChart.ops.includes("roundRect"));
    } finally {
      globalThis.window = prevWindow;
    }
  });
});
