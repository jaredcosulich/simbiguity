import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  applyInitialSceneParams,
  createFilmsController,
  syncSceneMeshes,
  uploadSceneTextures,
} from "./controller.js";

function makeFakeSim(scene) {
  let meshV = 1;
  let texV = 1;
  const calls = [];
  return {
    scene,
    calls,
    meshVersion: () => meshV,
    textureVersion: () => texV,
    meshes: () => [{ id: 0, vertices: new Float32Array(6), indices: new Uint32Array(3), surface: null }],
    textures: () => [{ id: 0, width: 1, height: 1, pixels: new Uint8Array(4), srgb: false }],
    frame: (w, h) => {
      calls.push(["frame", w, h]);
      return new Uint32Array([1, 2]);
    },
    readouts: () => (scene === "catenoid"
      ? {
          scene: "catenoid",
          pinched: false,
          ratio: 1.0,
          criticalRatio: 1.325,
          neckRatio: 0.848,
          analyticNeckRatio: 0.848,
          area: 5.99,
          twoDiscsArea: 6.2832,
          goldschmidtRatio: 1.055,
        }
      : {
          scene,
          ruptured: false,
          isBlack: false,
          capThicknessNm: 600,
          minThicknessNm: 400,
          blackFilmFloorNm: 30,
          laplacePressurePa: 5,
          timeS: 1,
          timeToBlackS: null,
          newtonStrip: [],
        }),
    step: (dt) => {
      texV += 1;
      calls.push(["step", dt]);
    },
    setRatio: (r) => {
      meshV += 1;
      calls.push(["setRatio", r]);
    },
    setEvaporation: (v) => calls.push(["setEvaporation", v]),
    pop: () => calls.push(["pop"]),
    blowFresh: () => calls.push(["blowFresh"]),
    setCamera: (y, p, d) => calls.push(["setCamera", y, p, d]),
    free: () => calls.push(["free"]),
  };
}

function makeTextureRecorder() {
  const log = [];
  return {
    uploadTexture(id, width, height, pixels, srgb) {
      log.push({ id, width, height, byteLength: pixels.length, srgb });
    },
    entries() {
      return log;
    },
  };
}

describe("uploadSceneTextures", () => {
  // Uploads every texture returned by sim.textures to exec.uploadTexture.
  it("uploads all scene textures to the executor", () => {
    const exec = makeTextureRecorder();
    const sim = makeFakeSim("bubble");
    const expected = sim.textures()[0];
    uploadSceneTextures(sim, exec);
    const [first] = exec.entries();
    assert.equal(exec.entries().length, 1);
    assert.equal(first.id, expected.id);
    assert.equal(first.width, expected.width);
    assert.equal(first.byteLength, expected.pixels.length);
  });
});

describe("syncSceneMeshes", () => {
  // Uploads meshes only when sim.meshVersion advances past uploadedVersion.
  it("uploads meshes only on version bump", () => {
    const uploaded = [];
    const exec = { uploadMesh: (...args) => uploaded.push(args) };
    const sim = makeFakeSim("catenoid");
    assert.equal(syncSceneMeshes(sim, exec, -1), 1);
    assert.equal(uploaded.length, 1);
    assert.equal(syncSceneMeshes(sim, exec, 1), 1);
    assert.equal(uploaded.length, 1);
    sim.setRatio(1.2);
    assert.equal(syncSceneMeshes(sim, exec, 1), 2);
    assert.equal(uploaded.length, 2);
  });
});

describe("applyInitialSceneParams", () => {
  // Applies scene-specific initial ratio, evaporation, pop, fixedTime, and camera overrides.
  it("applies bubble and catenoid overrides onto a new simulation", () => {
    const bSim = makeFakeSim("bubble");
    applyInitialSceneParams(bSim, {
      scene: "bubble",
      evap: 8.5,
      popped: true,
      fixedTime: 2.0,
      yaw: 0.5,
      pitch: null,
      dist: null,
    });
    assert.deepEqual(bSim.calls.slice(0, 3), [
      ["setEvaporation", 8.5],
      ["pop"],
      ["step", 2.0],
    ]);
    assert.equal(bSim.calls[3][0], "setCamera");

    const cSim = makeFakeSim("catenoid");
    applyInitialSceneParams(cSim, {
      scene: "catenoid",
      ratio: 1.38,
      fixedTime: null,
      yaw: null,
      pitch: null,
      dist: null,
    });
    assert.deepEqual(cSim.calls, [["setRatio", 1.38]]);
  });
});

describe("createFilmsController", () => {
  // Builds a scene, executes frames, and handles hash switches with clean teardown.
  it("builds renders and switches scenes on applyHash", () => {
    const created = [];
    const exec = {
      uploadMesh: () => {},
      uploadTexture: () => {},
      execute: () => {},
    };
    const films = {
      scene: (name) => {
        const s = makeFakeSim(name);
        created.push(s);
        return s;
      },
    };
    const canvas = { clientWidth: 640, clientHeight: 400, width: 0, height: 0 };
    const doc = {
      querySelectorAll: () => [],
      getElementById: () => null,
    };
    const win = {
      devicePixelRatio: 1,
      location: { hash: "#scene=bubble&t=1.0" },
      setTimeout: () => 1,
      clearTimeout: () => {},
      history: { replaceState: () => {} },
    };

    const ctrl = createFilmsController({ canvas, films, exec, doc, win });
    ctrl.rebuild();
    assert.equal(created.length, 1);
    assert.equal(ctrl.getSim().scene, "bubble");
    assert.equal(canvas.width, 640);

    ctrl.applyHash("#scene=catenoid&ratio=1.35&t=0");
    assert.equal(created.length, 2);
    assert.ok(created[0].calls.some(([c]) => c === "free"));
    assert.equal(ctrl.getSim().scene, "catenoid");
  });
});
