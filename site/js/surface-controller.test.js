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
    assert.deepEqual(syncedOpts, { textures: "legacy", maxMip: 1024, slowTex: 0 });
    assert.equal(doc.body.dataset.surfaceFormat, "legacy");
    assert.equal(doc.statusEl.textContent, "Legacy 64px");
    assert.equal(detailCalls[detailCalls.length - 1], false);

    // Empty bindings fallback reports Procedural 64px immediately.
    view.textureBindings = () => [];
    ctrl.setOptions({ textures: "scanned", maxMip: 1024, slowTex: 0 });
    ctrl.start();
    assert.equal(doc.statusEl.textContent, "Procedural 64px");
    assert.equal(doc.body.dataset.surfaceFormat, "procedural");
  });
});
