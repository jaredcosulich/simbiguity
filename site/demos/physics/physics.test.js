// Unit tests for site/demos/physics/physics.js and site/demos/physics/loop.js helpers.

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

import { Integrator, loadPhysics } from "../../js/engines/physics.js";
import { computeDoublePendulumLogDiff, drawEnergyHistory } from "./loop.js";
import {
  CLOTH_SCENES,
  advanceWorldToTime,
  createDemoWorld,
  integratorCode,
  presetStepConfig,
} from "./physics.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const wasmBytes = fs.readFileSync(path.join(__dirname, "../../pkg/simbiguity_physics_wasm.wasm"));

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

describe("presetStepConfig", () => {
  // Uses 240 Hz with 4 substeps per frame for the double pendulum and 60 Hz with 1 substep for other presets.
  it("returns 240 Hz substeps for double_pendulum and 60 Hz default otherwise", () => {
    assert.deepEqual(presetStepConfig("double_pendulum"), { dt: 1 / 240, substepsPerFrame: 4 });
    assert.deepEqual(presetStepConfig("pendulum"), { dt: 1 / 60, substepsPerFrame: 1 });
    assert.deepEqual(presetStepConfig("chain"), { dt: 1 / 60, substepsPerFrame: 1 });
    assert.deepEqual(presetStepConfig(undefined), { dt: 1 / 60, substepsPerFrame: 1 });
  });
});

describe("advanceWorldToTime", () => {
  // Steps the world to the target snapshot time using the preset timestep and returns the step count.
  it("pre-steps using preset timestep for positive finite t", async () => {
    const { World } = await loadPhysics(wasmBytes);
    const doubleSim = createDemoWorld(World, "double_pendulum", 1e-9);
    const pendSim = createDemoWorld(World, "pendulum");
    try {
      const nDouble = advanceWorldToTime(doubleSim, "double_pendulum", 0.5);
      assert.equal(nDouble, 120);
      assert.ok(Math.abs(doubleSim.time - 0.5) < 1e-9);

      const nPend = advanceWorldToTime(pendSim, "pendulum", 1);
      assert.equal(nPend, 60);
      assert.ok(Math.abs(pendSim.time - 1.0) < 1e-9);
    } finally {
      doubleSim.free();
      pendSim.free();
    }
  });

  // Does not step when physics is missing or t is null, zero, negative, or non-finite.
  it("is a no-op for null zero negative or non-finite t", () => {
    let called = 0;
    const sim = { step: () => { called += 1; } };
    assert.equal(advanceWorldToTime(null, "pendulum", 2), 0);
    assert.equal(advanceWorldToTime(sim, "pendulum", null), 0);
    assert.equal(advanceWorldToTime(sim, "pendulum", 0), 0);
    assert.equal(advanceWorldToTime(sim, "pendulum", -1), 0);
    assert.equal(advanceWorldToTime(sim, "pendulum", Number.NaN), 0);
    assert.equal(advanceWorldToTime(sim, "pendulum", Number.POSITIVE_INFINITY), 0);
    assert.equal(called, 0);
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

  // Returns null instead of NaN when positions are missing, too short for two pendulums, or non-finite.
  it("returns null for missing short or non-finite position arrays", () => {
    assert.equal(computeDoublePendulumLogDiff(null), null);
    assert.equal(computeDoublePendulumLogDiff(undefined), null);
    assert.equal(computeDoublePendulumLogDiff(new Float64Array(9)), null);
    assert.equal(computeDoublePendulumLogDiff(new Float64Array(17)), null);

    const bad = new Float64Array(18);
    bad[6] = Number.NaN;
    assert.equal(computeDoublePendulumLogDiff(bad), null);
  });

  // Wraps angular differences across the +/-pi branch cut so nearby opposite-sign angles report their short separation.
  it("wraps angular separation across the pi branch cut", () => {
    const wrapped = new Float64Array(18);
    const eps = 0.01;
    // Pendulum 1 at +pi - eps, Pendulum 2 at -pi + eps -> true separation is 2*eps.
    wrapped[6] = Math.cos(Math.PI - eps);
    wrapped[7] = Math.sin(Math.PI - eps);
    wrapped[15] = Math.cos(-Math.PI + eps);
    wrapped[16] = Math.sin(-Math.PI + eps);
    assert.equal(computeDoublePendulumLogDiff(wrapped), Math.log10(2 * eps).toFixed(2));
  });

  // Reads the real six-particle positions built by the WASM double_pendulum preset rather than a hand-made array.
  it("reads real positions from the WASM double_pendulum preset", async () => {
    const { World } = await loadPhysics(wasmBytes);
    const sim = createDemoWorld(World, "double_pendulum", 1e-9);
    try {
      const pos = sim.positions();
      assert.equal(pos.length, 18);
      assert.equal(computeDoublePendulumLogDiff(pos), "-9.00");
    } finally {
      sim.free();
    }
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
