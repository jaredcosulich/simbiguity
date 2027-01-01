import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createOrbitsController,
  syncSceneMeshes,
  uploadSceneTextures,
} from "./controller.js";

function makeStubSim(preset = "inner") {
  let version = 1;
  let freed = false;
  const calls = [];
  return {
    preset,
    calls,
    isFreed: () => freed,
    meshVersion: () => version,
    bumpVersion: () => {
      version += 1;
    },
    meshes: () => [{ id: 0, vertices: new Float32Array(6), indices: new Uint32Array(3), surface: null }],
    textures: () => [{ id: 0, width: 2, height: 2, pixels: new Uint8Array(16), srgb: true }],
    frame: () => new Uint32Array([1, 2]),
    step: (d) => calls.push(["step", d]),
    setScaleMode: (m) => calls.push(["scale", m]),
    setIntegrator: (i) => calls.push(["integrator", i]),
    setTimeRate: (r) => calls.push(["rate", r]),
    setCamera: (...a) => calls.push(["cam", ...a]),
    launchHohmann: (t) => calls.push(["hohmann", t]),
    addTrojans: (n) => calls.push(["trojans", n]),
    setKozaiInclination: (deg) => calls.push(["kozaiInc", deg]),
    readouts: () => ({
      preset,
      scaleMode: "orrery",
      scaleLabel: "Orrery",
      integrator: "Yoshida4",
      elapsedDays: 14,
      elapsedYears: 0.04,
      relEnergyErr: 1e-12,
      relAngMomErr: 1e-14,
      mercurySpeedKmS: 47.4,
      mercuryPeriKmS: 59.0,
      mercuryAphKmS: 38.9,
      equalAreaSpread: 1e-15,
      hohmannDv1KmS: 2.945,
      hohmannDv2KmS: 2.649,
      hohmannTotalKmS: 5.594,
      hohmannTimeDays: 258.9,
      hohmannRemainingDays: 120.0,
      craftRadiusAu: 1.3,
      craftSpeedKmS: 24.5,
      craftStatus: "Coasting",
      jupiterMu: 9.537e-4,
      sunEarthL1Km: 1.4976e6,
      trojansBound: 32,
      trojansTotal: 32,
      trojansMaxDevDeg: 10.5,
      l1Escaped: 14,
      l1Total: 16,
      neptunePlutoRatio: 1.5,
      resonanceAngleDeg: 180,
      resonanceStatus: "Librating",
      resonanceHalfAmpDeg: 78,
      neptunePlutoMinAu: 18.5,
      resonanceSeries: [],
      showdownSeries: [],
    }),
    free: () => {
      freed = true;
    },
  };
}

function makeStubEnv(hash = "#preset=inner&still=1") {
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
  const win = {
    location: { hash },
    devicePixelRatio: 1,
    setInterval: () => 7,
    clearInterval: () => {},
  };
  return { exec, execCalls, canvas, doc, win };
}

describe("uploadSceneTextures", () => {
  // Uploads every procedural planet texture descriptor to the WebGL2 executor.
  it("uploads all scene textures to the executor", () => {
    const sim = makeStubSim();
    const { exec, execCalls } = makeStubEnv();
    uploadSceneTextures(sim, exec);
    assert.equal(execCalls.filter((c) => c[0] === "tex").length, 1);
  });
});

describe("syncSceneMeshes", () => {
  // Uploads meshes only when meshVersion advances and skips unchanged frames.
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

describe("createOrbitsController", () => {
  // Rebuilds from hash, routes scale/integrator/Hohmann/Trojan/preset handlers, and disposes cleanly.
  it("manages scene lifecycle control handlers hash updates and disposal", () => {
    const sims = [];
    const orbits = {
      scene: (preset) => {
        const s = makeStubSim(preset);
        sims.push(s);
        return s;
      },
    };
    const env = makeStubEnv("#preset=hohmann&scale=true&days=20&still=1");
    const ctrl = createOrbitsController({
      canvas: env.canvas,
      chartCanvas: null,
      orbits,
      exec: env.exec,
      doc: env.doc,
      win: env.win,
    });

    ctrl.rebuild();
    assert.equal(env.doc.body.dataset.ready, "true");
    assert.equal(sims.length, 1);
    assert.ok(sims[0].calls.some((c) => c[0] === "scale" && c[1] === "true"));
    assert.ok(sims[0].calls.some((c) => c[0] === "step" && c[1] === 20));

    ctrl.handlers.onLaunchHohmann("venus");
    assert.ok(sims[0].calls.some((c) => c[0] === "hohmann" && c[1] === "venus"));

    ctrl.handlers.onIntegrator("leapfrog");
    assert.ok(sims[0].calls.some((c) => c[0] === "integrator" && c[1] === "leapfrog"));

    ctrl.handlers.onPreset("trojans");
    assert.equal(sims.length, 2);
    assert.equal(sims[0].isFreed(), true);
    assert.equal(sims[1].preset, "trojans");

    ctrl.handlers.onAddTrojans(48);
    assert.ok(sims[1].calls.some((c) => c[0] === "trojans" && c[1] === 48));

    ctrl.applyHash("#preset=kozai&inclination=50&still=1");
    assert.equal(sims.length, 3);
    assert.equal(sims[2].preset, "kozai");
    assert.ok(sims[2].calls.some((c) => c[0] === "kozaiInc" && c[1] === 50));

    ctrl.handlers.onKozaiInclination(200);
    assert.ok(sims[2].calls.some((c) => c[0] === "kozaiInc" && c[1] === 180));
    ctrl.handlers.onKozaiInclination(Number.NaN);
    assert.equal(sims[2].calls.filter((c) => c[0] === "kozaiInc").length, 2);

    ctrl.dispose();
    assert.equal(sims[2].isFreed(), true);
    assert.equal(ctrl.getSim(), null);
  });
});
