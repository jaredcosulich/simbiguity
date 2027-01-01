import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  configureSceneFromState,
  createFramePresenter,
  createLiveStepLoop,
  createSurfController,
  mapClientPointToCanvas,
  paramsDifferFromBase,
  syncCanvasDimensions,
  syncSceneMeshes,
  uploadSceneTextures,
} from "./controller.js";
import { PRESET_INFO, stateFromHash } from "./state.js";

function makeMockSim(overrides = {}) {
  const calls = [];
  const sim = {
    calls,
    meshVersion: () => 2,
    meshes: () => [{ id: 0, vertices: new Float32Array(6), indices: new Uint32Array(3), surface: null }],
    textures: () => [{ id: 0, width: 2, height: 2, pixels: new Uint8Array(16), srgb: true }],
    setParams: (...args) => calls.push(["setParams", ...args]),
    setCamera: (...args) => calls.push(["setCamera", ...args]),
    step: (dt) => calls.push(["step", dt]),
    dropDyeDefault: () => calls.push(["dropDyeDefault"]),
    clearDye: () => calls.push(["clearDye"]),
    dropDyeAtPixel: (...args) => {
      calls.push(["dropDyeAtPixel", ...args]);
      return true;
    },
    frame: (w, h) => {
      calls.push(["frame", w, h]);
      return new Uint32Array([1, 2]);
    },
    readouts: () => ({
      iribarren: 0.84,
      breakerLabel: "Plunging",
      breakingDepth: 2.0,
      breakingHeight: 1.56,
      breakingRatio: 0.78,
      maxSetup: 0.2,
      maxRipSpeed: 1.1,
      maxLongshoreSpeed: 0.4,
      meanFoam: 0.3,
    }),
    free: () => calls.push(["free"]),
  };
  return Object.assign(sim, overrides);
}

describe("uploadSceneTextures and syncSceneMeshes", () => {
  // Verifies GPU texture uploads and version-gated mesh uploads skip redundant uploads
  test("uploads textures and only uploads meshes when meshVersion changes", () => {
    const exec = {
      texUploads: 0,
      meshUploads: 0,
      lastTexWidth: 0,
      lastMeshVertLen: 0,
      uploadTexture(_id, width) {
        this.texUploads += 1;
        this.lastTexWidth = width;
      },
      uploadMesh(_id, vertices) {
        this.meshUploads += 1;
        this.lastMeshVertLen = vertices.length;
      },
    };
    const sim = makeMockSim();
    uploadSceneTextures(sim, exec);
    const v1 = syncSceneMeshes(sim, exec, -1);
    const v2 = syncSceneMeshes(sim, exec, v1);
    assert.equal(v1, sim.meshVersion());
    assert.equal(v2, v1);
    assert.equal(exec.texUploads, 1);
    assert.equal(exec.lastTexWidth, 2);
    assert.equal(exec.meshUploads, 1);
    assert.equal(exec.lastMeshVertLen, 6);
  });

  // Plan acceptance: skips uploading beach textures on frames where sand did not change
  test("skips_beach_upload_when_sand_unchanged", () => {
    const versions = [1, 1, 1, 1, 1];
    let stateHash = 101n;
    const sim = {
      copiedIds: [],
      textureCount: () => versions.length,
      textureVersion: (id) => versions[id],
      texture(id) {
        this.copiedIds.push(id);
        return { id, width: 2, height: 2, pixels: new Uint8Array(16), srgb: id === 0 || id === 2 };
      },
      textures: () => {
        throw new Error("should read only revised textures via texture(id)");
      },
      step() {
        // Water textures (2, 3, 4) advance each frame; beach sand (0, 1) stays unchanged.
        versions[2] += 1;
        versions[3] += 1;
        versions[4] += 1;
        stateHash += 1n;
      },
      fingerprint: () => stateHash,
    };
    const exec = {
      uploadedIds: [],
      uploadTexture(id) {
        this.uploadedIds.push(id);
      },
    };
    const uploadedVersions = new Map();

    // First frame uploads all 5 textures (0,1 = beach; 2,3,4 = water).
    const fpBefore = sim.fingerprint();
    uploadSceneTextures(sim, exec, uploadedVersions);
    assert.deepEqual(exec.uploadedIds, [0, 1, 2, 3, 4]);
    assert.deepEqual(sim.copiedIds, [0, 1, 2, 3, 4]);
    assert.equal(uploadedVersions.get(0), 1);
    assert.equal(uploadedVersions.get(2), 1);

    // Next frame: advance via sim.step(); only water textures (2, 3, 4) re-upload.
    exec.uploadedIds.length = 0;
    sim.copiedIds.length = 0;
    sim.step(0.22);
    assert.notEqual(sim.fingerprint(), fpBefore);
    uploadSceneTextures(sim, exec, uploadedVersions);

    const beachUploads = exec.uploadedIds.filter((id) => id === 0 || id === 1).length;
    assert.equal(beachUploads, 0);
    assert.deepEqual(exec.uploadedIds, [2, 3, 4]);
    assert.deepEqual(sim.copiedIds, [2, 3, 4]);
    assert.equal(uploadedVersions.get(2), 2);
  });

  // Verifies a paused frame uploads no water texture and a running frame uploads only textures whose version moved
  test("uploads no water texture when paused and only version-moved textures when running", () => {
    const versions = [1, 1, 1, 1, 1];
    const sim = {
      copiedIds: [],
      textureCount: () => versions.length,
      textureVersion: (id) => versions[id],
      texture(id) {
        this.copiedIds.push(id);
        return { id, width: 2, height: 2, pixels: new Uint8Array(16), srgb: id === 0 || id === 2 };
      },
      textures: () => {
        throw new Error("should read only revised textures via texture(id)");
      },
    };
    const exec = {
      uploadedIds: [],
      uploadTexture(id) {
        this.uploadedIds.push(id);
      },
    };
    const uploadedVersions = new Map();

    // Initial frame uploads all 5 textures.
    uploadSceneTextures(sim, exec, uploadedVersions);
    assert.deepEqual(exec.uploadedIds, [0, 1, 2, 3, 4]);

    // Paused frame: no texture version moves -> zero uploads.
    exec.uploadedIds.length = 0;
    sim.copiedIds.length = 0;
    uploadSceneTextures(sim, exec, uploadedVersions);
    assert.deepEqual(exec.uploadedIds, []);
    assert.deepEqual(sim.copiedIds, []);

    // Running frame where only water albedo and normal changed (water_mr stayed identical).
    versions[2] += 1;
    versions[4] += 1;
    uploadSceneTextures(sim, exec, uploadedVersions);
    assert.deepEqual(exec.uploadedIds, [2, 4]);
    assert.deepEqual(sim.copiedIds, [2, 4]);
    assert.equal(uploadedVersions.get(2), 2);
    assert.equal(uploadedVersions.get(3), 1);
    assert.equal(uploadedVersions.get(4), 2);
  });
});

describe("paramsDifferFromBase and configureSceneFromState", () => {
  // Verifies paramsDifferFromBase detects overrides and configureSceneFromState applies custom params, dye, time, and camera
  test("detects parameter overrides and applies custom state fields to a fresh scene", () => {
    const base = PRESET_INFO.rip;
    assert.equal(paramsDifferFromBase(base, base), false);
    assert.equal(paramsDifferFromBase({ ...base, height: base.height + 0.2 }, base), true);

    const sim = makeMockSim();
    const state = stateFromHash("#preset=rip&height=2.2&dye=0&t=1.5&yaw=0.4");
    configureSceneFromState(sim, state);

    assert.ok(sim.calls.some((c) => c[0] === "setParams" && c[1] === 2.2));
    assert.ok(sim.calls.some((c) => c[0] === "clearDye"));
    assert.ok(sim.calls.some((c) => c[0] === "step" && c[1] === 1.5));
    assert.ok(sim.calls.some((c) => c[0] === "setCamera" && c[1] === 0.4));
  });
});

describe("mapClientPointToCanvas", () => {
  // Verifies mapClientPointToCanvas scales client coordinates to backing-buffer pixels and rejects collapsed canvases
  test("scales pointer coordinates to canvas pixels and returns null on collapsed rect", () => {
    const collapsed = {
      width: 640,
      height: 400,
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 0, height: 0 }),
    };
    assert.equal(mapClientPointToCanvas(collapsed, 10, 10), null);

    const canvas = {
      width: 640,
      height: 400,
      getBoundingClientRect: () => ({ left: 100, top: 50, width: 320, height: 200 }),
    };
    assert.deepEqual(mapClientPointToCanvas(canvas, 260, 150), { px: 320, py: 200 });
  });
});

describe("createSurfController", () => {
  // Verifies createSurfController manages rebuild, still preset switching, click dye picking, applyHash, and dispose
  test("orchestrates rebuild, still-mode preset switches, ray-pick dye, and dispose", () => {
    const createdSims = [];
    const execCalls = [];
    let timers = 0;
    const canvas = {
      clientWidth: 640,
      clientHeight: 400,
      width: 640,
      height: 400,
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 640, height: 400 }),
    };
    const doc = {
      body: { dataset: {} },
      querySelectorAll: () => [],
      getElementById: () => null,
    };
    const win = {
      location: { hash: "#preset=plunging&still=1" },
      devicePixelRatio: 1,
      history: { replaceState: () => {} },
      setTimeout: () => ++timers,
      clearTimeout: () => {},
    };
    const surf = {
      scene: (preset) => {
        const s = makeMockSim();
        createdSims.push([preset, s]);
        return s;
      },
    };
    const exec = {
      uploadTexture: () => execCalls.push("tex"),
      uploadMesh: () => execCalls.push("mesh"),
      execute: () => execCalls.push("exec"),
    };

    const ctrl = createSurfController({ canvas, surf, exec, doc, win });
    ctrl.rebuild();
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(timers, 0);
    assert.equal(ctrl.getState().paused, true);

    // Switching presets in still mode keeps paused=true
    ctrl.handlers.onPreset("rip");
    assert.equal(ctrl.getState().preset, "rip");
    assert.equal(ctrl.getState().paused, true);
    assert.equal(timers, 0);

    // Ray-pick dye click updates state and refreshes frame
    assert.equal(ctrl.dropDyeAtClientPoint(320, 200), true);
    assert.equal(ctrl.getState().dye, true);

    // applyHash switches into live mode and schedules timer
    ctrl.applyHash("#preset=spilling");
    assert.equal(ctrl.getState().preset, "spilling");
    assert.equal(ctrl.getState().paused, false);
    assert.ok(timers > 0);

    ctrl.dispose();
    assert.equal(ctrl.getSim(), null);
    assert.ok(createdSims[createdSims.length - 1][1].calls.some((c) => c[0] === "free"));
  });

  // Verifies syncCanvasDimensions, createLiveStepLoop, createFramePresenter, and bootInitial overlap and notify onSceneReady.
  test("syncs canvas dimensions, drives live step loop, and runs bootInitial with onSceneReady", async () => {
    const canvas = { clientWidth: 400, clientHeight: 250, width: 100, height: 100 };
    const [w, h] = syncCanvasDimensions(canvas, { devicePixelRatio: 2 });
    assert.equal(w, 600);
    assert.equal(h, 375);
    assert.equal(canvas.width, 600);
    assert.equal(canvas.height, 375);

    const timerHost = {
      pendingCb: null,
      lastClearedId: null,
      clearCalls: 0,
      setTimeout(cb) {
        this.pendingCb = cb;
        return 7;
      },
      clearTimeout(id) {
        this.clearCalls += 1;
        this.lastClearedId = id;
      },
    };
    let running = true;
    let stepped = 0;
    const loop = createLiveStepLoop({
      win: timerHost,
      isRunning: () => running,
      onStep: () => {
        stepped += 1;
      },
    });
    loop.schedule();
    assert.equal(typeof timerHost.pendingCb, "function");
    timerHost.pendingCb();
    assert.equal(stepped, 1);
    loop.clear();
    assert.equal(timerHost.clearCalls, 1);
    assert.equal(timerHost.lastClearedId, 7);

    const mockSim = makeMockSim();
    const presenterExec = {
      texUploads: 0,
      meshUploads: 0,
      execCalls: 0,
      lastTexId: -1,
      lastMeshId: -1,
      lastWords: null,
      uploadTexture(id) {
        this.texUploads += 1;
        this.lastTexId = id;
      },
      uploadMesh(id) {
        this.meshUploads += 1;
        this.lastMeshId = id;
      },
      execute(words) {
        this.execCalls += 1;
        this.lastWords = words;
      },
    };
    const presenter = createFramePresenter({
      canvas,
      exec: presenterExec,
      doc: { getElementById: () => null },
      win: { devicePixelRatio: 1 },
      getSim: () => mockSim,
    });
    const prepared = presenter.prepareCurrentFrame();
    assert.equal(prepared.words.length, 2);
    presenter.presentCurrentFrame(prepared.words, prepared.readouts);
    assert.equal(presenterExec.texUploads, 1);
    assert.equal(presenterExec.lastTexId, 0);
    assert.equal(presenterExec.meshUploads, 1);
    assert.equal(presenterExec.lastMeshId, 0);
    assert.equal(presenterExec.execCalls, 1);
    assert.strictEqual(presenterExec.lastWords, prepared.words);

    let readyCalls = 0;
    const doc = { body: { dataset: {} }, querySelectorAll: () => [], getElementById: () => null };
    const win = {
      location: { hash: "#preset=plunging&still=1" },
      devicePixelRatio: 1,
      history: { replaceState: () => {} },
      setTimeout: () => 1,
      clearTimeout: () => {},
    };
    const ctrl = createSurfController({
      canvas,
      surf: { scene: () => makeMockSim() },
      exec: {
        waitForPrewarm: async () => {},
        uploadTexture: () => {},
        uploadMesh: () => {},
        execute: () => {},
      },
      doc,
      win,
      onSceneReady: () => {
        readyCalls += 1;
      },
    });
    await ctrl.bootInitial();
    assert.equal(readyCalls, 1);
    assert.equal(doc.body.dataset.ready, "true");
    ctrl.dispose();
  });
});
