import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createAvalancheController,
  syncSceneMeshes,
  syncSceneTextures,
  syncSceneVisuals,
  uploadSceneTextures,
} from "./controller.js";

function makeMockSim() {
  let version = 1;
  let texVersion = 1;
  const calls = [];
  return {
    calls,
    meshVersion: () => version,
    textureVersion: () => texVersion,
    bumpVersion: () => {
      version += 1;
    },
    bumpTextureVersion: () => {
      texVersion += 1;
    },
    meshes: () => [
      { id: 0, vertices: new Float32Array(6), indices: new Uint32Array(3), surface: new Float32Array(6) },
    ],
    textures: () => [
      { id: 0, width: 2, height: 2, pixels: new Uint8Array(16), srgb: true },
    ],
    step: (dt) => {
      calls.push(["step", dt]);
      version += 1;
    },
    setParams: (mu, xi, slab, ent) => calls.push(["setParams", mu, xi, slab, ent]),
    setCamera: (y, p, d) => calls.push(["setCamera", y, p, d]),
    triggerSlab: (x, z) => {
      calls.push(["triggerSlab", x, z]);
      version += 1;
    },
    placeBerm: (x, z) => {
      calls.push(["placeBerm", x, z]);
      version += 1;
    },
    click: (px, py, w, h, mode) => {
      calls.push(["click", px, py, w, h, mode]);
      version += 1;
      return true;
    },
    frame: (w, h) => {
      calls.push(["frame", w, h]);
      return new Uint32Array([1, 2, 3]);
    },
    readouts: () => ({
      preset: "dry",
      elapsedS: 11.5,
      peakSpeedMps: 24.0,
      peakImpactKpa: 80.0,
      frontDistanceM: 320.0,
      isArrested: false,
      powderPeakHeightM: 32.0,
      powderPeakOptical: 0.7,
      totalVolumeM3: 15000,
      entrainedVolumeM3: 3000,
      analyticTerminalMps: 50.0,
      crownFactorOfSafety: 0.72,
      bermCount: 0,
      chaletsHit: 0,
      chaletMaxImpactKpa: 0,
      profile: [
        [0, 2700, 1, 10, 10, 10],
        [500, 2500, 0, 0, 0, 0],
      ],
    }),
    free: () => calls.push(["free"]),
  };
}

function makeMockDoc() {
  const els = new Map();
  const makeEl = (id) => {
    const handlers = new Map();
    const el = {
      id,
      textContent: "",
      value: "",
      checked: false,
      dataset: {},
      setAttribute() {},
      addEventListener: (t, fn) => handlers.set(t, fn),
      fire: (t, e = {}) => handlers.get(t)?.(e),
    };
    els.set(id, el);
    return el;
  };
  for (const id of [
    "scene-title", "scene-blurb", "scene-caption", "pause", "toggle-click-mode",
    "entrainment-toggle", "trigger-crown", "add-berm", "restart",
    "mu-slider", "mu-val", "xi-slider", "xi-val", "slab-slider", "slab-val",
    "r-time", "r-speed", "r-impact", "r-front", "r-status", "r-powder-h",
    "r-powder-opt", "r-vol", "r-entrain", "r-terminal", "r-fs", "r-berms", "r-chalets",
  ]) {
    makeEl(id);
  }
  return {
    els,
    getElementById: (id) => els.get(id) ?? null,
    querySelectorAll: () => [],
  };
}

describe("uploadSceneTextures and syncSceneVisuals", () => {
  // Uploads textures and skips redundant mesh uploads when meshVersion has not changed.
  it("uploads meshes and textures only when meshVersion advances", () => {
    const sim = makeMockSim();
    let meshUploads = 0;
    let texUploads = 0;
    let lastMeshId = -1;
    let lastTexId = -1;
    const exec = {
      uploadMesh: (id) => {
        meshUploads += 1;
        lastMeshId = id;
      },
      uploadTexture: (id) => {
        texUploads += 1;
        lastTexId = id;
      },
    };

    uploadSceneTextures(sim, exec);
    assert.equal(texUploads, 1);
    assert.equal(lastTexId, 0);
    assert.equal(meshUploads, 0);

    const v1 = syncSceneVisuals(sim, exec, -1);
    assert.equal(v1, sim.meshVersion());
    assert.equal(meshUploads, 1);
    assert.equal(lastMeshId, 0);
    assert.equal(texUploads, 2);

    const v2 = syncSceneVisuals(sim, exec, v1);
    assert.equal(v2, v1);
    assert.equal(meshUploads, 1);
    assert.equal(texUploads, 2);

    sim.bumpVersion();
    const v3 = syncSceneVisuals(sim, exec, v2);
    assert.equal(v3, 2);
    assert.equal(meshUploads, 2);
    assert.equal(texUploads, 3);
  });

  // Uploads meshes and textures independently so unchanged textureVersion skips texture uploads.
  it("syncSceneMeshes and syncSceneTextures skip redundant GPU uploads independently", () => {
    const sim = makeMockSim();
    let meshUploads = 0;
    let texUploads = 0;
    const exec = {
      uploadMesh: () => {
        meshUploads += 1;
      },
      uploadTexture: () => {
        texUploads += 1;
      },
    };

    let mv = syncSceneMeshes(sim, exec, -1);
    let tv = syncSceneTextures(sim, exec, -1);
    assert.equal(mv, 1);
    assert.equal(tv, 1);
    assert.equal(meshUploads, 1);
    assert.equal(texUploads, 1);

    // Unchanged versions skip both uploads.
    mv = syncSceneMeshes(sim, exec, mv);
    tv = syncSceneTextures(sim, exec, tv);
    assert.equal(meshUploads, 1);
    assert.equal(texUploads, 1);

    // Texture-only change uploads textures without re-uploading meshes.
    sim.bumpTextureVersion();
    mv = syncSceneMeshes(sim, exec, mv);
    tv = syncSceneTextures(sim, exec, tv);
    assert.equal(mv, 1);
    assert.equal(tv, 2);
    assert.equal(meshUploads, 1);
    assert.equal(texUploads, 2);

    // Mesh-only change uploads meshes without re-uploading textures.
    sim.bumpVersion();
    mv = syncSceneMeshes(sim, exec, mv);
    tv = syncSceneTextures(sim, exec, tv);
    assert.equal(mv, 2);
    assert.equal(tv, 2);
    assert.equal(meshUploads, 2);
    assert.equal(texUploads, 2);
  });
});

describe("createAvalancheController", () => {
  // Rebuilds scenes from URL hash, handles 3D click ray-pick, pause toggle, sliders, and disposal.
  it("manages scene lifecycle 3D click ray-picking controls and disposal", () => {
    const sims = [];
    const execCalls = [];
    const doc = makeMockDoc();
    let timerCallback = null;
    let clearedId = null;

    const canvas = {
      clientWidth: 400,
      clientHeight: 300,
      width: 400,
      height: 300,
      getBoundingClientRect: () => ({ left: 10, top: 20, width: 400, height: 300 }),
    };
    const chartCanvas = { width: 300, height: 186, getContext: () => null };
    const win = {
      devicePixelRatio: 1,
      location: { hash: "#preset=dry&still=1&t=4&cam=0.7,0.4,19" },
      history: { replaceState() {} },
      setTimeout: (fn) => {
        timerCallback = fn;
        return 77;
      },
      clearTimeout: (id) => {
        clearedId = id;
      },
    };
    const avalanche = {
      warmed: (preset, slab, mu, xi, entrainment, warmup) => {
        const s = makeMockSim();
        s.warmedArgs = [preset, slab, mu, xi, entrainment, warmup];
        sims.push(s);
        return s;
      },
      scene: () => {
        throw new Error("rebuild should call avalanche.warmed, not avalanche.scene");
      },
    };
    const exec = {
      uploadMesh: () => execCalls.push("mesh"),
      uploadTexture: () => execCalls.push("tex"),
      execute: () => execCalls.push("exec"),
    };

    const ctrl = createAvalancheController({ canvas, chartCanvas, avalanche, exec, doc, win });
    ctrl.rebuild();
    assert.equal(sims.length, 1);
    assert.deepEqual(sims[0].warmedArgs, ["dry", 2.6, 0.155, 2000, true, 4]);
    assert.equal(
      sims[0].calls.filter((c) => c[0] === "step").length,
      0,
      "rebuild must warm in one constructor call with zero step calls before first draw",
    );
    assert.equal(
      sims[0].calls.filter((c) => c[0] === "setParams").length,
      0,
      "rebuild must pass parameters to warmed instead of calling setParams post-bake",
    );
    assert.ok(sims[0].calls.some((c) => c[0] === "setCamera"));
    assert.ok(sims[0].calls.some((c) => c[0] === "frame"));
    assert.equal(timerCallback, null, "paused still=1 scene must not arm live timer");

    // 3D canvas click converts client coordinates into canvas pixel space and calls sim.click.
    assert.equal(ctrl.handleCanvasClick(210, 170), true);
    assert.ok(sims[0].calls.some((c) => c[0] === "click" && c[1] === 200 && c[2] === 150 && c[5] === "slab"));

    // Unpause arms live timer, tick steps simulation, and dispose cleans up handle + timer.
    ctrl.togglePause();
    assert.equal(typeof timerCallback, "function");
    timerCallback();
    assert.ok(sims[0].calls.some((c) => c[0] === "step" && c[1] === 0.55));

    // Trigger crown button and slider update forward directly to active scene.
    doc.els.get("trigger-crown").fire("click");
    doc.els.get("add-berm").fire("click");
    doc.els.get("mu-slider").fire("input", { target: { value: "0.25" } });
    assert.ok(sims[0].calls.some((c) => c[0] === "triggerSlab"));
    assert.ok(sims[0].calls.some((c) => c[0] === "placeBerm"));
    assert.ok(sims[0].calls.some((c) => c[0] === "setParams" && c[1] === 0.25));

    // Restart rebuilds through one warmed call at t = 0.5 with zero pre-draw step calls.
    doc.els.get("restart").fire("click");
    assert.equal(sims.length, 2);
    assert.deepEqual(sims[1].warmedArgs, ["dry", 2.6, 0.155, 2000, true, 0.5]);
    assert.equal(sims[1].calls.filter((c) => c[0] === "step").length, 0);
    assert.ok(sims[0].calls.some((c) => c[0] === "free"));

    // Preset switch via hash rebuilds berm in one warmed pass with zero pre-draw step calls.
    ctrl.applyHash("#preset=berm&still=1");
    assert.equal(sims.length, 3);
    assert.deepEqual(sims[2].warmedArgs, ["berm", 2.9, 0.15, 2050, true, 15.5]);
    assert.equal(sims[2].calls.filter((c) => c[0] === "step").length, 0);

    ctrl.dispose();
    assert.equal(clearedId, 77);
    assert.ok(sims[2].calls.some((c) => c[0] === "free"));
  });
});
