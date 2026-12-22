// Unit tests for site/demos/physics/physics.js and site/demos/physics/loop.js helpers.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { Integrator } from "../../js/engines/physics.js";
import { computeDoublePendulumLogDiff, drawEnergyHistory } from "./loop.js";
import { CLOTH_SCENES, createDemoWorld, integratorCode } from "./physics.js";

describe("integratorCode", () => {
  // Maps short and long UI integrator names to the engine Integrator enum, defaulting to Velocity Verlet.
  it("maps integrator labels to Integrator enum values", () => {
    assert.equal(integratorCode("symplectic"), Integrator.SYMPLECTIC_EULER);
    assert.equal(integratorCode("symplectic_euler"), Integrator.SYMPLECTIC_EULER);
    assert.equal(integratorCode("explicit"), Integrator.EXPLICIT_EULER);
    assert.equal(integratorCode("explicit_euler"), Integrator.EXPLICIT_EULER);
    assert.equal(integratorCode("verlet"), Integrator.VELOCITY_VERLET);
    assert.equal(integratorCode("unknown"), Integrator.VELOCITY_VERLET);
  });
});

describe("createDemoWorld", () => {
  // Routes every physics demo preset slug (aliases, cloth scenes, oscillators, and fallback) to the right World factory.
  it("delegates each demo preset slug to the matching World static factory", () => {
    const fakeWorld = {
      create: (preset) => ({ kind: "create", preset }),
      doublePendulum: (offset) => ({ kind: "doublePendulum", offset }),
      ballPit: (count) => ({ kind: "ballPit", count }),
      cloth: (n) => ({ kind: "cloth", n }),
      clothScene: (scene) => ({ kind: "clothScene", scene }),
      drivenOscillator: (...args) => ({ kind: "drivenOscillator", args }),
    };

    assert.deepEqual(createDemoWorld(fakeWorld, "spring"), { kind: "create", preset: "spring_mass" });
    assert.deepEqual(createDemoWorld(fakeWorld, "double_pendulum", 1e-6), { kind: "doublePendulum", offset: 1e-6 });
    assert.deepEqual(createDemoWorld(fakeWorld, "ball_pit"), { kind: "ballPit", count: 300 });
    assert.deepEqual(createDemoWorld(fakeWorld, "cloth"), { kind: "cloth", n: 20 });
    for (const scene of Object.keys(CLOTH_SCENES)) {
      assert.deepEqual(createDemoWorld(fakeWorld, scene), { kind: "clothScene", scene });
    }
    assert.deepEqual(createDemoWorld(fakeWorld, "driven_oscillator", 1e-9, 2, 50, 0.5, 3, 7), {
      kind: "drivenOscillator",
      args: [2, 50, 0.5, 3, 7],
    });
    assert.deepEqual(createDemoWorld(fakeWorld, "orbit"), { kind: "create", preset: "orbit" });
    assert.deepEqual(createDemoWorld(fakeWorld, "box_drop"), { kind: "create", preset: "box_drop" });
    assert.deepEqual(createDemoWorld(fakeWorld, "unrecognized"), { kind: "create", preset: "pendulum" });
  });
});

describe("computeDoublePendulumLogDiff", () => {
  // Computes log10 angular difference between the two pendulums and clamps zero difference to -16.00.
  it("computes log10 angular separation and handles identical angles", () => {
    const identical = new Float64Array(18);
    identical[3] = 0; identical[4] = 0; identical[6] = 1; identical[7] = 0;
    identical[12] = 0; identical[13] = 0; identical[15] = 1; identical[16] = 0;
    assert.equal(computeDoublePendulumLogDiff(identical), "-16.00");

    const separated = new Float64Array(18);
    separated[3] = 0; separated[4] = 0; separated[6] = 1; separated[7] = 0;
    separated[12] = 0; separated[13] = 0; separated[15] = 0; separated[16] = 1;
    assert.equal(computeDoublePendulumLogDiff(separated), Math.log10(Math.PI / 2).toFixed(2));
  });
});

describe("drawEnergyHistory", () => {
  // Skips drawing when canvas is missing, lacks a 2D context, or history has fewer than two samples.
  it("handles missing canvas missing context and short history safely", () => {
    assert.doesNotThrow(() => drawEnergyHistory(null, [{ total: 1, kinetic: 0.5 }, { total: 1, kinetic: 0.4 }]));
    assert.doesNotThrow(() => drawEnergyHistory({ getContext: () => null, width: 100, height: 50 }, [{ total: 1, kinetic: 0.5 }, { total: 1, kinetic: 0.4 }]));
    let cleared = 0;
    const canvas = { width: 100, height: 50, getContext: () => ({ clearRect: () => { cleared += 1; } }) };
    drawEnergyHistory(canvas, [{ total: 1, kinetic: 0.5 }]);
    assert.equal(cleared, 0);
  });

  // Clears the canvas and strokes total and kinetic energy polylines across the sample history.
  it("draws total and kinetic energy polylines for valid history", () => {
    let clears = 0;
    let strokeCount = 0;
    const ctx = {
      strokeStyle: "",
      lineWidth: 0,
      clearRect: () => { clears += 1; },
      beginPath: () => {},
      moveTo: () => {},
      lineTo: () => {},
      stroke: () => { strokeCount += 1; },
    };
    const canvas = { width: 200, height: 80, getContext: () => ctx };
    const drawn = drawEnergyHistory(canvas, [
      { total: 10, kinetic: 2 },
      { total: 10, kinetic: 6 },
      { total: 10, kinetic: 10 },
    ]);
    assert.deepEqual(drawn, {
      width: 200,
      height: 80,
      maxE: 10,
      samples: 3,
      seriesColors: ["#1d6fe2", "#e8590c"],
    });
    assert.equal(clears, 1);
    assert.equal(strokeCount, 2);
  });
});
