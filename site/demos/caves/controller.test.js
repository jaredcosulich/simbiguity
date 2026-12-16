import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createCavesController,
  LIVE_STEP_INTERVAL_MS,
  syncSceneMeshes,
  uploadSceneTextures,
} from "./controller.js";

function makeFakeSim() {
  let version = 1;
  const log = [];
  return {
    log,
    setRain: (v) => {
      log.push(["setRain", v]);
      version += 1;
    },
    setWell: (v) => {
      log.push(["setWell", v]);
      version += 1;
    },
    setPco2: (s, c) => {
      log.push(["setPco2", s, c]);
      version += 1;
    },
    advance: (yr) => {
      log.push(["advance", yr]);
      version += 1;
    },
    meshVersion: () => version,
    meshes: () => [
      { id: 0, vertices: new Float32Array([0]), indices: new Uint32Array([0]), surface: null },
    ],
    textures: () => [
      { id: 0, width: 2, height: 2, pixels: new Uint8Array(16), srgb: true },
    ],
    frame: (w, h) => {
      log.push(["frame", w, h]);
      return new Uint32Array([1]);
    },
    readouts: () => ({
      preset: "karst",
      maxHeadM: 28,
      springDischargeLs: 1.2,
      springCount: 3,
      waterBalanceRelErr: 1e-12,
      wellLs: 0,
      wellDrawdownM: 0,
      thiemDrawdownM: 0,
      soilCaMmolL: 2.2,
      caveCaMmolL: 0.6,
      karstYears: 2500,
      karstFlowGain: 120,
      karstMaxApertureMm: 12,
      karstBreakthroughYear: null,
      chamberYears: 1000,
      stalactiteCm: 10,
      stalagmiteCm: 8,
      speleothemRateMmYr: 0.1,
      surface: [40, 20],
      waterTable: [30, 14],
      apertureMm: [1, 10],
    }),
    free: () => log.push(["free"]),
  };
}

describe("uploadSceneTextures and syncSceneMeshes", () => {
  // Uploads all scene textures and only re-uploads meshes when meshVersion advances.
  it("uploads textures and skips redundant mesh uploads", () => {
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
});

describe("createCavesController", () => {
  // Manages preset lifecycle, live stepping timer, hash navigation, and cleanup.
  it("manages scene lifecycle live stepping hash navigation and destroy", () => {
    const sims = [];
    const groundwater = {
      scene: (preset) => {
        const s = makeFakeSim();
        s.preset = preset;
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
      location: { hash: "#preset=karst&years=500", pathname: "/demos/caves/", search: "" },
      devicePixelRatio: 1,
      history: { replaceState: () => {} },
      setTimeout: (fn, ms) => {
        const id = nextTimer++;
        timers.set(id, { fn, ms });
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

    const ctrl = createCavesController({
      canvas,
      chartCanvas: null,
      groundwater,
      exec,
      doc,
      win,
    });
    ctrl.rebuild();
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(sims.length, 1);
    assert.equal(sims[0].preset, "karst");
    assert.ok(sims[0].log.some(([op, v]) => op === "advance" && v === 500));

    const firstTimer = Array.from(timers.values())[0];
    assert.equal(firstTimer.ms, LIVE_STEP_INTERVAL_MS);
    firstTimer.fn();
    assert.ok(sims[0].log.some(([op, v]) => op === "advance" && v === 240));

    ctrl.applyHash("#preset=chamber&still=1&rain=900&soilPco2=0.025");
    assert.equal(ctrl.getState().preset, "chamber");
    assert.equal(ctrl.getState().still, true);
    assert.equal(sims.length, 2);
    assert.ok(sims[0].log.some(([op]) => op === "free"));

    ctrl.destroy();
    assert.equal(ctrl.getSim(), null);
  });
});
