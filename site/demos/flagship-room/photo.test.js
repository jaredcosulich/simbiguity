// Unit tests for site/demos/flagship-room/photo.js: telemetry formatting,
// side-panel DOM readout updates, and progressive Photo Mode controller lifecycle.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createFlagshipPhotoController,
  formatPhotoTelemetry,
  writeAutoPhotoReadouts,
  writePhotoReadouts,
} from "./photo.js";

function makeFakeDoc() {
  const els = {
    "photo-toggle": { attrs: {}, setAttribute(k, v) { this.attrs[k] = v; } },
    "r-photo-backend": { textContent: "" },
    "r-photo-spp": { textContent: "" },
    "r-photo-time": { textContent: "" },
  };
  return {
    els,
    doc: { getElementById: (id) => els[id] ?? null },
  };
}

describe("formatPhotoTelemetry and writePhotoReadouts", () => {
  // Verifies inactive or null telemetry resets Photo Mode readouts to Live defaults.
  it("formats off-state defaults when inactive or missing telemetry", () => {
    assert.deepEqual(formatPhotoTelemetry(null, false), {
      "r-photo-backend": "Live",
      "r-photo-spp": "–",
      "r-photo-time": "–",
    });
    assert.deepEqual(formatPhotoTelemetry({ backend: "webgpu" }, false), {
      "r-photo-backend": "Live",
      "r-photo-spp": "–",
      "r-photo-time": "–",
    });
  });

  // Verifies active WebGPU telemetry formats adapter description, integer spp, and GPU timestamp pass duration.
  it("formats active WebGPU telemetry with adapter description and GPU pass timing", () => {
    const out = formatPhotoTelemetry(
      {
        backend: "webgpu",
        adapter: { description: "Apple M2 Pro" },
        passesCompleted: 16,
        lastPassGpuMs: 14.25,
        lastPassWallMs: 16.0,
        wallTimeMsTotal: 256.0,
      },
      true,
    );
    assert.equal(out["r-photo-backend"], "WebGPU (Apple M2 Pro)");
    assert.equal(out["r-photo-spp"], "16 spp");
    assert.equal(out["r-photo-time"], "14.3 ms/pass GPU (0.3 s)");
  });

  // Verifies active CPU fallback telemetry formats fractional spp and step wall timing and writes into DOM elements.
  it("formats CPU fallback telemetry and populates side-panel elements", () => {
    const { doc, els } = makeFakeDoc();
    writePhotoReadouts(
      doc,
      {
        backend: "cpu",
        passesCompleted: 0.5,
        lastPassGpuMs: null,
        lastPassWallMs: 28,
        wallTimeMsTotal: 1400,
      },
      true,
    );
    assert.equal(els["r-photo-backend"].textContent, "CPU WASM fallback");
    assert.equal(els["r-photo-spp"].textContent, "0.50 spp");
    assert.equal(els["r-photo-time"].textContent, "28 ms/step (1.4 s)");
  });
});

describe("createFlagshipPhotoController", () => {
  // Verifies toggle starts progressive stepping until targetSpp and stop cleans up session, RAF, and canvas visibility.
  it("drives progressive steps to targetSpp and resets UI on stop", async () => {
    const { doc, els } = makeFakeDoc();
    const photoCanvas = { hidden: true, width: 0, height: 0 };
    let steps = 0;
    let presented = 0;
    let destroyed = 0;
    const pendingRafs = [];
    const canceled = [];

    const controller = createFlagshipPhotoController({
      doc,
      photoCanvas,
      getView: () => ({ id: "view" }),
      getCanvasSize: () => [320, 200],
      targetSpp: 2,
      raf: (cb) => {
        pendingRafs.push(cb);
        return pendingRafs.length;
      },
      cancelRaf: (id) => canceled.push(id),
      createSession: async ({ width, height }) => {
        assert.equal(width, 320);
        assert.equal(height, 200);
        return {
          async step() {
            steps += 1;
            return {
              backend: "webgpu",
              adapter: { description: "RTX 3060" },
              passesCompleted: steps,
              lastPassGpuMs: 5.0,
              lastPassWallMs: 6.0,
              wallTimeMsTotal: steps * 6.0,
            };
          },
          async presentToCanvas(c) {
            assert.strictEqual(c, photoCanvas);
            presented += 1;
          },
          destroy() {
            destroyed += 1;
          },
        };
      },
    });

    assert.equal(controller.isActive(), false);
    await controller.start();
    await Promise.resolve();
    await Promise.resolve();
    assert.equal(controller.isActive(), true);
    assert.equal(photoCanvas.hidden, false);
    assert.equal(els["photo-toggle"].attrs["aria-pressed"], "true");
    assert.equal(steps, 1);
    assert.equal(presented, 1);
    assert.equal(pendingRafs.length, 1);

    pendingRafs.shift()();
    await Promise.resolve();
    await Promise.resolve();
    assert.equal(steps, 2);
    assert.equal(presented, 2);
    assert.equal(pendingRafs.length, 0);
    assert.equal(els["r-photo-spp"].textContent, "2 spp");

    assert.equal(controller.toggle(), false);
    assert.equal(controller.isActive(), false);
    assert.equal(photoCanvas.hidden, true);
    assert.equal(destroyed, 1);
    assert.equal(els["r-photo-backend"].textContent, "Live");
  });

  // Verifies stop called while createSession is still pending destroys the late session without drawing.
  it("destroys a late session when stopped mid-initialization", async () => {
    const { doc } = makeFakeDoc();
    const photoCanvas = { hidden: true, width: 0, height: 0 };
    let resolveSession;
    let destroyed = 0;
    let stepped = 0;

    const controller = createFlagshipPhotoController({
      doc,
      photoCanvas,
      getView: () => ({}),
      getCanvasSize: () => [64, 40],
      createSession: () => new Promise((r) => { resolveSession = r; }),
    });

    const p = controller.start();
    controller.stop();
    resolveSession({
      async step() { stepped += 1; return {}; },
      async presentToCanvas() {},
      destroy() { destroyed += 1; },
    });
    await p;
    assert.equal(destroyed, 1);
    assert.equal(stepped, 0);
    assert.equal(photoCanvas.hidden, true);
  });

  // Verifies writeAutoPhotoReadouts formats refining and done automatic photo states into flagship HUD elements.
  it("writes automatic photo mode readouts and handles motion notifications", () => {
    const { doc, els } = makeFakeDoc();
    writeAutoPhotoReadouts(doc, {
      status: "refining",
      spp: 32,
      noise: 0.031,
      elapsedSec: 1.4,
      lastPassMs: 4.2,
    });
    assert.equal(els["r-photo-backend"].textContent, "Photo: refining, 32 spp, noise 3.1 %");
    assert.equal(els["r-photo-spp"].textContent, "32 spp");
    assert.equal(els["r-photo-time"].textContent, "4.2 ms/pass (1.4 s)");

    const photoCanvas = { hidden: true, width: 0, height: 0, style: { opacity: "0" } };
    const ctrl = createFlagshipPhotoController({
      doc,
      photoCanvas,
      getView: () => ({ photoStill: () => 0 }),
      getCanvasSize: () => [320, 200],
      auto: true,
      forceUnavailable: true,
      raf: () => 1,
      cancelRaf: () => {},
    });
    assert.equal(ctrl.getAutoState().status, "unavailable");
    assert.equal(ctrl.isLivePaused(), false);
    ctrl.notifyMotion();
    ctrl.stop();
  });
});
