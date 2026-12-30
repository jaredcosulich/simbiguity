import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createIceController,
  syncSceneMeshes,
  syncSceneTextures,
  uploadSceneTextures,
} from "./controller.js";

function makeStubSim() {
  let version = 1;
  let texVersion = 1;
  let freed = false;
  const calls = [];
  return {
    calls,
    isFreed: () => freed,
    meshVersion: () => version,
    textureVersion: () => texVersion,
    bumpVersion: () => {
      version += 1;
    },
    bumpTextureVersion: () => {
      texVersion += 1;
    },
    meshes: () => [{ id: 0, vertices: new Float32Array(6), indices: new Uint32Array(3), surface: null }],
    textures: () => [{ id: 0, width: 2, height: 2, pixels: new Uint8Array(16), srgb: true }],
    frame: () => new Uint32Array([1, 2]),
    advance: (d) => calls.push(["advance", d]),
    setWeather: (...a) => calls.push(["weather", ...a]),
    setSalinity: (s) => calls.push(["salinity", s]),
    setLoad: (l) => calls.push(["load", l]),
    setThicknessCm: (t) => calls.push(["thickness", t]),
    setSnowDepthCm: (s) => calls.push(["snowDepth", s]),
    readouts: () => ({
      days: 1,
      fdd: 12,
      freezingPointC: 0,
      surfaceTempC: 0,
      bedTempC: 3.98,
      totalIceCm: 15,
      blackIceCm: 15,
      snowIceCm: 0,
      stefanCm: 15,
      andersonCm: 12,
      snowDepthCm: 0,
      snowEquivIceM: 0,
      freeboardCm: 1.2,
      flooded: false,
      floodThresholdCm: 4,
      effectiveIceCm: 15,
      goldSafeKg: 787,
      loadClass: "Snowmobile",
      disclaimer: "Educational",
      walkerSafe: true,
      snowmobileSafe: true,
      carSafe: false,
      isPolar: false,
      salinityPsu: 0,
      iceSalinityPsu: 0,
      brineVolumePpt: 0,
      brinePermeable: false,
      brineRejectedGM2: 0,
      openWaterPct: 0,
      maxRidgeM: 0,
      depthM: 12,
      profile: [
        [0, 0, 0],
        [12, 3.98, 0],
      ],
    }),
    free: () => {
      freed = true;
    },
  };
}

function makeStubEnv(hash = "#preset=black-ice&still=1") {
  const execCalls = [];
  const exec = {
    uploadTexture: (...a) => execCalls.push(["tex", ...a]),
    uploadMesh: (...a) => execCalls.push(["mesh", ...a]),
    execute: (cmds) => execCalls.push(["exec", cmds.length]),
  };
  const canvas = { clientWidth: 400, clientHeight: 300, width: 0, height: 0 };
  const doc = {
    body: { dataset: {} },
    getElementById: () => null,
    querySelectorAll: () => [],
  };
  let replaced = "";
  const win = {
    location: { hash, pathname: "/demos/frozen-lake/", search: "" },
    devicePixelRatio: 1,
    history: { replaceState: (_s, _t, u) => (replaced = u) },
    setTimeout: () => 42,
    clearTimeout: () => {},
  };
  return { exec, execCalls, canvas, doc, win, getReplaced: () => replaced };
}

describe("uploadSceneTextures", () => {
  // Uploads every texture descriptor returned by the scene to the WebGL2 executor.
  it("uploads all scene textures to the executor", () => {
    const sim = makeStubSim();
    const { exec, execCalls } = makeStubEnv();
    uploadSceneTextures(sim, exec);
    assert.equal(execCalls.filter((c) => c[0] === "tex").length, 1);
  });
});

describe("syncSceneTextures", () => {
  // Uploads textures only when textureVersion advances and falls back when absent.
  it("uploads textures only when textureVersion changes", () => {
    const sim = makeStubSim();
    const { exec, execCalls } = makeStubEnv();
    const v1 = syncSceneTextures(sim, exec, -1);
    assert.equal(v1, 1);
    assert.equal(execCalls.filter((c) => c[0] === "tex").length, 1);

    const v2 = syncSceneTextures(sim, exec, v1);
    assert.equal(v2, 1);
    assert.equal(execCalls.filter((c) => c[0] === "tex").length, 1);

    sim.bumpTextureVersion();
    const v3 = syncSceneTextures(sim, exec, v2);
    assert.equal(v3, 2);
    assert.equal(execCalls.filter((c) => c[0] === "tex").length, 2);

    const legacySim = { textures: sim.textures };
    const v4 = syncSceneTextures(legacySim, exec, 0);
    assert.equal(v4, 1);
    assert.equal(execCalls.filter((c) => c[0] === "tex").length, 3);
  });
});

describe("syncSceneMeshes", () => {
  // Uploads meshes only when meshVersion advances and skips redundant uploads.
  it("uploads meshes only when meshVersion changes", () => {
    const sim = makeStubSim();
    const { exec, execCalls } = makeStubEnv();
    const v1 = syncSceneMeshes(sim, exec, -1);
    assert.equal(v1, 1);
    assert.equal(execCalls.filter((c) => c[0] === "mesh").length, 1);

    const v2 = syncSceneMeshes(sim, exec, v1);
    assert.equal(v2, 1);
    assert.equal(execCalls.filter((c) => c[0] === "mesh").length, 1);
  });
});

describe("createIceController", () => {
  // Rebuilds scenes from hash, marks body ready, handles thickness and preset switches, and frees cleanly.
  it("manages scene lifecycle control handlers hash updates and disposal", () => {
    const sims = [];
    const ice = {
      scene: (preset) => {
        const s = makeStubSim();
        s.preset = preset;
        sims.push(s);
        return s;
      },
    };
    const env = makeStubEnv("#preset=safe-load&thickness=20&still=1");
    const ctrl = createIceController({
      canvas: env.canvas,
      chartCanvas: null,
      ice,
      exec: env.exec,
      doc: env.doc,
      win: env.win,
    });

    ctrl.rebuild();
    assert.equal(env.doc.body.dataset.ready, "true");
    assert.equal(sims.length, 1);
    assert.ok(sims[0].calls.some((c) => c[0] === "thickness" && c[1] === 20));

    ctrl.handlers.onTemp(-16);
    assert.ok(sims[0].calls.some((c) => c[0] === "weather" && c[1] === -16));
    assert.match(env.getReplaced(), /temp=-16\.0/);

    ctrl.handlers.onPreset("polar-sea");
    assert.equal(sims.length, 2);
    assert.equal(sims[0].isFreed(), true);
    assert.equal(sims[1].preset, "polar-sea");

    ctrl.dispose();
    assert.equal(sims[1].isFreed(), true);
    assert.equal(ctrl.getSim(), null);
  });
});
