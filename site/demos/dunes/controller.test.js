import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createDunesController,
  LIVE_STEP_HOURS,
  LIVE_STEP_INTERVAL_MS,
  prepareFrame,
  presentFrame,
  syncSceneMeshes,
  uploadSceneTextures,
} from "./controller.js";

function makeFakeSim(initialVersion = 1) {
  let version = initialVersion;
  const calls = [];
  return {
    calls,
    textures: () => [{ id: 0, width: 2, height: 2, pixels: new Uint8Array(16), srgb: true }],
    meshes: () => [{ id: 0, vertices: new Float32Array(6), indices: new Uint32Array(3), surface: new Float32Array(6) }],
    meshVersion: () => version,
    bumpVersion: () => { version += 1; },
    frame: (w, h) => { calls.push(["frame", w, h]); return new Uint32Array([1, 2]); },
    readouts: () => ({
      elapsed_hours: 6,
      material: "sand",
      material_label: "Quartz sand (0.25 mm)",
      is_snow: false,
      u_star: 0.48,
      u_star_t: 0.23,
      wind_10m: 11.2,
      from_deg: 270,
      saltating: true,
      flux_kg_m_s: 0.02,
      vol_flux_m2_s: 0.00001,
      hop_m: 3.0,
      max_height_m: 3.0,
      max_slope_deg: 32.0,
      repose_deg: 33.0,
      shadowed_pct: 15.0,
      total_volume_m3: 2000,
      volume_drift_pct: 0,
      curve_u: [0, 0.8],
      curve_q_active: [0, 0.1],
      curve_q_sand: [0, 0.1],
      curve_q_snow: [0, 0.12],
    }),
    advance: (h) => { calls.push(["advance", h]); version += 1; },
    setWind: (u, d) => { calls.push(["setWind", u, d]); version += 1; },
    flipWind: () => { calls.push(["flipWind"]); version += 1; },
    setMaterial: (m) => { calls.push(["setMaterial", m]); version += 1; },
    free: () => { calls.push(["free"]); },
  };
}

function makeRecordingExec() {
  const uploaded = [];
  return {
    uploaded,
    uploadTexture: (...args) => uploaded.push(args),
    uploadMesh: (...args) => uploaded.push(args),
  };
}

describe("uploadSceneTextures", () => {
  // Uploads every texture returned by sim into the WebGL2 executor.
  it("forwards all scene textures to the executor", () => {
    const sim = makeFakeSim();
    const exec = makeRecordingExec();
    uploadSceneTextures(sim, exec);
    assert.equal(exec.uploaded.length, 1);
    assert.equal(exec.uploaded[0][0], 0);
    assert.equal(exec.uploaded[0][4], true);
  });
});

describe("syncSceneMeshes", () => {
  // Uploads meshes only when sim meshVersion changes and skips redundant uploads otherwise.
  it("uploads meshes only when mesh version advances", () => {
    const uploaded = [];
    const sim = makeFakeSim(3);
    const exec = { uploadMesh: (...args) => uploaded.push(args) };

    const v1 = syncSceneMeshes(sim, exec, -1);
    assert.equal(v1, 3);
    assert.equal(uploaded.length, 1);

    const v2 = syncSceneMeshes(sim, exec, v1);
    assert.equal(v2, 3);
    assert.equal(uploaded.length, 1);

    sim.bumpVersion();
    const v3 = syncSceneMeshes(sim, exec, v2);
    assert.equal(v3, 4);
    assert.equal(uploaded.length, 2);
  });
});

describe("createDunesController", () => {
  // Manages scene rebuilds, control handlers, live step timer, hash updates, and disposal cleanly.
  it("rebuilds scenes wires handlers steps live timer and disposes cleanly", () => {
    const sims = [];
    const aeolian = {
      scene: (slug) => {
        const s = makeFakeSim();
        s.slug = slug;
        sims.push(s);
        return s;
      },
    };
    const execCalls = [];
    const exec = {
      uploadTexture: () => execCalls.push("tex"),
      uploadMesh: () => execCalls.push("mesh"),
      execute: () => execCalls.push("exec"),
    };
    const canvas = { clientWidth: 400, clientHeight: 300, width: 0, height: 0 };
    const fluxCanvas = { width: 300, height: 185, getContext: () => null };
    const timers = new Map();
    let nextTimerId = 1;
    let lastHash = "#scene=barchans";
    const win = {
      devicePixelRatio: 1,
      location: { hash: lastHash, pathname: "/demos/dunes/", search: "" },
      history: { replaceState: (_s, _t, url) => { lastHash = url; } },
      setTimeout: (fn, ms) => {
        const id = nextTimerId++;
        timers.set(id, { fn, ms });
        return id;
      },
      clearTimeout: (id) => { timers.delete(id); },
    };
    const doc = {
      body: { dataset: {} },
      getElementById: () => null,
      querySelectorAll: () => [],
    };

    const ctrl = createDunesController({ canvas, fluxCanvas, aeolian, exec, doc, win });
    ctrl.rebuild();
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(sims.length, 1);
    assert.equal(sims[0].slug, "barchans");
    assert.equal(timers.size, 1);
    assert.equal([...timers.values()][0].ms, LIVE_STEP_INTERVAL_MS);

    // Firing the live timer advances by LIVE_STEP_HOURS and reschedules.
    const firstTimer = [...timers.values()][0];
    timers.clear();
    firstTimer.fn();
    assert.ok(sims[0].calls.some((c) => c[0] === "advance" && c[1] === LIVE_STEP_HOURS));
    assert.equal(timers.size, 1);

    // Pause clears timer; resume reschedules.
    ctrl.handlers.onTogglePause();
    assert.equal(ctrl.getState().paused, true);
    assert.equal(timers.size, 0);
    ctrl.handlers.onTogglePause();
    assert.equal(ctrl.getState().paused, false);
    assert.equal(timers.size, 1);

    // Wind, material, step, and flip handlers forward to sim.
    ctrl.handlers.onStepHours(6.0);
    ctrl.handlers.onUStar(0.60);
    ctrl.handlers.onDir(180);
    ctrl.handlers.onFlipWind();
    assert.equal(ctrl.getState().dir, 0);
    ctrl.handlers.onMaterial("fresh-snow");
    assert.ok(sims[0].calls.some((c) => c[0] === "flipWind"));
    assert.ok(sims[0].calls.some((c) => c[0] === "setMaterial" && c[1] === "fresh-snow"));

    // Switching scene and restarting frees the prior sim and creates a new one.
    ctrl.handlers.onScene("snowfence");
    assert.equal(sims.length, 2);
    assert.equal(sims[1].slug, "snowfence");
    assert.ok(sims[0].calls.some((c) => c[0] === "free"));

    ctrl.handlers.onRestart();
    assert.equal(sims.length, 3);

    // Hash change with still=1 pauses live stepping and applies overrides.
    ctrl.applyHash("#scene=reversal&mat=old-snow&ustar=0.55&dir=90&still=1");
    assert.equal(ctrl.getState().paused, true);
    assert.equal(timers.size, 0);
    assert.ok(lastHash.length > 0);

    ctrl.dispose();
    assert.equal(ctrl.getSim(), null);
  });

  // Exercises prepareFrame, presentFrame, and overlapped bootInitial with prewarm wait and onSceneReady callback.
  it("supports prepareFrame presentFrame and overlapped bootInitial startup", async () => {
    const sim = makeFakeSim(2);
    const makeSpyExec = () => {
      const executed = [];
      const uploadedMeshes = [];
      return {
        executed: () => [...executed],
        uploadedMeshes: () => [...uploadedMeshes],
        exec: {
          uploadTexture: () => {},
          uploadMesh: (...args) => uploadedMeshes.push(args),
          execute: (words) => executed.push(Array.from(words)),
          waitForPrewarm: async () => { executed.push("waited"); },
        },
      };
    };
    const spy = makeSpyExec();
    const { exec } = spy;
    const canvas = { clientWidth: 320, clientHeight: 200, width: 0, height: 0 };
    const fluxCanvas = { width: 300, height: 185, getContext: () => null };
    const doc = { body: { dataset: {} }, getElementById: () => null, querySelectorAll: () => [] };
    const win = {
      devicePixelRatio: 2,
      location: { hash: "#scene=barchans&still=1", pathname: "/demos/dunes/", search: "" },
      history: { replaceState: () => {} },
      setTimeout: () => 1,
      clearTimeout: () => {},
    };

    const prepared = prepareFrame(sim, exec, canvas, win, -1);
    assert.equal(prepared.uploadedVersion, 2);
    assert.equal(canvas.width, 640);
    assert.equal(canvas.height, 400);
    assert.equal(spy.uploadedMeshes().length, 1);
    assert.deepEqual(Array.from(prepared.words), [1, 2]);

    presentFrame(exec, doc, fluxCanvas, prepared.words, prepared.readouts);
    assert.deepEqual(spy.executed(), [Array.from(prepared.words)]);

    let readyCalls = 0;
    const aeolian = { scene: () => makeFakeSim(1) };
    const ctrl = createDunesController({
      canvas,
      fluxCanvas,
      aeolian,
      exec,
      doc,
      win,
      onSceneReady: () => { readyCalls += 1; },
    });
    await ctrl.bootInitial();
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(readyCalls, 1);
    assert.ok(spy.executed().includes("waited"));
    ctrl.dispose();
  });
});
