import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  PADDOCK_PANELS,
  createPaddockController,
  resolveBackingScale,
  syncSceneResources,
} from "./paddock-controller.js";

function makeFakeGl(rendererName) {
  return {
    RENDERER: 0x1f01,
    getExtension: () => ({ UNMASKED_RENDERER_WEBGL: 0x9246 }),
    getParameter: () => rendererName,
  };
}

describe("resolveBackingScale", () => {
  // Drops backing scale to 0.6 on SwiftShader, llvmpipe, and WebGPU fallback adapters while clamping hardware DPR.
  it("uses 0.6 scale for software renderers and clamps hardware dpr", () => {
    assert.equal(resolveBackingScale(makeFakeGl("Google SwiftShader"), 2), 0.6);
    assert.equal(resolveBackingScale(makeFakeGl("llvmpipe (LLVM 15)"), 2), 0.6);
    assert.equal(resolveBackingScale(makeFakeGl("Apple M3 GPU"), 3), 2);
    assert.equal(resolveBackingScale(makeFakeGl("ANGLE Metal"), 1.5), 1.5);
    assert.equal(
      resolveBackingScale({ backend: "webgpu", adapterInfo: { isFallbackAdapter: true } }, 2),
      0.6,
    );
    assert.equal(
      resolveBackingScale({ backend: "webgpu", adapterInfo: { vendor: "apple", isFallbackAdapter: false } }, 2),
      2,
    );
  });
});

describe("syncSceneResources", () => {
  // Uploads textures once and re-uploads meshes only when meshVersion increments.
  it("uploads textures once and tracks meshVersion changes", () => {
    const uploadedTex = [];
    const uploadedMeshes = [];
    const entry = {
      texturesUploaded: false,
      uploadedMeshVersion: -1,
      exec: {
        uploadTexture: (id) => uploadedTex.push(id),
        uploadMesh: (id) => uploadedMeshes.push(id),
      },
    };
    let ver = 1;
    const sim = {
      textures: () => [{ id: 0, width: 2, height: 2, pixels: new Uint8Array(16), srgb: true }],
      meshes: () => [{ id: 0, vertices: new Float32Array(6), indices: new Uint32Array(3), surface: null }],
      meshVersion: () => ver,
    };

    syncSceneResources(entry, sim);
    assert.equal(uploadedTex.length, 1);
    assert.equal(uploadedMeshes.length, 1);

    syncSceneResources(entry, sim);
    assert.equal(uploadedTex.length, 1);
    assert.equal(uploadedMeshes.length, 1);

    ver = 2;
    syncSceneResources(entry, sim);
    assert.equal(uploadedTex.length, 1);
    assert.equal(uploadedMeshes.length, 2);
  });
});

describe("createPaddockController", () => {
  // Rebuilds, executes paced frames, handles soft changes, steps live slow-mo, and disposes cleanly.
  it("coordinates paddock rebuild soft updates live stepping and dispose", async () => {
    assert.ok(PADDOCK_PANELS.has("horse"));
    assert.ok(PADDOCK_PANELS.has("human"));
    assert.ok(PADDOCK_PANELS.has("dog"));

    const calls = [];
    const sceneCanvas = {
      clientWidth: 800,
      clientHeight: 400,
      width: 0,
      height: 0,
      getContext: () => makeFakeGl("Google SwiftShader"),
    };
    const chartCanvas = { id: "horse-chart" };
    const doc = {
      body: { dataset: {} },
      getElementById: (id) =>
        id === "horse-scene" ? sceneCanvas : id === "horse-chart" ? chartCanvas : null,
    };

    let boundOrbitCb = null;
    const fakeSim = {
      setSpeed: (v) => calls.push(["speed", v]),
      setGaitOverride: (g) => calls.push(["gait", g]),
      setTerrain: (t) => calls.push(["terrain", t]),
      setFollow: (f) => calls.push(["follow", f]),
      setCameraPreset: (c) => calls.push(["cam", c]),
      orbit: (dy, dp) => calls.push(["orbit", dy, dp]),
      zoom: (f) => calls.push(["zoom", f]),
      advance: (s) => calls.push(["advance", s]),
      meshVersion: () => 1,
      textures: () => [],
      meshes: () => [],
      frame: (w, h) => {
        calls.push(["frame", w, h]);
        return new Uint32Array([1, 2]);
      },
      readouts: () => ({ species: "horse", gait: "trot", froude: 1.1, history: [] }),
      free: () => calls.push(["free"]),
    };

    const hudUpdates = [];
    const footfalls = [];
    const readouts = [];
    const controller = createPaddockController({
      doc,
      win: { devicePixelRatio: 2 },
      createExecutor: async () => ({
        uploadTexture: () => {},
        uploadMesh: () => {},
        executePaced: async (words) => calls.push(["exec", words.length]),
      }),
      createScene: () => fakeSim,
      bindOrbit: (_c, getTarget, onRedraw) => {
        boundOrbitCb = { getTarget, onRedraw };
      },
      drawFootfall: (_c, snap) => footfalls.push(snap.gait),
      syncHud: (panel, snap) => hudUpdates.push([panel, snap.gait]),
      onReadouts: (panel, snap) => readouts.push([panel, snap.froude]),
      yieldTask: async () => {},
    });

    const api = { bridge: { exports: {} } };
    const state = {
      panel: "horse",
      speed: 3.8,
      gait: "auto",
      terrain: "flat",
      follow: true,
      cam: "side",
      slowmo: false,
      seed: 42,
      t: null,
    };

    await controller.rebuild(api, state);
    assert.equal(controller.isActiveFor("horse"), true);
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(hudUpdates.length, 1);
    assert.equal(footfalls.length, 1);
    assert.equal(readouts.length, 1);

    // Orbit/zoom callback routes to active paddock scene
    boundOrbitCb.getTarget().orbit(180, 0);
    boundOrbitCb.getTarget().zoom(0.9);
    assert.ok(calls.some((c) => c[0] === "orbit"));
    assert.ok(calls.some((c) => c[0] === "zoom"));

    // Soft change updates terrain/follow/cam and advances 0.9 s when paused
    state.terrain = "bumpy";
    state.cam = "low";
    assert.equal(
      controller.applySoftChange(state, { terrainChanged: true, followChanged: true }, false),
      true,
    );
    assert.ok(calls.some((c) => c[0] === "terrain" && c[1] === "bumpy"));

    // Live slow-mo step scales elapsed time by 0.25x
    state.slowmo = true;
    await controller.stepLive(state, 0.04);
    assert.ok(calls.some((c) => c[0] === "advance" && Math.abs(c[1] - 0.01) < 1e-9));

    // Non-paddock panel returns false for applySoftChange
    assert.equal(controller.applySoftChange({ panel: "swim" }), false);

    controller.dispose();
    assert.equal(controller.hasActive(), false);
    assert.ok(calls.some((c) => c[0] === "free"));
  });

  // Throws a clear error when WebGL2 context acquisition fails.
  it("throws when WebGL2 context is unavailable", async () => {
    const doc = {
      getElementById: () => ({ getContext: () => null }),
    };
    const controller = createPaddockController({ doc, yieldTask: async () => {} });
    await assert.rejects(
      () => controller.rebuild({ bridge: { exports: {} } }, { panel: "horse", t: 0 }),
      /WebGL2 is required/,
    );
  });
});
