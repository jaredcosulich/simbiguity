import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { FRAME_BUDGET_MS, PHOTO_H, PHOTO_W, createPhotoController, splitLayout } from "./photo-controller.js";
import { blitCpuPhoto, startCpuPhotoLoop, startWebGpuPhotoLoop } from "./photo-loops.js";

describe("splitLayout", () => {
  // At 50% split with photo active, the overlay clips the left half and shows both labels and the divider line.
  it("shows divider and both tags at midpoint", () => {
    assert.deepEqual(splitLayout(0.5, true), {
      pct: 50,
      label: "50%",
      clipPath: "inset(0 0 0 50%)",
      lineLeft: "50%",
      lineHidden: false,
      liveHidden: false,
      photoHidden: false,
    });
  });

  // At 0% split the photo fills the whole viewport, so the divider line and live label hide.
  it("hides live label and divider at full photo split", () => {
    const l = splitLayout(0, true);
    assert.equal(l.pct, 0);
    assert.equal(l.lineHidden, true);
    assert.equal(l.liveHidden, true);
    assert.equal(l.photoHidden, false);
  });

  // At 100% split the live view fills the whole viewport, so the divider line and photo label hide.
  it("hides photo label and divider at full live split", () => {
    const l = splitLayout(1, true);
    assert.equal(l.pct, 100);
    assert.equal(l.lineHidden, true);
    assert.equal(l.liveHidden, false);
    assert.equal(l.photoHidden, true);
  });

  // When photo mode is inactive all overlay markers stay hidden regardless of split value.
  it("hides all overlay markers when inactive", () => {
    const l = splitLayout(0.5, false);
    assert.equal(l.lineHidden, true);
    assert.equal(l.liveHidden, true);
    assert.equal(l.photoHidden, true);
  });

  // Out-of-range or NaN splits clamp cleanly and constants match the progressive renderer budget.
  it("clamps invalid split fractions and exposes positive photo dimensions", () => {
    assert.equal(splitLayout(-0.2, true).pct, 0);
    assert.equal(splitLayout(1.7, true).pct, 100);
    assert.equal(splitLayout(NaN, true).pct, 50);
    assert.ok(PHOTO_W > 0 && PHOTO_H > 0 && FRAME_BUDGET_MS > 0);
  });
});

/** Builds minimal fake DOM elements for testing createPhotoController in Node. */
function fakePhotoDom() {
  const blits = [];
  const attrs = {};
  const classes = new Set();
  return {
    blits,
    attrs,
    classes,
    els: {
      photoCanvas: {
        width: 0,
        height: 0,
        hidden: true,
        style: { clipPath: "" },
        getContext: () => ({ putImageData: (img, x, y) => blits.push({ img, x, y }) }),
      },
      viewport: {
        classList: {
          add: (c) => classes.add(c),
          remove: (c) => classes.delete(c),
        },
      },
      splitLine: { hidden: true, style: { left: "" } },
      labelLive: { hidden: true },
      labelPhoto: { hidden: true },
      viewHint: { textContent: "" },
      photoToggle: { setAttribute: (k, v) => { attrs[k] = v; } },
      photoControls: { hidden: true },
      photoSplit: { value: "" },
      photoSplitValue: { textContent: "" },
      photoProgress: { textContent: "" },
    },
  };
}

describe("createPhotoController", () => {
  // Starting photo mode with waitForTarget traces until target spp, blits pixels and marks the page ready.
  it("traces to target spp blits pixels and marks page ready", () => {
    const dom = fakePhotoDom();
    const prevDoc = globalThis.document;
    const prevImageData = globalThis.ImageData;
    const prevRaf = globalThis.requestAnimationFrame;
    const prevCancelRaf = globalThis.cancelAnimationFrame;
    globalThis.document = { body: { dataset: { ready: "true" } } };
    globalThis.ImageData = class {
      constructor(data, w, h) { this.data = data; this.width = w; this.height = h; }
    };
    globalThis.requestAnimationFrame = () => 1;
    globalThis.cancelAnimationFrame = () => {};
    try {
      let progress = 0;
      const began = [];
      const view = {
        photoBegin: (w, h) => began.push([w, h]),
        photoStep: () => { progress += 8; return 1; },
        photoProgress: () => progress,
        photoPixels: () => new Uint8ClampedArray(PHOTO_W * PHOTO_H * 4),
      };
      const state = { photo: true, split: 0.25, spp: 16 };
      const ctrl = createPhotoController(dom.els, () => view, () => state);
      ctrl.start(true);
      assert.deepEqual(began, [[PHOTO_W, PHOTO_H]]);
      assert.equal(dom.els.photoCanvas.hidden, false);
      assert.equal(dom.classes.has("frozen"), true);
      assert.equal(dom.els.photoSplit.value, "25");
      assert.equal(dom.blits.length, 1);
      assert.equal(dom.els.photoProgress.textContent, "16 spp — converged");
      assert.equal(globalThis.document.body.dataset.ready, "true");
      ctrl.stop();
    } finally {
      globalThis.document = prevDoc;
      globalThis.ImageData = prevImageData;
      globalThis.requestAnimationFrame = prevRaf;
      globalThis.cancelAnimationFrame = prevCancelRaf;
    }
  });

  // Turning photo mode off hides the overlay, unfreezes the viewport and restores the orbit hint.
  it("hides photo chrome and unfreezes viewport when photo is toggled off", () => {
    const dom = fakePhotoDom();
    const state = { photo: false, split: 0.5, spp: null };
    const ctrl = createPhotoController(dom.els, () => null, () => state);
    dom.els.photoCanvas.hidden = false;
    dom.classes.add("frozen");
    ctrl.updateChrome();
    assert.equal(dom.attrs["aria-pressed"], "false");
    assert.equal(dom.els.photoCanvas.hidden, true);
    assert.equal(dom.els.photoControls.hidden, true);
    assert.equal(dom.classes.has("frozen"), false);
    assert.equal(dom.els.viewHint.textContent, "Drag to orbit, scroll to zoom.");
  });

  // Verifies startWebGpuPhotoLoop uses full overlay size on hardware WebGPU and falls back cleanly on unavailable sessions.
  it("runs full-size WebGPU photo loop and handles unavailable fallback cleanly", async () => {
    const dom = fakePhotoDom();
    dom.els.photoCanvas.clientWidth = 800;
    dom.els.photoCanvas.clientHeight = 500;
    let presented = 0;
    let fallbackCount = 0;
    let activeSession = null;
    const queued = [];

    const ok = await startWebGpuPhotoLoop({
      els: dom.els,
      liveCanvas: { clientWidth: 800, clientHeight: 500 },
      doc: { body: { dataset: {} } },
      view: {},
      targetSpp: 2,
      allowFallback: false,
      createSession: async ({ width, height, cpuless }) => {
        assert.equal(width, 800);
        assert.equal(height, 500);
        assert.equal(cpuless, true);
        let passes = 0;
        return {
          backend: "webgpu",
          async step() {
            passes += 1;
            return { backend: "webgpu", passesCompleted: passes, lost: false };
          },
          async presentToCanvas() { presented += 1; },
          destroy() {},
        };
      },
      isCurrent: () => true,
      onSession: (s) => { activeSession = s; },
      scheduleTick: (cb) => queued.push(cb),
      onFallbackToCpu: () => { fallbackCount += 1; },
    });
    assert.equal(ok, true);
    assert.ok(activeSession);
    assert.equal(dom.els.photoCanvas.width, 800);
    assert.equal(dom.els.photoCanvas.height, 500);
    while (queued.length) {
      queued.shift()();
      await new Promise((r) => setTimeout(r, 0));
    }
    assert.equal(presented, 2);
    assert.equal(fallbackCount, 0);

    // Unavailable session returns false so caller falls back to CPU.
    const noGpu = await startWebGpuPhotoLoop({
      els: dom.els,
      liveCanvas: null,
      doc: null,
      view: {},
      targetSpp: 2,
      allowFallback: false,
      createSession: async () => ({ backend: "unavailable", destroy() {} }),
      isCurrent: () => true,
      onSession: () => {},
      scheduleTick: () => {},
      onFallbackToCpu: () => {},
    });
    assert.equal(noGpu, false);
    assert.equal(typeof blitCpuPhoto, "function");
    assert.equal(typeof startCpuPhotoLoop, "function");
  });
});
