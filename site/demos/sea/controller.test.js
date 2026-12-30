import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createSeaBenchHook } from "./bench-hook.js";
import {
  applyOrbitDelta,
  applyZoomFactor,
  createOceanHandle,
  drawOceanView,
  needsGpuOceanRebuild,
  runSeaInitialize,
  runSeaLiveLoop,
  settleOceanHandle,
  startSeaPlayback,
  updateOceanHandleParams,
} from "./controller-helpers.js";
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

  // Stops live playback loop and freezes controller at current simulation time.
  it("freezes live playback via stopLoop and preserves elapsed simulation time", async () => {
    const { ctrl, calls, scheduled } = makeHarness("#preset=dawn");
    await ctrl.initialize();
    assert.equal(ctrl.isFrozen(), false);
    ctrl.stopLoop();
    assert.equal(ctrl.isFrozen(), true);
    const stepsAfterStop = calls.filter((c) => c[0] === "step").length;
    scheduled[0](1050);
    assert.equal(calls.filter((c) => c[0] === "step").length, stepsAfterStop);
  });
});

describe("createSeaBenchHook", () => {
  // Runs fixed-step parity measurements across both threaded worker and non-isolated main-thread fallback paths.
  it("measures fixed steps in worker mode and main-thread fallback mode", async () => {
    let stopped = 0;
    let freedWorker = false;
    const workerSteps = [];
    const workerHook = createSeaBenchHook({
      ctrl: { stopLoop: () => { stopped += 1; } },
      waves: {
        ocean: () => ({
          isWorker: true,
          stopLoop: async () => {},
          init: async () => ({}),
          step: async (dt, opts) => {
            workerSteps.push([dt, opts.encode]);
            return { stepMs: 3.1, fingerprintHex: "2778fe3e36e8b82d", threads: 4 };
          },
          free: () => { freedWorker = true; },
        }),
      },
      threads: 4,
      isolated: true,
    });
    const wRes = await workerHook.runFixedSteps({ steps: 3 });
    assert.equal(stopped, 1);
    assert.equal(freedWorker, true);
    assert.equal(wRes.threads, 4);
    assert.equal(wRes.crossOriginIsolated, true);
    assert.equal(wRes.fingerprintHex, "2778fe3e36e8b82d");
    assert.equal(wRes.stepSamplesMs.length, 3);
    assert.deepEqual(workerSteps.map((s) => s[1]), [false, false, false]);

    let freedMain = false;
    let tick = 0;
    const mainHook = createSeaBenchHook({
      ctrl: { stopLoop: () => { stopped += 1; } },
      waves: {
        threads: () => 1,
        ocean: () => ({
          isWorker: false,
          step: () => { tick += 7; },
          fingerprint: () => 0x2778fe3e36e8b82dn,
          free: () => { freedMain = true; },
        }),
      },
      threads: 1,
      isolated: false,
      nowMs: () => tick,
    });
    const mRes = await mainHook.runFixedSteps({ steps: 2 });
    assert.equal(stopped, 2);
    assert.equal(freedMain, true);
    assert.equal(mRes.threads, 1);
    assert.equal(mRes.crossOriginIsolated, false);
    assert.equal(mRes.fingerprintHex, "2778fe3e36e8b82d");
    assert.equal(mRes.stepSamplesMs.length, 2);
  });
});

describe("controller-helpers", () => {
  // Directly exercises orbit/zoom clamping, GPU rebuild detection, settle stepping, and live/playback loops.
  it("clamps orbit and zoom detects GPU rebuilds settles handles and drives live playback", async () => {
    const orbited = applyOrbitDelta({ yaw: 0, pitch: 0.5 }, 90, 500);
    assert.ok(Math.abs(orbited.yaw - Math.PI / 2) < 1e-9);
    assert.equal(orbited.pitch, 1.3);
    assert.equal(applyZoomFactor({ dist: 10 }, 20).dist, 80.0);
    assert.equal(applyZoomFactor({ dist: 10 }, 0.1).dist, 5.0);

    assert.equal(needsGpuOceanRebuild(false, 256, "auto", { gpuRes: 256, simMode: "auto" }, {}), false);
    assert.equal(needsGpuOceanRebuild(false, 256, "auto", { gpuRes: 512, simMode: "auto" }, {}), true);
    assert.equal(needsGpuOceanRebuild(false, 256, "auto", { gpuRes: 256, simMode: "auto" }, { wind: 12 }), true);

    const steps = [];
    let t = 10;
    const settled = await settleOceanHandle({ step: (dt) => { steps.push(dt); t += 2; } }, 0.5, () => t);
    assert.equal(steps.length, 2);
    assert.equal(settled.simTime, 0.5);
    assert.equal(settled.lastStepMs, 2);

    const ticks = [];
    const frames = [];
    runSeaLiveLoop({
      isFrozen: () => false,
      hasOcean: () => true,
      stepOnce: (dt) => ticks.push(dt),
      scheduleFrame: (cb) => frames.push(cb),
      nowMs: () => 100,
    });
    assert.equal(frames.length, 1);
    frames[0](120);
    assert.equal(ticks.length, 1);
    assert.ok(Math.abs(ticks[0] - 0.02) < 1e-9);

    const mainSteps = [];
    const pbFrames = [];
    const loop = startSeaPlayback({
      ocean: { isWorker: false, step: (dt) => mainSteps.push(dt) },
      pacer: {},
      measureCanvas: () => [320, 200],
      scheduleFrame: (cb) => pbFrames.push(cb),
      nowMs: () => 200,
      isFrozen: () => false,
      stopWorkerLoop: () => {},
      onMainStep: (dt) => mainSteps.push(["cb", dt]),
      draw: () => mainSteps.push("draw"),
    });
    assert.equal(loop, null);
    pbFrames[0](216);
    assert.ok(mainSteps.includes("draw"));
  });

  // Directly exercises handle creation, parameter updates, view drawing, and initialization sequence.
  it("creates handles updates params draws ocean views and runs initialization", async () => {
    const events = [];
    const fakeOcean = {
      isWorker: false,
      setWeatherWind: (w) => events.push(["weather", w]),
      setShore: (s, z) => events.push(["shore", s, z]),
      setCamera: (c) => events.push(["camera", c]),
      setParams: (p) => events.push(["params", p]),
      uploadMeshes: () => events.push(["uploadMeshes"]),
      encode: (w, h) => { events.push(["encode", w, h]); return new Uint32Array([7]); },
      windSpeed: () => 9,
      significantHeight: () => 2,
      dominantWavelength: () => 80,
      phaseSpeed: () => 11,
      foamCoverage: () => 0.1,
      buoyHeight: () => 0.1,
      buoyTiltDeg: () => 3,
    };
    const state = { wind: 9, depth: 80, fetch: 250000, hour: 18, weatherWind: false, shoreSlope: 0, shoreZ: -12, fixedTime: 0.25, compare: false };
    const created = createOceanHandle({
      waves: { ocean: () => fakeOcean },
      state,
      seed: 42,
      currentCamera: () => ({ yaw: 0, pitch: 0.2, distance: 15, targetY: 1 }),
      exec: {},
      activeCpuExec: null,
    });
    assert.equal(created, fakeOcean);
    await updateOceanHandleParams(created, { ...state, wind: 11 }, () => [320, 200], () => events.push(["syncCam"]));
    assert.ok(events.some((e) => e[0] === "params" && e[1].windSpeed === 11));
    assert.ok(events.some((e) => e[0] === "syncCam"));

    const canvas = { width: 0, height: 0 };
    const doc = { getElementById: () => ({ textContent: "", setAttribute: () => {}, value: "" }), querySelectorAll: () => [] };
    drawOceanView({
      doc,
      canvas,
      exec: {},
      ocean: created,
      state,
      simTime: 0.25,
      lastCpuStepMs: 3.0,
      gpuBridge: { stepOrFallback: () => events.push(["gpuStep"]), badgeState: () => ({ label: "CPU", detail: "" }) },
      drawFrame: (_e, words) => events.push(["drawFrame", words.length]),
      measureCanvas: () => [320, 200],
      unsupported: {},
      overrideWords: null,
      scheduleCompare: () => events.push(["compare"]),
    });
    assert.equal(canvas.width, 320);
    assert.equal(canvas.height, 200);
    assert.ok(events.some((e) => e[0] === "drawFrame" && e[1] === 1));

    let initTrace = "";
    const syncedControls = new Map();
    const initDoc = {
      getElementById: (id) => {
        if (!syncedControls.has(id)) syncedControls.set(id, { value: "", textContent: "", setAttribute: () => {} });
        return syncedControls.get(id);
      },
      querySelectorAll: () => [],
    };
    await runSeaInitialize({
      buildOcean: () => { initTrace += "build>"; },
      advanceTo: async (t) => { initTrace += `advance(${t})>`; },
      gpuBridge: { ensureOcean: async () => { initTrace += "ensureGpu>"; } },
      doc: initDoc,
      stateRef: () => state,
      resolveCpuExec: async () => null,
      ensureCpuExec: null,
      cpuCanvas: null,
      getActiveCpuExec: () => null,
      getOcean: () => created,
      measureCanvas: () => [320, 200],
      drawFrame: () => {},
      unsupported: {},
      draw: () => { initTrace += "draw>"; },
      startLoop: () => { initTrace += "startLoop"; },
    });
    assert.equal(initTrace, "build>advance(0.25)>ensureGpu>draw>startLoop");
    assert.equal(syncedControls.get("wind")?.value, "9");
    assert.equal(syncedControls.get("wind-out")?.textContent, "9.0 m/s");
  });
});
