import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createGlacierController,
  LIVE_STEP_YEARS,
  syncSceneMeshes,
  uploadSceneTextures,
} from "./controller.js";

function makeFakeSim() {
  let version = 1;
  const log = [];
  return {
    log,
    advance: (years) => {
      log.push(["advance", years]);
      version += 1;
    },
    setClimate: (ela, grad, warming) => {
      log.push(["setClimate", ela, grad, warming]);
      version += 1;
    },
    setHideIce: (hide) => {
      log.push(["setHideIce", hide]);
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
      scene: "grow",
      elapsedYears: 130,
      effectiveElaM: 2820,
      warmingC: 0,
      balanceGradient: 0.0065,
      hideIce: false,
      maxThicknessM: 110,
      glaciatedAreaKm2: 7.5,
      volumeKm3: 0.48,
      maxSpeedMYr: 28,
      maxSlidingMYr: 18,
      maxAbrasionMmYr: 3.6,
      maxCarveDepthM: 0,
      terminus: { xM: 4800, bedElevM: 2290 },
      terminusHistory: [],
      longitudinal: { bed: [3100, 2400], surf: [3180, 2450] },
    }),
    free: () => log.push(["free"]),
  };
}

describe("uploadSceneTextures and syncSceneMeshes", () => {
  // Uploads all textures and skips redundant mesh uploads when meshVersion is unchanged.
  it("uploads textures and skips mesh uploads when version matches", () => {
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

describe("createGlacierController", () => {
  // Manages scene rebuilds, live stepping timer, climate handlers, hash switches, and disposal.
  it("manages glacier scene lifecycle handlers live ticks and disposal", () => {
    const sims = [];
    const glaciers = {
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
      location: { hash: "#scene=grow", pathname: "/demos/glaciers/", search: "" },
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

    const ctrl = createGlacierController({
      canvas,
      chartCanvas: null,
      glaciers,
      exec,
      doc,
      win,
    });
    ctrl.rebuild();
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(sims.length, 1);
    assert.equal(sims[0].name, "grow");

    const tickFn = Array.from(timers.values())[0];
    assert.ok(typeof tickFn === "function");
    tickFn();
    assert.ok(sims[0].log.some(([op, v]) => op === "advance" && v === LIVE_STEP_YEARS));

    ctrl.handlers.onStepYears(25);
    ctrl.handlers.onToggleIce();
    ctrl.handlers.onEla(2900);
    ctrl.handlers.onWarming(1.5);
    ctrl.handlers.onGrad(0.008);
    ctrl.handlers.onTogglePause();
    assert.equal(ctrl.getState().paused, true);
    assert.equal(ctrl.getState().hideIce, true);

    ctrl.applyHash("#scene=carve&still=1&hideIce=1");
    assert.equal(ctrl.getState().scene, "carve");
    assert.equal(ctrl.getState().paused, true);
    assert.equal(ctrl.getState().hideIce, true);

    ctrl.dispose();
    assert.equal(ctrl.getSim(), null);
  });
});
