import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  configureSceneFromState,
  createSurfController,
  mapClientPointToCanvas,
  paramsDifferFromBase,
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
});
