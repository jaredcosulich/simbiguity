import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  CAMERA_MOVING_WINDOW_MS,
  createIndirectLoop,
  createIndirectRenderer,
  replayIndirectGovernor,
  syncIndirectQuality,
} from "./loop.js";

function makeFakeView(over = {}) {
  const calls = [];
  let readouts = {
    shot: "foyer",
    on: true,
    glow: 1,
    probes: 108,
    rays: 5184,
    ceilingLux: 14,
    ceilingTint: 1.7,
    floorLux: 80,
    seconds: 0,
    effects: { probes: true, ao: true, reflections: true },
    renderScale: 1,
    qualityRungCode: 0,
    qualityRung: "full",
    giScale: 1,
    giSamples: 1,
    shadowResolution: 2048,
    useProbeGi: false,
    ...over,
  };
  return {
    calls,
    setReadouts(next) { readouts = { ...readouts, ...next }; },
    readouts() { return { ...readouts }; },
    reportFrameMs(ms, moving) { calls.push(["reportFrameMs", ms, moving]); },
    setRtGiActive(active) { calls.push(["setRtGiActive", active]); },
    advance(dt) { calls.push(["advance", dt]); readouts.seconds += dt; },
    frame(w, h) { calls.push(["frame", w, h]); return new Uint32Array([1, 2]); },
    packTraceScene() { return new Uint8Array([1, 2, 3, 4]); },
    refitTraceScene() { return new Uint8Array([5, 6]); },
  };
}

describe("replayIndirectGovernor", () => {
  // Returns zero without touching the view when no replay config is supplied.
  it("returns zero when replay is null or empty", () => {
    const view = makeFakeView();
    assert.equal(replayIndirectGovernor(view, null), 0);
    assert.equal(replayIndirectGovernor(view, {}), 0);
    assert.deepEqual(view.calls, []);
  });

  // Replays walk, calm, and still phases in order with accurate moving flags and returns the last frame ms.
  it("replays walk calm and still phases with moving flags", () => {
    const view = makeFakeView();
    const lastMs = replayIndirectGovernor(view, {
      walk: { ms: 40, frames: 2 },
      calm: { ms: 12, frames: 1 },
      still: { ms: 10, frames: 2 },
    });
    assert.equal(lastMs, 10);
    assert.deepEqual(view.calls, [
      ["reportFrameMs", 40, true],
      ["reportFrameMs", 40, true],
      ["reportFrameMs", 12, true],
      ["reportFrameMs", 10, false],
      ["reportFrameMs", 10, false],
    ]);
  });
});

describe("syncIndirectQuality", () => {
  // Pushes giScale, giSamples, and RT GI enable state into WebGPU executors and toggles rtGiActive on the view.
  it("syncs WebGPU GI quality and toggles RT GI when probes or governor change", () => {
    const view = makeFakeView({ giScale: 0.75, giSamples: 0.5, useProbeGi: false });
    const execCalls = [];
    const exec = {
      backend: "webgpu",
      rtGiEnabled: false,
      setGiQuality(q) { execCalls.push(["setGiQuality", q]); },
      setRtGiEnabled(on) { this.rtGiEnabled = on; execCalls.push(["setRtGiEnabled", on]); },
      isRtGiFrameActive() { return this.rtGiEnabled; },
    };
    const state = { effects: { probes: true, ao: true, reflections: true } };

    syncIndirectQuality(exec, view, state, false);
    assert.deepEqual(execCalls, [
      ["setGiQuality", { giScale: 0.75, giSamples: 0.5 }],
      ["setRtGiEnabled", true],
    ]);
    assert.deepEqual(view.calls.at(-1), ["setRtGiActive", true]);

    // Governor probe fallback disables RT GI and tells WASM to resume CPU probes.
    view.setReadouts({ useProbeGi: true });
    syncIndirectQuality(exec, view, state, false);
    assert.equal(exec.rtGiEnabled, false);
    assert.deepEqual(view.calls.at(-1), ["setRtGiActive", false]);
  });

  // Keeps rtGiActive false on non-WebGPU backends or when forceProbes is set.
  it("keeps RT GI inactive on WebGL2 and when forceProbes is enabled", () => {
    const view = makeFakeView();
    const webglExec = { backend: "webgl2" };
    syncIndirectQuality(webglExec, view, { effects: { probes: true } }, false);
    assert.deepEqual(view.calls.at(-1), ["setRtGiActive", false]);

    const wgpuExec = {
      backend: "webgpu",
      rtGiEnabled: true,
      setGiQuality() {},
      setRtGiEnabled(on) { this.rtGiEnabled = on; },
      isRtGiFrameActive() { return this.rtGiEnabled; },
    };
    syncIndirectQuality(wgpuExec, view, { effects: { probes: true } }, true);
    assert.equal(wgpuExec.rtGiEnabled, false);
    assert.deepEqual(view.calls.at(-1), ["setRtGiActive", false]);
  });
});

describe("createIndirectRenderer", () => {
  // Resizes canvas via effectiveDpr, runs paced WebGPU execution, and records frame time.
  it("sizes canvas and draws paced frames on WebGPU and sync frames on WebGL2", async () => {
    const view = makeFakeView();
    const canvas = { clientWidth: 400, clientHeight: 250, width: 0, height: 0 };
    let tickNow = 100;
    let uiSyncCount = 0;
    const wgpuExec = {
      backend: "webgpu",
      rtGiEnabled: false,
      pacedCount: 0,
      syncCount: 0,
      lastWordLen: 0,
      setGiQuality() {},
      setRtGiEnabled(v) { this.rtGiEnabled = v; },
      isRtGiFrameActive() { return false; },
      execute(words) { this.syncCount += 1; this.lastWordLen = words.length; },
      async executePaced(words) { tickNow += 8; this.pacedCount += 1; this.lastWordLen = words.length; },
    };

    const renderer = createIndirectRenderer({
      canvas,
      exec: wgpuExec,
      unsupported: { hidden: true, querySelector: () => ({ textContent: "" }) },
      getView: () => view,
      getState: () => ({ effects: { probes: true } }),
      onUiSync: () => { uiSyncCount += 1; },
      getDpr: () => 2,
      now: () => tickNow,
      locationObj: { search: "", hash: "" },
    });

    assert.equal(await renderer.renderPacedFrame(), true);
    assert.equal(renderer.lastFrameMs(), 8);
    assert.equal(canvas.width > 0 && canvas.height > 0, true);
    assert.equal(wgpuExec.pacedCount, 1);
    assert.equal(wgpuExec.lastWordLen, 2);
    assert.equal(uiSyncCount, 1);

    renderer.renderSyncFrame();
    assert.equal(wgpuExec.syncCount, 1);
    assert.equal(wgpuExec.lastWordLen, 2);
  });

  // Marks refitDirty when a second refit arrives while a refit is already in flight.
  it("coalesces overlapping refit trace sync requests", async () => {
    const view = makeFakeView();
    let releaseUpload;
    const uploadPromise = new Promise((res) => { releaseUpload = res; });
    const exec = {
      backend: "webgpu",
      uploadTraceScene() { return uploadPromise; },
      refitTraceScene() { return uploadPromise; },
    };
    const renderer = createIndirectRenderer({
      canvas: { clientWidth: 320, clientHeight: 200, width: 320, height: 200 },
      exec,
      getView: () => view,
      getState: () => ({ effects: { probes: true } }),
      locationObj: { search: "", hash: "" },
    });

    const first = renderer.syncTrace("refit");
    assert.equal(renderer.isRefitInFlight(), true);
    assert.equal(await renderer.syncTrace("refit"), false);
    assert.equal(renderer.isRefitDirty(), true);
    releaseUpload(true);
    await first;
    assert.equal(renderer.isRefitInFlight(), false);
  });
});

describe("createIndirectLoop", () => {
  // Stops looping when idle on software executors and wakes on motion, light toggle, or error redraw.
  it("idles on software executors and wakes for chandelier fade motion and GPU error redraws", () => {
    const view = makeFakeView({ glow: 1, seconds: 0 });
    let state = { light: true, t: null, effects: { probes: true } };
    let nowMs = 1000;
    let pacedCalls = 0;
    let refitCalls = 0;
    let refitDirty = false;
    let lastMs = 14;
    const renderer = {
      isFrameInFlight: () => false,
      isRefitInFlight: () => false,
      isRefitDirty: () => refitDirty,
      markRefitDirty: () => { refitDirty = true; },
      clearRefitDirty: () => { refitDirty = false; },
      sizeCanvas: () => ({ w: 320, h: 200, resized: false }),
      lastFrameMs: () => lastMs,
      syncTrace: () => { refitCalls += 1; },
      renderPacedFrame: () => { pacedCalls += 1; },
    };
    let errorNeedsRedraw = false;
    let activeNotes = 0;
    let consumedErrors = 0;
    const errorRecovery = {
      needsRedraw: () => errorNeedsRedraw,
      noteActiveFrame: () => { activeNotes += 1; },
      consumeRedraw: () => { consumedErrors += 1; errorNeedsRedraw = false; },
    };
    const costs = [];
    const loop = createIndirectLoop({
      getView: () => view,
      getState: () => state,
      renderer,
      errorRecovery,
      softwareIdleStop: true,
      onCost: (c) => costs.push(c),
      now: () => nowMs,
    });

    loop.resetAfterRebuild(1, null);
    assert.equal(loop.tick(1 / 60), false);
    assert.equal(pacedCalls, 0);

    // Triggering a GPU error redraw wakes one frame and consumes the redraw token.
    errorNeedsRedraw = true;
    assert.equal(loop.tick(1 / 60), true);
    assert.equal(consumedErrors, 1);
    assert.equal(pacedCalls, 1);
    assert.equal(loop.tick(1 / 60), false);

    // Motion marks cameraMoving true inside CAMERA_MOVING_WINDOW_MS and feeds reportFrameMs.
    loop.noteMotion(CAMERA_MOVING_WINDOW_MS);
    assert.equal(loop.tick(1 / 60), true);
    assert.deepEqual(view.calls.at(-1), ["reportFrameMs", 14, true]);
    assert.ok(activeNotes >= 1);

    // Toggling chandelier off triggers live stepping and coalesces a refit when glow changes.
    state = { light: false, t: null, effects: { probes: true } };
    loop.noteLightToggle(1);
    view.setReadouts({ glow: 0.6, seconds: 0.1 });
    nowMs += CAMERA_MOVING_WINDOW_MS + 50;
    assert.equal(loop.tick(0), true);
    assert.equal(refitCalls, 1);
    assert.ok(costs.length > 0);
  });

  // Does not overwrite governor replay state when viewing a frozen #t= snapshot.
  it("preserves replayed governor state on frozen timestamp snapshots", () => {
    const view = makeFakeView({ qualityRungCode: 2, qualityRung: "reduced-gi-samples" });
    const state = { light: true, t: 0, effects: { probes: true } };
    let pacedCalls = 0;
    const renderer = {
      isFrameInFlight: () => false,
      isRefitInFlight: () => false,
      isRefitDirty: () => false,
      markRefitDirty: () => {},
      clearRefitDirty: () => {},
      sizeCanvas: () => ({ w: 320, h: 200, resized: false }),
      lastFrameMs: () => 25,
      syncTrace: () => {},
      renderPacedFrame: () => { pacedCalls += 1; },
    };
    const errorRecovery = {
      needsRedraw: () => false,
      noteActiveFrame: () => {},
      consumeRedraw: () => {},
    };
    const loop = createIndirectLoop({
      getView: () => view,
      getState: () => state,
      renderer,
      errorRecovery,
      softwareIdleStop: false,
      now: () => 1000,
    });
    loop.resetAfterRebuild(1, { walk: { ms: 40, frames: 30 } });
    assert.equal(loop.tick(1 / 60), false);
    assert.equal(pacedCalls, 0);
    assert.deepEqual(view.calls, []);
  });
});
