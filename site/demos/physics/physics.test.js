// Unit tests for site/demos/physics/physics.js and site/demos/physics/loop.js helpers.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { Integrator } from "../../js/engines/physics.js";
import {
  computeDoublePendulumLogDiff,
  drawEnergyHistory,
  formatHangingChainReadout,
  formatTennisRacketReadout,
} from "./loop.js";
import {
  CLOTH_SCENES,
  advanceWorldToTime,
  applyDemoParams,
  createDemoWorld,
  integratorCode,
  presetStepConfig,
} from "./physics.js";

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
    assert.deepEqual(createDemoWorld(fakeWorld, "hanging_chain"), { kind: "clothScene", scene: "hanging_chain" });
    assert.deepEqual(createDemoWorld(fakeWorld, "orbit"), { kind: "create", preset: "orbit" });
    assert.deepEqual(createDemoWorld(fakeWorld, "tennis_racket"), { kind: "create", preset: "tennis_racket" });
    assert.deepEqual(createDemoWorld(fakeWorld, "box_drop"), { kind: "create", preset: "box_drop" });
    assert.deepEqual(createDemoWorld(fakeWorld, "unrecognized"), { kind: "create", preset: "pendulum" });
  });
});

describe("presetStepConfig", () => {
  // Uses 240 Hz with 4 substeps per frame for double_pendulum and tennis_racket, and 60 Hz with 1 substep otherwise.
  it("returns 240 Hz substeps for double_pendulum and 60 Hz default otherwise", () => {
    assert.deepEqual(presetStepConfig("double_pendulum"), { dt: 1 / 240, substepsPerFrame: 4 });
    assert.deepEqual(presetStepConfig("tennis_racket"), { dt: 1 / 240, substepsPerFrame: 4 });
    assert.deepEqual(presetStepConfig("pendulum"), { dt: 1 / 60, substepsPerFrame: 1 });
    assert.deepEqual(presetStepConfig("chain"), { dt: 1 / 60, substepsPerFrame: 1 });
    assert.deepEqual(presetStepConfig(undefined), { dt: 1 / 60, substepsPerFrame: 1 });
  });
});

describe("advanceWorldToTime", () => {
  // Steps the world to the target snapshot time using the preset timestep and returns the step count.
  it("pre-steps using preset timestep for positive finite t", () => {
    const makeFakeSim = () => ({
      time: 0,
      dts: [],
      step(dt) {
        this.dts.push(dt);
        this.time += dt;
      },
    });
    const doubleSim = makeFakeSim();
    const pendSim = makeFakeSim();

    const nDouble = advanceWorldToTime(doubleSim, "double_pendulum", 0.5);
    assert.equal(nDouble, 120);
    assert.ok(Math.abs(doubleSim.time - 0.5) < 1e-9);
    assert.equal(doubleSim.dts[0], 1 / 240);

    const nPend = advanceWorldToTime(pendSim, "pendulum", 1);
    assert.equal(nPend, 60);
    assert.ok(Math.abs(pendSim.time - 1.0) < 1e-9);
    assert.equal(pendSim.dts[0], 1 / 60);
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
  // Computes -9.00 for a 1e-9 rad lower-rod offset matching the double_pendulum initial configuration.
  it("formats a 1e-9 radian lower-rod offset as -9.00", () => {
    const offset = 1e-9;
    const release = Math.PI / 4;
    const midX = 2 * Math.cos(release);
    const midY = 5 + 2 * Math.sin(release);
    const pos = new Float64Array(18);
    pos[3] = midX; pos[4] = midY;
    pos[6] = midX + 2 * Math.cos(release); pos[7] = midY + 2 * Math.sin(release);
    pos[12] = midX; pos[13] = midY;
    pos[15] = midX + 2 * Math.cos(release + offset); pos[16] = midY + 2 * Math.sin(release + offset);
    assert.equal(computeDoublePendulumLogDiff(pos), "-9.00");
  });
});

describe("formatTennisRacketReadout", () => {
  // Formats live flip interval beside the Landau closed-form prediction and handles pending or missing readouts.
  it("formats live and Landau flip intervals and handles pending values", () => {
    assert.equal(
      formatTennisRacketReadout({ live: 1.6031, landau: 1.603897 }),
      "flips every 1.60 s (Landau: 1.604 s)",
    );
    assert.equal(
      formatTennisRacketReadout({ live: null, landau: 1.603897 }),
      "flips every — s (Landau: 1.604 s)",
    );
    assert.equal(formatTennisRacketReadout({ live: null, landau: null }), null);
    assert.equal(formatTennisRacketReadout(null), null);
  });
});

describe("formatHangingChainReadout", () => {
  // Formats live hanging-chain swing period beside Bernoulli's closed-form prediction and handles pending or missing readouts.
  it("formats live and Bernoulli chain periods and handles pending values", () => {
    assert.equal(
      formatHangingChainReadout({ live: 1.6689, bernoulli: 1.668368 }),
      "period 1.67 s (Bernoulli: 1.668 s)",
    );
    assert.equal(
      formatHangingChainReadout({ live: null, bernoulli: 1.668368 }),
      "period — s (Bernoulli: 1.668 s)",
    );
    assert.equal(formatHangingChainReadout({ live: null, bernoulli: null }), null);
    assert.equal(formatHangingChainReadout(null), null);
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

describe("applyDemoParams", () => {
  // Applies pendulum angle, integrator, time scale, restitution, friction, and optional wind to the physics world.
  it("applies pendulum angle and common parameters to pendulum preset", () => {
    const calls = [];
    const sim = {
      setPendulumAngle: (a) => calls.push(["angle", a]),
      setCradleSpeed: (s) => calls.push(["speed", s]),
      setIntegrator: (i) => calls.push(["integrator", i]),
      setTimeScale: (t) => calls.push(["timeScale", t]),
      setRestitution: (r) => calls.push(["restitution", r]),
      setFriction: (f) => calls.push(["friction", f]),
      setWind: (w) => calls.push(["wind", w]),
    };
    applyDemoParams(sim, {
      preset: "pendulum",
      angle: 5,
      speed: 60,
      integrator: "explicit",
      timeScale: 2,
      restitution: 0.9,
      friction: 0.2,
      wind: null,
    });
    assert.deepEqual(calls, [
      ["angle", 5],
      ["integrator", Integrator.EXPLICIT_EULER],
      ["timeScale", 2],
      ["restitution", 0.9],
      ["friction", 0.2],
    ]);
  });

  // Applies cradle striker speed and wind when configured for cradle and cloth presets.
  it("applies cradle speed for cradle preset and wind when set", () => {
    const calls = [];
    const sim = {
      setPendulumAngle: (a) => calls.push(["angle", a]),
      setCradleSpeed: (s) => calls.push(["speed", s]),
      setIntegrator: (i) => calls.push(["integrator", i]),
      setTimeScale: (t) => calls.push(["timeScale", t]),
      setRestitution: (r) => calls.push(["restitution", r]),
      setFriction: (f) => calls.push(["friction", f]),
      setWind: (w) => calls.push(["wind", w]),
    };
    applyDemoParams(sim, {
      preset: "cradle",
      angle: 90,
      speed: 60,
      integrator: "verlet",
      timeScale: 1,
      restitution: 1,
      friction: 0,
      wind: 3.5,
    });
    assert.deepEqual(calls, [
      ["speed", 60],
      ["integrator", Integrator.VELOCITY_VERLET],
      ["timeScale", 1],
      ["restitution", 1],
      ["friction", 0],
      ["wind", 3.5],
    ]);
  });
});
