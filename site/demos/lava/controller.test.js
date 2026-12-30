import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createLavaController,
  LIVE_STEP_SECONDS,
  syncSceneMeshes,
  syncSceneTextures,
  uploadSceneTextures,
} from "./controller.js";

function makeFakeSim({ bumpOnAdvance = true } = {}) {
  let meshVer = 1;
  let texVer = 1;
  const log = [];
  return {
    log,
    bumpMeshVersion: () => {
      meshVer += 1;
    },
    bumpTextureVersion: () => {
      texVer += 1;
    },
    advance: (s) => {
      log.push(["advance", s]);
      if (bumpOnAdvance) {
        meshVer += 1;
        texVer += 1;
      }
    },
    setVent: (q, t) => log.push(["setVent", q, t]),
    setKind: (k) => log.push(["setKind", k]),
    meshVersion: () => meshVer,
    textureVersion: () => texVer,
    meshes: () => [{ id: 0, vertices: new Float32Array([0]), indices: new Uint32Array([0]), surface: null }],
    textures: () => [{ id: 0, width: 2, height: 2, pixels: new Uint8Array(16), srgb: true }],
    frame: (w, h) => {
      log.push(["frame", w, h]);
      return new Uint32Array([1]);
    },
    readouts: () => ({
      elapsed_s: 60,
      lava: "basalt",
      lava_label: "Basalt",
      regime: "Channelled flow with levées",
      core_temp_k: 1430,
      front_temp_k: 1250,
      crust_pct: 20,
      mu_core_pa_s: 150,
      mu_front_pa_s: 5000,
      tau_front_pa: 600,
      hc_front_m: 0.3,
      runout_m: 95,
      max_thickness_m: 1.5,
      max_speed_m_s: 0.5,
      stored_m3: 800,
      vol_err_pct: 0,
      is_compare: false,
      compare_runout_m: 0,
      compare_max_thickness_m: 0,
      curve_t: [1100, 1400],
      curve_log_mu_basalt: [8, 2.2],
      curve_log_mu_andesite: [9, 3.8],
    }),
    free: () => log.push(["free"]),
  };
}

describe("uploadSceneTextures and syncSceneMeshes", () => {
  // Uploads all textures and only re-uploads meshes when meshVersion changes.
  it("uploads textures and skips mesh uploads when version is unchanged", () => {
    const sim = makeFakeSim();
    const exec = {
      uploaded: [],
      uploadTexture(id) {
        this.uploaded.push(["tex", id]);
      },
      uploadMesh(id) {
        this.uploaded.push(["mesh", id]);
      },
    };
    uploadSceneTextures(sim, exec);
    const v1 = syncSceneMeshes(sim, exec, -1);
    const v2 = syncSceneMeshes(sim, exec, v1);
    assert.equal(v1, sim.meshVersion());
    assert.equal(v2, v1);
    assert.deepEqual(exec.uploaded, [["tex", 0], ["mesh", 0]]);
  });

  // Skips GPU texture uploads when textureVersion does not advance on an unchanged tick.
  it("skips texture upload on an unchanged tick", () => {
    const sim = makeFakeSim({ bumpOnAdvance: false });
    const exec = {
      uploaded: [],
      uploadTexture(id) {
        this.uploaded.push(["tex", id]);
      },
      uploadMesh(id) {
        this.uploaded.push(["mesh", id]);
      },
      execute: () => {},
    };

    // Direct helper check: uploads once, skips when version unchanged, re-uploads on bump.
    const t1 = syncSceneTextures(sim, exec, -1);
    const t2 = syncSceneTextures(sim, exec, t1);
    assert.equal(t1, sim.textureVersion());
    assert.equal(t2, t1);
    assert.deepEqual(exec.uploaded, [["tex", 0]]);

    sim.bumpTextureVersion();
    const t3 = syncSceneTextures(sim, exec, t2);
    assert.equal(t3, sim.textureVersion());
    assert.deepEqual(exec.uploaded, [["tex", 0], ["tex", 0]]);

    // End-to-end controller check: stalled live tick advances sim without re-uploading textures or meshes.
    exec.uploaded.length = 0;
    const timers = new Map();
    let nextTimer = 1;
    const win = {
      location: { hash: "#scene=stall", pathname: "/demos/lava/", search: "" },
      devicePixelRatio: 1,
      history: { replaceState: () => {} },
      setTimeout: (fn) => {
        const id = nextTimer++;
        timers.set(id, fn);
        return id;
      },
      clearTimeout: (id) => timers.delete(id),
    };
    const doc = {
      body: { dataset: {} },
      getElementById: () => null,
      querySelectorAll: () => [],
    };
    const canvas = { clientWidth: 400, clientHeight: 300, width: 0, height: 0 };
    const lava = { scene: () => sim };

    const ctrl = createLavaController({ canvas, chartCanvas: null, lava, exec, doc, win });
    ctrl.rebuild();
    assert.deepEqual(exec.uploaded, [["tex", 0], ["mesh", 0]]);

    exec.uploaded.length = 0;
    const tickFn = Array.from(timers.values())[0];
    tickFn();
    assert.deepEqual(exec.uploaded, []);
    ctrl.dispose();
  });
});

describe("createLavaController", () => {
  // Rebuilds scenes, wires control handlers, steps on timer ticks, and disposes cleanly.
  it("manages scene lifecycle handlers live stepping and disposal", () => {
    const sims = [];
    const lava = {
      scene: (name) => {
        const s = makeFakeSim();
        s.name = name;
        sims.push(s);
        return s;
      },
    };
    const exec = {
      uploadTexture: () => {},
      uploadMesh: () => {},
      execute: () => {},
    };
    const timers = new Map();
    let nextTimer = 1;
    const win = {
      location: { hash: "#scene=channel", pathname: "/demos/lava/", search: "" },
      devicePixelRatio: 1,
      history: { replaceState: () => {} },
      setTimeout: (fn) => {
        const id = nextTimer++;
        timers.set(id, fn);
        return id;
      },
      clearTimeout: (id) => timers.delete(id),
    };
    const doc = {
      body: { dataset: {} },
      getElementById: () => null,
      querySelectorAll: () => [],
    };
    const canvas = { clientWidth: 400, clientHeight: 300, width: 0, height: 0 };

    const ctrl = createLavaController({ canvas, chartCanvas: null, lava, exec, doc, win });
    ctrl.rebuild();
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(sims.length, 1);
    assert.equal(sims[0].name, "channel");

    // Simulate one live timer tick
    const tickFn = Array.from(timers.values())[0];
    assert.ok(typeof tickFn === "function");
    tickFn();
    assert.ok(sims[0].log.some(([op, v]) => op === "advance" && v === LIVE_STEP_SECONDS));

    // Exercise control handlers
    ctrl.handlers.onStepTime(60);
    ctrl.handlers.onToggleVent();
    ctrl.handlers.onEffusion(25);
    ctrl.handlers.onTemp(1400);
    ctrl.handlers.onLava("andesite");
    ctrl.handlers.onTogglePause();
    assert.equal(ctrl.getState().paused, true);

    ctrl.applyHash("#scene=compare&still=1");
    assert.equal(ctrl.getState().scene, "compare");
    assert.equal(ctrl.getState().paused, true);

    ctrl.dispose();
    assert.equal(ctrl.getSim(), null);
  });
});
