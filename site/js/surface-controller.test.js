// Unit tests for surface-controller.js: option diffing, Legacy 64px vs Scanned CC0
// mode transitions, status DOM updates, and streamer lifecycle cancellation.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createSurfaceController, surfaceOptionsChanged } from "./surface-controller.js";

function makeMockDoc() {
  const statusEl = { textContent: "" };
  return {
    statusEl,
    body: { dataset: {} },
    getElementById(id) {
      return id === "r-surfaces" ? statusEl : null;
    },
  };
}

describe("surfaceOptionsChanged", () => {
  // Detects differences in textures mode, maxMip cap, or slowTex throttling and returns false for identical configs.
  it("compares textures maxMip and slowTex option fields", () => {
    const base = { textures: "scanned", maxMip: 1024, slowTex: 0 };
    assert.equal(surfaceOptionsChanged(base, { ...base }), false);
    assert.equal(surfaceOptionsChanged(base, { ...base, textures: "legacy" }), true);
    assert.equal(surfaceOptionsChanged(base, { ...base, maxMip: 64 }), true);
    assert.equal(surfaceOptionsChanged(base, { ...base, slowTex: 96 }), true);
  });
});

describe("createSurfaceController", () => {
  // Drives scanned streaming status updates, legacy fallback, empty-binding procedural fallback, and mode-switch texture restore.
  it("coordinates scanned streaming legacy mode toggling and DOM status updates", async () => {
    const doc = makeMockDoc();
    const detailCalls = [];
    const uploaded = [];
    let cancelled = 0;
    let redraws = 0;
    let syncedOpts = null;
    let capturedOnUpgrade = null;

    const exec = {
      uploadTexture: (id, w, h) => uploaded.push({ id, w, h }),
    };
    const view = {
      setSurfaceDetail: (on) => detailCalls.push(on),
      textureBindings: () => [{ albedo: 0, surface: 1, detail: 2, scanned: "plaster" }],
      textures: () => [{ id: 0, width: 64, height: 64, pixels: new Uint8Array(16), srgb: true }],
    };

    const ctrl = createSurfaceController({
      doc,
      exec,
      getView: () => view,
      initialOptions: { textures: "scanned", maxMip: 512, slowTex: 0 },
      assetsBaseUrl: "https://local.test/assets/",
      wasmUrl: "https://local.test/render.wasm",
      onSyncUi: (o) => { syncedOpts = o; },
      onRedraw: () => { redraws += 1; },
      streamImpl: (_exec, _bindings, opts) => {
        capturedOnUpgrade = opts.onUpgrade;
        return { cancel: () => { cancelled += 1; } };
      },
    });

    assert.equal(ctrl.isDetailEnabled(), true);
    ctrl.start();
    assert.equal(doc.body.dataset.surfacesReady, "loading");
    assert.equal(doc.statusEl.textContent, "Streaming 64px…");

    capturedOnUpgrade({ maxTier: 512, minTier: 512, done: true, scannedDone: true, formatLabel: "BC3", fileFormat: "bc3" });
    assert.equal(doc.body.dataset.surfacesReady, "done");
    assert.equal(doc.body.dataset.surfaceTier, "512");
    assert.equal(doc.statusEl.textContent, "CC0 512px (BC3)");
    assert.equal(redraws, 1);

    await ctrl.applyMode("legacy");
    assert.equal(cancelled, 1);
    assert.equal(uploaded.length, 1);
    assert.equal(ctrl.isDetailEnabled(), false);
    assert.deepEqual(syncedOpts, { textures: "legacy", maxMip: 2048, slowTex: 0 });
    assert.equal(doc.body.dataset.surfaceFormat, "legacy");
    assert.equal(doc.statusEl.textContent, "Legacy 64px");
    assert.equal(detailCalls[detailCalls.length - 1], false);

    // Empty bindings fallback reports Procedural 64px immediately.
    view.textureBindings = () => [];
    ctrl.setOptions({ textures: "scanned", maxMip: 2048, slowTex: 0 });
    ctrl.start();
    assert.equal(doc.statusEl.textContent, "Procedural 64px");
    assert.equal(doc.body.dataset.surfaceFormat, "procedural");
  });

  // Uses demand-driven residency streamer when view exposes textureNeeds and updates settled and bytes attributes on frame ticks.
  it("drives residency streamer with textureNeeds budget and frame dataset updates", () => {
    const doc = makeMockDoc();
    let budgetCall = null;
    let needsPassed = null;
    let cancelled = 0;
    let redraws = 0;
    let capturedOnUpgrade = null;

    const view = {
      setSurfaceDetail: () => {},
      textureBindings: () => [{ albedo: 0, surface: 1, detail: 2, scanned: "wood-floor", maxTier: 2048 }],
      textureNeeds: () => new Uint32Array([2048]),
      setTextureBudget: (bytes, bpt4) => { budgetCall = { bytes, bpt4 }; },
    };

    const ctrl = createSurfaceController({
      doc,
      exec: {},
      getView: () => view,
      initialOptions: { textures: "scanned", maxMip: 2048, slowTex: 0 },
      assetsBaseUrl: "https://local.test/assets/",
      wasmUrl: "https://local.test/render.wasm",
      loc: { hash: "#texBudget=16", search: "" },
      onRedraw: () => { redraws += 1; },
      residencyImpl: (_exec, _bindings, opts) => {
        capturedOnUpgrade = opts.onUpgrade;
        return {
          recommendedBudget: () => ({ bytes: opts.budgetBytes, bytesPerTexelX4: 4 }),
          start: (init) => {
            needsPassed = init;
            return { settled: false, residentBytes: 0, maxTier: 64, minTier: 64, formatLabel: "BC3" };
          },
          updateNeeds: (n) => {
            needsPassed = n;
            return { settled: true, residentBytes: 11272176, maxTier: 2048, minTier: 2048, formatLabel: "BC3" };
          },
          cancel: () => { cancelled += 1; },
        };
      },
    });

    const handle = ctrl.start();
    assert.ok(handle);
    assert.equal(ctrl.getResidency(), handle);
    assert.deepEqual(budgetCall, { bytes: 16 * 1024 * 1024, bpt4: 4 });
    assert.equal(needsPassed, null);
    assert.ok(redraws >= 1);

    capturedOnUpgrade({
      settled: true,
      residentBytes: 11272176,
      maxTier: 2048,
      minTier: 2048,
      formatLabel: "BC3",
      fileFormat: "bc3",
    });
    assert.equal(doc.body.dataset.surfacesSettled, "1");
    assert.equal(doc.body.dataset.surfaceBytes, "11272176");

    ctrl.onFrame(new Uint32Array([1024]));
    assert.deepEqual(Array.from(needsPassed), [1024]);
    assert.equal(doc.body.dataset.surfacesSettled, "1");
    ctrl.cancel();
    assert.equal(cancelled, 1);
  });
});
