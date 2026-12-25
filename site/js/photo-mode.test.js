// Unit tests for site/js/photo-mode.js, site/js/photo-mode-hud.js, and
// site/js/photo-mode-runner.js: HUD formatting, adaptive slice timing,
// power-of-two checkpoints, instant motion cancellation, and convergence.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  PHOTO_MAX_CSS_HEIGHT,
  PHOTO_MAX_CSS_WIDTH,
  adaptPassesPerFrame,
  capPhotoDimensions,
  clampPassesToCheckpoint,
  createAutoPhotoMode,
  formatPhotoHud,
  isPowerOfTwoAtLeast,
  readPhotoUrlFlags,
} from "./photo-mode.js";
import { measureCanvasCssSize, writePhotoHud } from "./photo-mode-hud.js";
import {
  probePhotoGpu,
  startPhotoSession,
  stepPhotoSession,
  unavailablePhotoState,
} from "./photo-mode-runner.js";

function makeFakeDoc(hudId = "r-photo") {
  const hud = { textContent: "" };
  const dataset = {};
  return {
    hud,
    dataset,
    doc: {
      body: { dataset },
      getElementById: (id) => (id === hudId ? hud : null),
    },
  };
}

function makeFakeCanvas(w = 1440, h = 900) {
  return {
    clientWidth: w,
    clientHeight: h,
    width: w,
    height: h,
    hidden: true,
    style: { opacity: "0", transition: "" },
  };
}

function flushMicrotasks() {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

describe("photo-mode-hud pure helpers", () => {
  // Verifies power-of-two checkpoint detection respects the minimum spp threshold.
  it("detects power of two checkpoints at or above min spp", () => {
    assert.equal(isPowerOfTwoAtLeast(4), false);
    assert.equal(isPowerOfTwoAtLeast(7), false);
    assert.equal(isPowerOfTwoAtLeast(8), true);
    assert.equal(isPowerOfTwoAtLeast(12), false);
    assert.equal(isPowerOfTwoAtLeast(16), true);
    assert.equal(isPowerOfTwoAtLeast(256), true);
    assert.equal(isPowerOfTwoAtLeast(4, 4), true);
  });

  // Verifies CSS dimension capping preserves aspect ratio and leaves smaller canvases unchanged.
  it("caps photo dimensions while preserving aspect ratio", () => {
    assert.deepEqual(capPhotoDimensions(1440, 900), [1440, 900]);
    assert.deepEqual(capPhotoDimensions(3200, 1800), [1600, 900]);
    assert.deepEqual(capPhotoDimensions(2000, 2000), [1000, 1000]);
    assert.deepEqual(capPhotoDimensions(0, -10), [1, 1]);
    assert.equal(PHOTO_MAX_CSS_WIDTH, 1600);
    assert.equal(PHOTO_MAX_CSS_HEIGHT, 1000);
  });

  // Verifies adaptive pass count doubles under 6 ms, holds between 6 and 12 ms, and halves above 12 ms.
  it("adapts passes per frame to stay inside the 6 to 12 ms slice window", () => {
    assert.equal(adaptPassesPerFrame(1, 3.0), 2);
    assert.equal(adaptPassesPerFrame(4, 5.5), 8);
    assert.equal(adaptPassesPerFrame(8, 9.0), 8);
    assert.equal(adaptPassesPerFrame(8, 15.0), 4);
    assert.equal(adaptPassesPerFrame(1, 25.0), 1);
    assert.equal(adaptPassesPerFrame(16, 1.0, 16), 16);
    assert.equal(adaptPassesPerFrame(3, NaN), 3);
  });

  // Verifies pass clamping never skips power-of-two checkpoints or overshoots maxSpp.
  it("clamps requested passes to the next doubling checkpoint and max spp", () => {
    assert.equal(clampPassesToCheckpoint(0, 16, 256), 8);
    assert.equal(clampPassesToCheckpoint(6, 4, 256), 2);
    assert.equal(clampPassesToCheckpoint(8, 16, 256), 8);
    assert.equal(clampPassesToCheckpoint(16, 8, 256), 8);
    assert.equal(clampPassesToCheckpoint(254, 8, 256), 2);
    assert.equal(clampPassesToCheckpoint(256, 8, 256), 0);
  });

  // Verifies URL flag parser reads query and hash overrides while defaulting both flags to false.
  it("parses photoAllowFallback and photoForceUnavailable from search and hash", () => {
    assert.deepEqual(readPhotoUrlFlags({ search: "", hash: "" }), {
      allowFallback: false,
      forceUnavailable: false,
    });
    assert.deepEqual(
      readPhotoUrlFlags({ search: "?photoAllowFallback=1", hash: "#photoForceUnavailable=true" }),
      { allowFallback: true, forceUnavailable: true },
    );
  });

  // Verifies formatPhotoHud and writePhotoHud produce exact readout strings and body dataset keys.
  it("formats HUD strings for every photo mode status and updates dataset attributes", () => {
    assert.equal(formatPhotoHud(null), "Photo: Live");
    assert.equal(formatPhotoHud({ status: "live" }), "Photo: Live");
    assert.equal(formatPhotoHud({ status: "waiting" }), "Photo: waiting for a still scene");
    assert.equal(formatPhotoHud({ status: "unavailable" }), "Photo: unavailable (no hardware WebGPU)");
    assert.equal(formatPhotoHud({ status: "refining", spp: 12, noise: null }), "Photo: refining, 12 spp");
    assert.equal(
      formatPhotoHud({ status: "refining", spp: 48, noise: 0.031 }),
      "Photo: refining, 48 spp, noise 3.1 %",
    );
    assert.equal(
      formatPhotoHud({ status: "done", spp: 64, noise: 0.019, elapsedSec: 3.4 }),
      "Photo: done, noise 1.9 % in 3.4 s",
    );
    assert.equal(
      formatPhotoHud({ status: "done", spp: 256, noise: null, elapsedSec: 5.0 }),
      "Photo: done, 256 spp in 5.0 s",
    );

    const { doc, hud, dataset } = makeFakeDoc("r-photo");
    writePhotoHud(doc, "r-photo", {
      status: "refining",
      spp: 32,
      noise: 0.025,
      elapsedSec: 1.25,
      lastPassMs: 4.5,
    });
    assert.equal(hud.textContent, "Photo: refining, 32 spp, noise 2.5 %");
    assert.equal(dataset.photoStatus, "refining");
    assert.equal(dataset.photoSpp, "32");
    assert.equal(dataset.photoNoise, "0.0250");
    assert.equal(dataset.photoElapsedSec, "1.250");
    assert.equal(dataset.photoPassMs, "4.50");

    assert.deepEqual(measureCanvasCssSize(null, null), [640, 400]);
    assert.deepEqual(measureCanvasCssSize({ clientWidth: 2400, clientHeight: 1500 }, null), [1600, 1000]);
  });
});

describe("photo-mode-runner helpers", () => {
  // Verifies probePhotoGpu maps supported booleans and thrown errors cleanly.
  it("probes hardware WebGPU availability and converts rejections to false", async () => {
    assert.equal(
      await probePhotoGpu({ probeGpu: async () => ({ supported: true }), allowFallback: false }),
      true,
    );
    assert.equal(
      await probePhotoGpu({ probeGpu: async () => ({ supported: false }), allowFallback: false }),
      false,
    );
    assert.equal(
      await probePhotoGpu({
        probeGpu: async () => { throw new Error("boom"); },
        allowFallback: false,
      }),
      false,
    );
    assert.equal(unavailablePhotoState().status, "unavailable");
  });

  // Verifies startPhotoSession and stepPhotoSession enforce cpuless creation, staleness, and convergence.
  it("starts a cpuless session and steps to convergence with doubling noise", async () => {
    let paused = 0;
    let presented = 0;
    let spp = 0;
    const photoCanvas = makeFakeCanvas(320, 200);
    const view = {
      photoNoiseTarget: () => 0.02,
      photoMaxSpp: () => 64,
      photoNoise: () => 0.015,
    };
    const fakeSession = {
      backend: "webgpu",
      adapterInfo: { description: "Test GPU" },
      async step({ passes }) {
        spp += passes;
        return { backend: "webgpu", passesCompleted: spp, lastPassGpuMs: 2.0, lost: false };
      },
      async presentToCanvas() { presented += 1; },
      async readFloatImage() { return { width: 4, height: 4, rgb: new Float32Array(4 * 4 * 3) }; },
      destroy() {},
    };
    let capturedOpts = null;
    const started = await startPhotoSession({
      activeView: view,
      liveCanvas: makeFakeCanvas(320, 200),
      photoCanvas,
      maxWidth: 1600,
      maxHeight: 1000,
      createSession: async (opts) => { capturedOpts = opts; return fakeSession; },
      gpu: undefined,
      allowFallback: false,
      isStale: () => false,
      onPauseLive: () => { paused += 1; },
    });
    assert.equal(capturedOpts.cpuless, true);
    assert.equal(paused, 1);
    assert.equal(started.noiseTarget, 0.02);
    assert.equal(started.maxSpp, 64);

    // Step 1 reaches spp=8 (first checkpoint snapshot).
    const s1 = await stepPhotoSession({
      session: started.session,
      activeView: view,
      photoCanvas,
      state: { status: "refining", spp: 0, noise: null, adapter: null },
      passesPerFrame: 8,
      maxSpp: 64,
      noiseTarget: 0.02,
      traceStartMs: 100,
      prevSnapshot: null,
      now: () => 150,
      isStale: () => false,
      onShowOverlay: () => {},
      onPresent: () => {},
    });
    assert.equal(s1.converged, false);
    assert.equal(s1.nextState.spp, 8);
    assert.equal(s1.nextSnapshot.spp, 8);
    assert.equal(presented, 1);

    // Step 2 reaches spp=16 (second checkpoint -> doubling noise = 0.015 <= 0.02 -> converged).
    const s2 = await stepPhotoSession({
      session: started.session,
      activeView: view,
      photoCanvas,
      state: s1.nextState,
      passesPerFrame: 8,
      maxSpp: 64,
      noiseTarget: 0.02,
      traceStartMs: 100,
      prevSnapshot: s1.nextSnapshot,
      now: () => 250,
      isStale: () => false,
      onShowOverlay: () => {},
      onPresent: () => {},
    });
    assert.equal(s2.converged, true);
    assert.equal(s2.nextState.status, "done");
    assert.equal(s2.nextState.noise, 0.015);
  });
});

describe("createAutoPhotoMode acceptance checks", () => {
  // Verifies acceptance value photo_mode_cancels_on_motion_within_one_frame and photo_resume_live_ms.
  it("photo_mode_cancels_on_motion_within_one_frame", async () => {
    const { doc, hud } = makeFakeDoc("r-photo");
    const photoCanvas = makeFakeCanvas(640, 400);
    let phase = 2;
    let destroyed = 0;
    let paused = 0;
    let resumed = 0;
    let clock = 0;

    const ctrl = createAutoPhotoMode({
      view: {
        photoStill: () => phase,
        photoNoiseTarget: () => 0.02,
        photoMaxSpp: () => 256,
        photoNoise: () => 0.05,
      },
      photoCanvas,
      liveCanvas: makeFakeCanvas(640, 400),
      doc,
      hudId: "r-photo",
      autoStart: false,
      now: () => clock,
      probeGpu: async () => ({ supported: true }),
      onPauseLive: () => { paused += 1; },
      onResumeLive: () => { resumed += 1; },
      createSession: async () => ({
        backend: "webgpu",
        adapterInfo: { description: "Mock GPU" },
        async step({ passes }) {
          return { backend: "webgpu", passesCompleted: passes, lastPassGpuMs: 4.0, lost: false };
        },
        async presentToCanvas() {},
        async readFloatImage() { return { width: 4, height: 4, rgb: new Float32Array(48) }; },
        destroy() { destroyed += 1; },
      }),
    });

    // Frame 1 creates session; frame 2 traces & shows overlay.
    ctrl.stepFrame();
    await flushMicrotasks();
    ctrl.stepFrame();
    await flushMicrotasks();
    assert.equal(photoCanvas.hidden, false);
    assert.equal(ctrl.isLivePaused(), true);
    assert.equal(paused, 1);

    // Motion arrives: phase drops to 0. Must cancel, hide overlay, and destroy session in <= 1 frame.
    phase = 0;
    ctrl.stepFrame();
    assert.equal(photoCanvas.hidden, true);
    assert.equal(destroyed, 1);
    assert.equal(resumed, 1);
    assert.equal(ctrl.isLivePaused(), false);
    assert.equal(hud.textContent, "Photo: Live");
  });

  // Verifies acceptance value photo_resume_live_ms: motion resumes the live renderer within 16.7 ms.
  it("photo_resume_live_ms", async () => {
    const { doc } = makeFakeDoc("r-photo");
    const photoCanvas = makeFakeCanvas(640, 400);
    let resumedAt = -1;
    const ctrl = createAutoPhotoMode({
      view: {
        photoStill: () => 2,
        photoNoiseTarget: () => 0.02,
        photoMaxSpp: () => 256,
        photoNoise: () => 0.05,
      },
      photoCanvas,
      liveCanvas: makeFakeCanvas(640, 400),
      doc,
      hudId: "r-photo",
      autoStart: false,
      probeGpu: async () => ({ supported: true }),
      onResumeLive: () => { resumedAt = performance.now(); },
      createSession: async () => ({
        backend: "webgpu",
        adapterInfo: { description: "Mock GPU" },
        async step({ passes }) {
          return { backend: "webgpu", passesCompleted: passes, lastPassGpuMs: 4.0, lost: false };
        },
        async presentToCanvas() {},
        async readFloatImage() { return { width: 4, height: 4, rgb: new Float32Array(48) }; },
        destroy() {},
      }),
    });
    ctrl.stepFrame();
    await flushMicrotasks();
    ctrl.stepFrame();
    await flushMicrotasks();
    assert.equal(photoCanvas.hidden, false);

    const t0 = performance.now();
    ctrl.notifyMotion();
    const resumeMs = resumedAt - t0;
    assert.equal(photoCanvas.hidden, true);
    assert.ok(resumeMs >= 0 && resumeMs <= 16.7, `photo_resume_live_ms ${resumeMs} ms exceeded 16.7 ms`);
  });

  // Verifies moving camera issues exactly one photoStill poll per frame and zero GPU session allocations.
  it("issues one poll per frame and zero GPU work while camera moves", async () => {
    const { doc } = makeFakeDoc("r-photo");
    let stillCalls = 0;
    let sessionCalls = 0;
    const ctrl = createAutoPhotoMode({
      view: {
        photoStill: () => {
          stillCalls += 1;
          return 0;
        },
      },
      photoCanvas: makeFakeCanvas(640, 400),
      doc,
      hudId: "r-photo",
      autoStart: false,
      probeGpu: async () => ({ supported: true }),
      createSession: async () => {
        sessionCalls += 1;
        return null;
      },
    });
    for (let i = 0; i < 60; i++) ctrl.stepFrame();
    await flushMicrotasks();
    assert.equal(stillCalls, 60, "must issue exactly one photoStill call per frame");
    assert.equal(sessionCalls, 0, "must perform zero GPU session allocations while moving");
    assert.equal(ctrl.getState().status, "live");
  });

  // Verifies acceptance value photo_mode_trace_slice_ms and convergence stopping session on done.
  it("photo_mode_trace_slice_ms", async () => {
    const { doc, hud } = makeFakeDoc("r-photo");
    const photoCanvas = makeFakeCanvas(800, 500);
    let spp = 0;
    let destroyed = 0;
    const sliceTimesMs = [];
    const perPassGpuMs = 2.5;
    let noiseCalls = 0;
    const noiseSequence = [0.04, 0.018];

    const ctrl = createAutoPhotoMode({
      view: {
        photoStill: () => 2,
        photoNoiseTarget: () => 0.02,
        photoMaxSpp: () => 256,
        photoNoise: () => noiseSequence[Math.min(noiseCalls++, noiseSequence.length - 1)],
      },
      photoCanvas,
      liveCanvas: makeFakeCanvas(800, 500),
      doc,
      hudId: "r-photo",
      autoStart: false,
      probeGpu: async () => ({ supported: true }),
      createSession: async () => ({
        backend: "webgpu",
        adapterInfo: { description: "Mock Metal" },
        async step({ passes }) {
          spp += passes;
          sliceTimesMs.push(passes * perPassGpuMs);
          return { backend: "webgpu", passesCompleted: spp, lastPassGpuMs: perPassGpuMs, lost: false };
        },
        async presentToCanvas() {},
        async readFloatImage() { return { width: 4, height: 4, rgb: new Float32Array(48) }; },
        destroy() { destroyed += 1; },
      }),
    });

    for (let i = 0; i < 20 && ctrl.getState().status !== "done"; i++) {
      ctrl.stepFrame();
      await flushMicrotasks();
    }
    assert.equal(ctrl.getState().status, "done");
    assert.equal(ctrl.getState().spp, 32);
    assert.equal(destroyed, 1, "GPU session must be destroyed once converged");
    assert.equal(photoCanvas.hidden, false, "final converged photo stays visible on 2D canvas");
    assert.match(hud.textContent, /^Photo: done, noise 1\.8 % in /);
    for (const slice of sliceTimesMs) {
      assert.ok(slice <= 12.0, `trace slice ${slice} ms exceeded 12 ms budget`);
    }
  });

  // Verifies unavailable hardware WebGPU and animating scene waiting readouts, plus async worker photoStill.
  it("reports unavailable without hardware WebGPU and waiting when scene animates", async () => {
    const { doc: d1, hud: h1 } = makeFakeDoc("r-photo");
    const c1 = createAutoPhotoMode({
      view: { photoStill: () => 2 },
      photoCanvas: makeFakeCanvas(320, 200),
      doc: d1,
      hudId: "r-photo",
      autoStart: false,
      probeGpu: async () => ({ supported: false }),
    });
    c1.stepFrame();
    await flushMicrotasks();
    assert.equal(c1.getState().status, "unavailable");
    assert.equal(h1.textContent, "Photo: unavailable (no hardware WebGPU)");

    const { doc: d2, hud: h2 } = makeFakeDoc("r-photo");
    const c2 = createAutoPhotoMode({
      view: { photoStill: async () => 0 },
      photoCanvas: makeFakeCanvas(320, 200),
      doc: d2,
      hudId: "r-photo",
      autoStart: false,
      isSceneAnimating: () => true,
      probeGpu: async () => ({ supported: true }),
    });
    c2.stepFrame();
    await flushMicrotasks();
    assert.equal(c2.getState().status, "waiting");
    assert.equal(h2.textContent, "Photo: waiting for a still scene");
  });
});
