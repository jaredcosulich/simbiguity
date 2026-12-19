import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createSeaController, scheduleCpuCompare, yieldTask } from "./controller.js";
import { PRESETS } from "./state.js";

function makeHarness(hash = "#preset=buoy&t=1.0") {
  const calls = [];
  const makeOcean = (opts) => {
    calls.push(["ocean", opts]);
    return {
      setWeatherWind: (v) => calls.push(["weather", v]),
      setShore: (s, z) => calls.push(["shore", s, z]),
      setCamera: (c) => calls.push(["camera", c]),
      setParams: (p) => calls.push(["params", p]),
      uploadMeshes: () => calls.push(["uploadMeshes"]),
      uploadTextures: () => calls.push(["uploadTextures"]),
      step: (dt) => calls.push(["step", dt]),
      encode: (w, h) => { calls.push(["encode", w, h]); return new Uint32Array([1, 2]); },
      free: () => calls.push(["free"]),
      windSpeed: () => 9.0,
      significantHeight: () => 2.1,
      dominantWavelength: () => 85.0,
      phaseSpeed: () => 11.5,
      foamCoverage: () => 0.1,
      buoyHeight: () => 0.2,
      buoyTiltDeg: () => 4.5,
    };
  };
  let currentHash = hash;
  const scheduled = [];
  const doc = {
    getElementById: () => ({ value: "", textContent: "", setAttribute: () => {} }),
    querySelectorAll: () => [],
  };
  const canvas = { width: 0, height: 0 };
  const ctrl = createSeaController({
    doc,
    canvas,
    unsupported: {},
    exec: {},
    waves: { ocean: makeOcean },
    drawFrame: (_exec, words) => calls.push(["drawFrame", words.length]),
    measureCanvas: () => [640, 400],
    seed: 42,
    getHash: () => currentHash,
    scheduleFrame: (cb) => scheduled.push(cb),
    nowMs: () => 1000,
  });
  return {
    ctrl,
    calls,
    canvas,
    scheduled,
    setHash: (h) => { currentHash = h; },
  };
}

describe("createSeaController", () => {
  // Initializes ocean, settles to fixed hash time, uploads textures and skips live loop when frozen.
  it("initializes, settles to fixed time and draws without starting rAF loop", async () => {
    await yieldTask();
    const { ctrl, calls, canvas, scheduled } = makeHarness("#preset=buoy&t=1.0");
    await ctrl.initialize();
    assert.equal(ctrl.isFrozen(), true);
    assert.equal(canvas.width, 640);
    assert.equal(canvas.height, 400);
    assert.equal(scheduled.length, 0);
    const steps = calls.filter((c) => c[0] === "step");
    assert.equal(steps.length, 4);
    assert.ok(calls.some((c) => c[0] === "drawFrame" && c[1] === 2));
  });

  // Orbit and zoom clamp pitch and distance and forward camera updates to WASM.
  it("clamps orbit pitch and zoom distance and updates camera", async () => {
    const { ctrl, calls } = makeHarness("#preset=buoy&t=0.5");
    await ctrl.initialize();
    ctrl.orbit(18, 900);
    assert.equal(ctrl.state.pitch, 1.3);
    ctrl.zoom(100);
    assert.equal(ctrl.state.dist, 80.0);
    ctrl.zoom(0.001);
    assert.equal(ctrl.state.dist, 5.0);
    const lastCam = calls.filter((c) => c[0] === "camera").at(-1)[1];
    assert.equal(lastCam.distance, 5.0);
  });

  // Preset switch frees the old handle, builds a fresh ocean and updates parameters.
  it("rebuilds ocean on preset change and toggles weather wind in place", async () => {
    const { ctrl, calls } = makeHarness("#preset=buoy&t=0.5");
    await ctrl.initialize();
    await ctrl.toggleWeather();
    assert.equal(ctrl.state.weatherWind, true);
    await ctrl.selectPreset(PRESETS.gale);
    assert.equal(ctrl.state.preset, "gale");
    assert.ok(calls.some((c) => c[0] === "free"));
  });

  // Unfrozen startup schedules the live animation frame loop and advances on tick.
  it("starts live animation loop when no fixed time is in the hash", async () => {
    const { ctrl, calls, scheduled } = makeHarness("#preset=dawn");
    await ctrl.initialize();
    assert.equal(ctrl.isFrozen(), false);
    assert.equal(scheduled.length, 1);
    const prevSteps = calls.filter((c) => c[0] === "step").length;
    scheduled[0](1020);
    assert.equal(calls.filter((c) => c[0] === "step").length, prevSteps + 1);
  });

  // Forwards coastal shore slope and position to ocean handles and debounces deferred CPU compare draws.
  it("forwards shore preset parameters and runs scheduleCpuCompare once per tick", async () => {
    const { ctrl, calls } = makeHarness("#preset=shore&t=1.0");
    await ctrl.initialize();
    assert.ok(calls.some((c) => c[0] === "shore" && c[1] > 0.05));

    let scheduled = false;
    let drew = 0;
    const ctx = {
      isScheduled: () => scheduled,
      setScheduled: (v) => { scheduled = v; },
      isComparing: () => true,
      getOcean: () => ({ uploadTextures: () => {}, encode: () => new Uint32Array([1]) }),
      cpuCanvas: { clientWidth: 320, clientHeight: 240, width: 0, height: 0 },
      hasCpuExec: () => true,
      resolveCpuExec: async () => ({ id: "cpu" }),
      drawFrame: () => { drew += 1; },
      unsupported: {},
    };
    scheduleCpuCompare(ctx, [320, 240]);
    scheduleCpuCompare(ctx, [320, 240]);
    assert.equal(scheduled, true);
    await new Promise((r) => setTimeout(r, 15));
    assert.equal(scheduled, false);
    assert.equal(drew, 1);
  });
});
