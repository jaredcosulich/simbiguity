import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { copyForScene } from "./copy.js";
import { formatSliderValues, readoutTextFor } from "./format.js";

describe("copyForScene", () => {
  // Returns complete copy, legend swatches, and defaults for every scene and falls back safely
  it("returns copy with legend and defaults for all four scenes", () => {
    for (const scene of ["double-bridge", "foraging", "slime-mould", "maze"]) {
      const copy = copyForScene(scene);
      assert.ok(copy.title.length > 0);
      assert.ok(copy.blurb.length > 0);
      assert.ok(copy.caption.length > 0);
      assert.ok(Array.isArray(copy.legend) && copy.legend.length >= 2);
      assert.ok(copy.defaults && Number.isFinite(copy.defaults.seed));
    }
    assert.equal(copyForScene("missing").title, copyForScene("double-bridge").title);
  });
});

describe("formatSliderValues", () => {
  // Formats slider strings and switches evaporation max between ant and slime scenes
  it("formats slider labels and adjusts evaporation ceiling for slime mould", () => {
    const ants = formatSliderValues({
      scene: "double-bridge",
      ratio: 2.0,
      evap: 0.015,
      sensor: 5.0,
      mu: 1.0,
    });
    assert.equal(ants.ratioLabel, "2.0×");
    assert.equal(ants.evapLabel, "0.015");
    assert.equal(ants.evapMax, "0.06");
    assert.equal(ants.sensorLabel, "5.0");
    assert.equal(ants.muLabel, "1.0");

    const slime = formatSliderValues({
      scene: "slime-mould",
      ratio: 2.0,
      evap: 0.055,
      sensor: 6.0,
      mu: 1.0,
    });
    assert.equal(slime.evapMax, "0.20");
    assert.equal(slime.evapLabel, "0.055");
  });
});

describe("readoutTextFor", () => {
  // Formats double-bridge readouts and assigns badge-ok once short branch reaches 80 percent
  it("formats double-bridge traffic split and threshold badge classes", () => {
    const converged = readoutTextFor("double-bridge", {
      steps: 450,
      shortBranchShare: 0.92,
      shortBranchAnts: 184,
      longBranchAnts: 16,
      deneubourgPShort: 0.99,
      foodDelivered: 30,
      carryingCount: 12,
    });
    assert.equal(converged.steps, "450");
    assert.equal(converged.share, "92%");
    assert.equal(converged.badges.share, "badge-ok");
    assert.equal(converged.barShortWidth, "92%");
    assert.equal(converged.split, "184 / 16");
    assert.equal(converged.deneubourg, "0.99");

    const early = readoutTextFor("double-bridge", { shortBranchShare: 0.52 });
    assert.equal(early.badges.share, "badge-warn");
  });

  // Formats foraging, slime-mould, and maze readouts including convergence badge
  it("formats foraging, slime mould, and maze readouts cleanly", () => {
    const foraging = readoutTextFor("foraging", {
      steps: 200,
      foodDelivered: 18,
      carryingCount: 7,
      foodTrailMass: 312.44,
      foodX: 76.2,
      foodZ: 49.8,
    });
    assert.equal(foraging["food-mass"], "312.4");
    assert.equal(foraging["food-pos"], "(76, 50)");

    const slime = readoutTextFor("slime-mould", {
      steps: 140,
      foodCount: 8,
      agentCount: 2400,
      totalTrail: 4820.6,
      peakTrail: 19.25,
    });
    assert.equal(slime.oats, "8");
    assert.equal(slime["slime-agents"], "2400");
    assert.equal(slime["slime-mass"], "4821");
    assert.equal(slime["slime-peak"], "19.25");

    const maze = readoutTextFor("maze", {
      steps: 160,
      activeLength: 110.0,
      shortestLength: 110.0,
      lengthRatio: 1.0,
      activeEdges: 11,
      totalEdges: 43,
      mu: 1.0,
    });
    assert.equal(maze["tube-len"], "110.0 m");
    assert.equal(maze.dijkstra, "110.0 m");
    assert.equal(maze["maze-ratio"], "1.000");
    assert.equal(maze.badges["maze-ratio"], "badge-ok");
    assert.equal(maze["tube-edges"], "11 / 43");

    const mazeEarly = readoutTextFor("maze", { lengthRatio: 0 });
    assert.equal(mazeEarly["maze-ratio"], "–");
    assert.equal(mazeEarly.badges["maze-ratio"], "badge-warn");
  });
});
