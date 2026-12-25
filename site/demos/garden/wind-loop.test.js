import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { applySceneOverrides, createWindLoop } from "./wind-loop.js";
import { defaultSceneState } from "./state.js";

describe("createWindLoop", () => {
  // Does not schedule frames when wind animation is inactive or still mode is enabled.
  it("stays idle when wind loop is inactive", () => {
    let scheduled = 0;
    const loop = createWindLoop({
      isActive: () => false,
      onTick: () => {},
      requestFrame: () => ++scheduled,
      cancelFrame: () => {},
    });
    loop.ensure();
    assert.equal(scheduled, 0);
  });

  // Steps with 1/60 s on the first tick, clamps large frame deltas, and prevents duplicate rAF registrations.
  it("steps with clamped delta time and avoids duplicate frames", () => {
    const queue = [];
    const cancelled = [];
    const dts = [];
    let active = true;
    let nextId = 1;

    const loop = createWindLoop({
      isActive: () => active,
      onTick: (dt) => dts.push(dt),
      requestFrame: (fn) => {
        const id = nextId++;
        queue.push({ id, fn });
        return id;
      },
      cancelFrame: (id) => cancelled.push(id),
    });

    loop.ensure();
    loop.ensure();
    assert.equal(queue.length, 1);

    // First frame uses 1/60 s fallback.
    queue.shift().fn(1000);
    assert.ok(Math.abs(dts[0] - 1 / 60) < 1e-9);
    assert.equal(queue.length, 1);

    // Tiny delta clamps up to 0.004 s.
    queue.shift().fn(1001);
    assert.equal(dts[1], 0.004);

    // Huge delta clamps down to 0.05 s.
    queue.shift().fn(2000);
    assert.equal(dts[2], 0.05);

    // Stopping cancels pending frame and resets timing state.
    loop.stop();
    assert.deepEqual(cancelled, [4]);

    // Becoming inactive stops rescheduling on ensure.
    active = false;
    loop.ensure();
    assert.equal(queue.length, 1);
  });

  // Drops a pending tick cleanly when the loop becomes inactive before the frame fires.
  it("skips tick execution if wind becomes inactive before callback runs", () => {
    let pending = null;
    let active = true;
    let ticks = 0;

    const loop = createWindLoop({
      isActive: () => active,
      onTick: () => { ticks += 1; },
      requestFrame: (fn) => { pending = fn; return 1; },
      cancelFrame: () => {},
    });

    loop.ensure();
    active = false;
    pending(100);
    assert.equal(ticks, 0);
  });
});

describe("applySceneOverrides", () => {
  // Skips all setter calls when state matches scene defaults.
  it("skips setters when state equals scene defaults", () => {
    const calls = [];
    const sim = {
      setCompetition: (c) => calls.push(["comp", c]),
      setSeason: (d, t) => calls.push(["season", d, t]),
      setSunHour: (h) => calls.push(["hour", h]),
      setWind: (w) => calls.push(["wind", w]),
      stepWind: (dt) => calls.push(["step", dt]),
    };
    applySceneOverrides(sim, defaultSceneState("birch-breeze"));
    assert.deepEqual(calls, []);
  });

  // Applies non-default competition, season, sun hour, and positive wind overrides with warm-up stepping.
  it("applies modified overrides and warms up positive wind", () => {
    const calls = [];
    const sim = {
      setCompetition: (c) => calls.push(["comp", c]),
      setSeason: (d, t) => calls.push(["season", d, t]),
      setSunHour: (h) => calls.push(["hour", h]),
      setWind: (w) => calls.push(["wind", w]),
      stepWind: (dt) => calls.push(["step", dt]),
    };
    applySceneOverrides(sim, {
      ...defaultSceneState("field-oak"),
      competition: "stand",
      doy: 286,
      temp: 8,
      hour: 16.5,
      wind: 12,
    });
    assert.deepEqual(calls, [
      ["comp", "stand"],
      ["season", 286, 8],
      ["hour", 16.5],
      ["wind", 12],
      ["step", 1.8],
    ]);
  });

  // Applies zero wind override on a windy scene without stepping wind forward.
  it("applies still air override without stepping wind", () => {
    const log = [];
    const sim = {
      setCompetition: () => log.push(["comp"]),
      setSeason: () => log.push(["season"]),
      setSunHour: () => log.push(["hour"]),
      setWind: (w) => log.push(["wind", w]),
      stepWind: (dt) => log.push(["step", dt]),
      setDrought: (d) => log.push(["drought", d]),
      recorded: () => log.slice(),
    };
    applySceneOverrides(sim, {
      ...defaultSceneState("meadow-gusts"),
      wind: 0,
      drought: 0.75,
    });
    assert.deepEqual(sim.recorded(), [["wind", 0], ["drought", 0.75]]);
  });

  // Applies non-default fall mode and single-drop probe kind overrides on fall scenes.
  it("applies fall mode and probe overrides on autumn fall scenes", () => {
    const calls = [];
    const sim = {
      setCompetition: () => {},
      setSeason: () => {},
      setSunHour: () => {},
      setWind: (w) => calls.push(["wind", w]),
      stepWind: (dt) => calls.push(["step", dt]),
      setFallMode: (m) => calls.push(["fallMode", m]),
      dropSingle: (k) => calls.push(["dropSingle", k]),
    };
    applySceneOverrides(sim, {
      ...defaultSceneState("autumn-fall"),
      wind: 5.5,
      fallMode: "compare",
      probeKind: "samara",
    });
    assert.deepEqual(calls, [
      ["wind", 5.5],
      ["step", 1.8],
      ["fallMode", "compare"],
      ["dropSingle", "samara"],
    ]);
  });

  // Applies a non-null camera distance override via sim.zoom scaled by the preset default distance.
  it("applies dist camera override via sim zoom", () => {
    const zoomed = [];
    const sim = {
      setCompetition: () => {},
      setSeason: () => {},
      setSunHour: () => {},
      setWind: () => {},
      stepWind: () => {},
      zoom: (ratio) => zoomed.push(ratio),
    };
    applySceneOverrides(sim, { ...defaultSceneState("meadow-gusts"), dist: 80 });
    assert.equal(zoomed.length, 1);
    assert.ok(Math.abs(zoomed[0] - 80 / 12.6) < 1e-9);

    applySceneOverrides(sim, { ...defaultSceneState("field-oak"), dist: 35 });
    assert.equal(zoomed.length, 2);
    assert.ok(Math.abs(zoomed[1] - 35 / 17.5) < 1e-9);
  });
});
