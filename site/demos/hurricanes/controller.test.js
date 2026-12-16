import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createHurricaneController,
  syncSceneMeshes,
  syncSceneTextures,
  uploadCloudVolume,
} from "./controller.js";

function makeFakeElement(extra = {}) {
  const listeners = new Map();
  const attrs = new Map();
  const el = {
    textContent: "",
    value: "",
    dataset: {},
    attrs,
    addEventListener(type, fn) {
      listeners.set(type, fn);
    },
    setAttribute(k, v) {
      attrs.set(k, v);
    },
    trigger(type) {
      listeners.get(type)?.({ target: el });
    },
    ...extra,
  };
  return el;
}

function makeFakeEnv() {
  const ids = [
    "scene-title", "scene-blurb", "scene-caption", "toggle-view", "steer-ashore",
    "step-hours", "pause", "restart", "sst-slider", "sst-val", "outflow-slider",
    "outflow-val", "lat-slider", "lat-val", "speed-slider", "speed-val",
    "val-category", "val-pressure", "val-vmax", "val-pi", "val-rmax", "val-eyewind",
    "val-coriolis", "val-sst", "val-outflow", "val-status",
    "val-surge-total", "val-surge-ib", "val-surge-wind", "val-surge-townwind",
  ];
  const byId = new Map(ids.map((id) => [id, makeFakeElement()]));
  const tabs = [
    makeFakeElement({ dataset: { preset: "orbit" } }),
    makeFakeElement({ dataset: { preset: "eye" } }),
    makeFakeElement({ dataset: { preset: "landfall" } }),
  ];
  const doc = {
    byId,
    tabs,
    getElementById: (id) => byId.get(id) ?? null,
    querySelectorAll: (sel) => (sel === ".tabs button[data-preset]" ? tabs : []),
  };

  let nextTimerId = 1;
  const intervals = new Map();
  const win = {
    devicePixelRatio: 1,
    location: { hash: "#preset=orbit&still=1" },
    history: {
      replaceState(_s, _t, url) {
        win.location.hash = url;
      },
    },
    setInterval(fn) {
      const id = nextTimerId++;
      intervals.set(id, fn);
      return id;
    },
    clearInterval(id) {
      intervals.delete(id);
    },
  };

  const calls = [];
  const sim = {
    meshV: 1,
    texV: 1,
    meshVersion: () => sim.meshV,
    textureVersion: () => sim.texV,
    meshes: () => [{ id: 0, vertices: new Float32Array(6), indices: new Uint32Array(3), surface: null }],
    textures: () => [{ id: 0, width: 2, height: 2, pixels: new Uint8Array(16), srgb: false }],
    cloudVolume: () => ({ size: 4, data: new Uint8Array(64) }),
    frame: (w, h) => {
      calls.push(["frame", w, h]);
      return new Uint32Array([1, 2]);
    },
    readouts: () => ({
      category: "Category 4",
      centralPressureHpa: 942,
      vmaxMs: 63,
      vmaxKt: 122,
      potentialIntensityMs: 68,
      potentialIntensityKt: 132,
      rmaxKm: 42,
      eyeWindMs: 1.3,
      coriolisF: 4.99e-5,
      sstC: 29,
      enthalpyDk: 10500,
      outflowC: -55.3,
      overLand: false,
      hoursOverLand: 0,
      elapsedHours: 0,
      surgeTotalM: 0.4,
      surgeInverseBarometerM: 0.2,
      surgeWindSetupM: 0.2,
      surgeTownWindMs: 15,
      radialProfile: [
        { rKm: 0, vMs: 0, pHpa: 942 },
        { rKm: 42, vMs: 63, pHpa: 968 },
      ],
    }),
    setPreset: (c) => calls.push(["setPreset", c]),
    setSst: (v) => calls.push(["setSst", v]),
    setOutflow: (v) => calls.push(["setOutflow", v]),
    setLatitude: (v) => calls.push(["setLatitude", v]),
    setTrack: (x, y) => calls.push(["setTrack", x, y]),
    setLandfall: (b) => calls.push(["setLandfall", b]),
    setCameraMode: (m) => calls.push(["setCameraMode", m]),
    step: (h) => calls.push(["step", h]),
  };
  const hurricanes = { scene: () => sim };
  const exec = {
    uploadedMeshes: 0,
    uploadedTextures: 0,
    uploadedVolumes: 0,
    executedFrames: 0,
    uploadMesh: () => { exec.uploadedMeshes++; },
    uploadTexture: () => { exec.uploadedTextures++; },
    uploadVolume: () => { exec.uploadedVolumes++; },
    execute: () => { exec.executedFrames++; },
  };
  const canvas = { clientWidth: 640, clientHeight: 480, width: 0, height: 0 };
  return { doc, win, sim, hurricanes, exec, canvas, calls, intervals };
}

describe("resource upload helpers", () => {
  // Uploads meshes, textures, and 3D cloud volume only when versions advance.
  it("uploads meshes textures and cloud volume on version change", () => {
    const { sim, exec } = makeFakeEnv();
    assert.equal(syncSceneMeshes(sim, exec, -1), 1);
    assert.equal(syncSceneMeshes(sim, exec, 1), 1);
    assert.equal(exec.uploadedMeshes, 1);

    assert.equal(syncSceneTextures(sim, exec, -1), 1);
    assert.equal(syncSceneTextures(sim, exec, 1), 1);
    assert.equal(exec.uploadedTextures, 1);

    uploadCloudVolume(sim, exec);
    assert.equal(exec.uploadedVolumes, 1);
  });
});

describe("createHurricaneController", () => {
  // Builds the scene, executes a frame, toggles eye view, steers ashore, and updates sliders.
  it("drives rebuild view toggle landfall steering and parameter controls", () => {
    const { doc, win, hurricanes, exec, canvas, calls, intervals } = makeFakeEnv();
    const ctrl = createHurricaneController({
      canvas,
      chartCanvas: null,
      hurricanes,
      exec,
      doc,
      win,
    });

    ctrl.rebuild();
    assert.equal(exec.uploadedVolumes, 1);
    assert.equal(exec.executedFrames, 1);
    assert.equal(intervals.size, 0);

    // Toggle camera view from orbit to eye.
    doc.byId.get("toggle-view").trigger("click");
    assert.equal(ctrl.getState().view, "eye");
    assert.ok(calls.some(([op, arg]) => op === "setCameraMode" && arg === 1));

    // Steer ashore and step +6 h.
    doc.byId.get("steer-ashore").trigger("click");
    assert.equal(ctrl.getState().landfall, true);
    doc.byId.get("step-hours").trigger("click");
    assert.ok(calls.some(([op, arg]) => op === "step" && arg === 6));

    // Toggle pause to start live interval, then stop cleanly.
    doc.byId.get("pause").trigger("click");
    assert.equal(intervals.size, 1);
    ctrl.stopLoop();
    assert.equal(intervals.size, 0);

    // Parameter sliders update state and forward to WASM.
    doc.byId.get("sst-slider").value = "31.0";
    doc.byId.get("sst-slider").trigger("input");
    doc.byId.get("outflow-slider").value = "-65.0";
    doc.byId.get("outflow-slider").trigger("input");
    doc.byId.get("lat-slider").value = "-20";
    doc.byId.get("lat-slider").trigger("input");
    doc.byId.get("speed-slider").value = "8.0";
    doc.byId.get("speed-slider").trigger("input");
    assert.ok(calls.some(([op, v]) => op === "setSst" && v === 31));
    assert.ok(calls.some(([op, v]) => op === "setOutflow" && v === -65));
    assert.ok(calls.some(([op, v]) => op === "setLatitude" && v === -20));
    assert.ok(calls.some(([op, x]) => op === "setTrack" && x === 8));

    // Apply hash updates preset state cleanly.
    ctrl.applyHash("#preset=landfall&still=1");
    assert.equal(ctrl.getState().preset, "landfall");
  });
});
