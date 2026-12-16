import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  applyStateToScene,
  createEvolutionController,
  syncSceneMeshes,
  uploadSceneTextures,
} from "./controller.js";
import { defaultStateForPreset } from "./state.js";

function makeFakeSim() {
  const calls = [];
  let version = 1;
  return {
    calls,
    advance: (g) => calls.push(["advance", g]),
    setSoot: (v) => {
      version += 1;
      calls.push(["soot", v]);
    },
    setYear: (v) => {
      version += 1;
      calls.push(["year", v]);
    },
    setPredation: (v) => calls.push(["predation", v]),
    setPopulation: (v) => calls.push(["population", v]),
    setDominance: (v) => calls.push(["dominance", v]),
    setMigration: (v) => calls.push(["migration", v]),
    meshVersion: () => version,
    meshes: () => [{ id: 0, vertices: new Float32Array(6), indices: new Uint32Array(3), surface: null }],
    textures: () => [{ id: 0, width: 2, height: 2, pixels: new Uint8Array(16), srgb: true }],
    frame: () => new Uint32Array([1, 2]),
    readouts: () => ({
      preset: "clean-1848",
      year: 1848,
      generation: 13,
      soot: 0.05,
      barkLightness: 0.46,
      n: 500,
      predation: 0.45,
      dominance: 1.0,
      migration: 0.12,
      alleleP: 0.005,
      melanic: 0.01,
      hwAA: 0.000025,
      hwAa: 0.00995,
      hwaa: 0.990025,
      survivalTypica: 0.99,
      survivalCarbonaria: 0.56,
      selectionS: -0.77,
      kimuraU: 0.001,
      neutralFixProb: 0.001,
      driftFixedFrac: 0,
      driftMeanFixTime: null,
      neutralFixTime: 2000,
      driftFixedCount: 0,
      driftLostCount: 0,
      driftPolyCount: 200,
      clineWidth: 6.0,
      clineSigma: 0.35,
      history: [],
      markers: [],
    }),
    free: () => calls.push(["free"]),
  };
}

describe("evolution controller", () => {
  // Applies only non-default parameters and explicit hash overrides onto a scene.
  it("applies non-default parameters and explicit year or soot overrides", () => {
    const sim = makeFakeSim();
    const st = {
      ...defaultStateForPreset("clean-1848"),
      n: 200,
      predation: 0.65,
      dominance: 0.5,
      migration: 0.25,
      year: 1895,
      yearExplicit: true,
      gen: 5,
    };
    applyStateToScene(sim, st);
    assert.deepEqual(sim.calls, [
      ["population", 200],
      ["predation", 0.65],
      ["dominance", 0.5],
      ["migration", 0.25],
      ["year", 1895],
      ["advance", 5],
    ]);
  });

  // Uploads meshes only when meshVersion advances and uploads every dynamic texture.
  it("synchronizes GPU meshes on version bump and uploads scene textures", () => {
    const sim = makeFakeSim();
    const uploadedMeshes = [];
    const uploadedTextures = [];
    const exec = {
      uploadMesh: (id) => uploadedMeshes.push(id),
      uploadTexture: (id) => uploadedTextures.push(id),
    };

    const v1 = syncSceneMeshes(sim, exec, -1);
    assert.equal(v1, 1);
    assert.equal(uploadedMeshes.length, 1);
    assert.equal(syncSceneMeshes(sim, exec, v1), 1);
    assert.equal(uploadedMeshes.length, 1);

    uploadSceneTextures(sim, exec);
    assert.equal(uploadedTextures.length, 1);
  });

  // Manages scene rebuild, hash switching, pause toggling, and timer disposal.
  it("rebuilds scenes from hash state and disposes cleanly", () => {
    const sims = [];
    const execCalls = [];
    const exec = {
      uploadMesh: () => execCalls.push("mesh"),
      uploadTexture: () => execCalls.push("tex"),
      execute: () => execCalls.push("exec"),
    };
    const doc = {
      getElementById: () => null,
      querySelectorAll: () => [],
    };
    const timers = new Map();
    let nextTimer = 1;
    const win = {
      devicePixelRatio: 1,
      location: { hash: "#preset=clean-1848&still=1" },
      history: { replaceState: () => {} },
      setTimeout: (fn) => {
        const id = nextTimer++;
        timers.set(id, fn);
        return id;
      },
      clearTimeout: (id) => timers.delete(id),
    };
    const canvas = { clientWidth: 400, clientHeight: 300, width: 0, height: 0 };
    const evolution = {
      scene: () => {
        const s = makeFakeSim();
        sims.push(s);
        return s;
      },
    };

    const ctrl = createEvolutionController({
      canvas,
      chartCanvas: null,
      evolution,
      exec,
      doc,
      win,
    });
    ctrl.rebuild();
    assert.equal(sims.length, 1);
    assert.ok(execCalls.includes("exec"));

    ctrl.applyHash("#preset=drift-lab");
    assert.equal(sims.length, 2);
    assert.ok(timers.size > 0);

    ctrl.togglePause();
    assert.equal(timers.size, 0);

    ctrl.dispose();
    assert.equal(ctrl.getSim(), null);
  });
});
