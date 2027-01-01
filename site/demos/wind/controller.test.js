import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createWindController,
  instantiateWindScene,
  LIVE_STEP_INTERVAL_MS,
  LIVE_STEP_SECONDS,
  prepareFrame,
  presentFrame,
  syncWindMeshes,
  uploadSceneTextures,
} from "./controller.js";

function makeFakeSim(initialVersion = 1) {
  let version = initialVersion;
  const calls = [];
  return {
    calls,
    textures: () => [
      { id: 0, width: 4, height: 2, pixels: new Uint8Array(32), srgb: true },
      { id: 3, width: 8, height: 8, pixels: new Uint8Array(256), srgb: false },
    ],
    meshes: () => [
      { id: 0, vertices: new Float32Array(6), indices: new Uint32Array(3), surface: new Float32Array(6) },
    ],
    meshVersion: () => version,
    bumpVersion: () => { version += 1; },
    frame: (w, h) => { calls.push(["frame", w, h]); return new Uint32Array([1, 2]); },
    readouts: () => ({
      elapsed_s: 1.0,
      mean_speed_m_s: 8.2,
      from_deg: 270,
      roughness_m: 0.03,
      u_star_m_s: 0.45,
      upwind_10m_m_s: 8.0,
      center_10m_m_s: 9.2,
      center_inst_m_s: 10.5,
      downwind_10m_m_s: 6.4,
      speed_up_pct: 15.0,
      lee_ratio: 0.8,
      sigma_u_over_ustar: 2.2,
      gust_envelope: 1.25,
      grass_bend_pct: 32.0,
      max_divergence: 1e-6,
      profile_z: [2, 10, 50],
      profile_u: [6.0, 8.2, 11.4],
    }),
    advance: (dt) => { calls.push(["advance", dt]); version += 1; },
    setWind: (speed, dir) => { calls.push(["setWind", speed, dir]); version += 1; },
    setRoughness: (z0) => { calls.push(["setRoughness", z0]); version += 1; },
    free: () => { calls.push(["free"]); },
  };
}

describe("uploadSceneTextures", () => {
  // Preserves locked scanned terrain atlas textures while uploading dynamic demo textures.
  it("uploads textures and preserves locked scanned terrain atlas slots", () => {
    const uploaded = [];
    const sim = makeFakeSim();
    const exec = {
      _scannedTerrainAtlasIds: new Set([0]),
      uploadTexture: (...a) => uploaded.push(a),
    };
    const ids = uploadSceneTextures(sim, exec);
    assert.deepEqual(ids, [3]);
    assert.equal(uploaded.length, ids.length);
  });
});

describe("syncWindMeshes", () => {
  // Uploads meshes only when sim meshVersion changes and skips redundant uploads otherwise.
  it("uploads meshes only when mesh version advances", () => {
    const uploaded = [];
    const sim = makeFakeSim(2);
    const exec = { uploadMesh: (...a) => uploaded.push(a) };

    const v1 = syncWindMeshes(sim, exec, -1);
    assert.equal(v1, 2);
    assert.equal(uploaded.length, 1);

    const v2 = syncWindMeshes(sim, exec, v1);
    assert.equal(v2, 2);
    assert.equal(uploaded.length, 1);

    sim.bumpVersion();
    const v3 = syncWindMeshes(sim, exec, v2);
    assert.equal(v3, 3);
    assert.equal(uploaded.length, 2);
  });
});

describe("createWindController", () => {
  // Rebuilds scenes schedules live animation ticks applies hash changes and disposes cleanly.
  it("rebuilds scenes steps live timer applies hash and disposes cleanly", () => {
    const sims = [];
    const wind = {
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
    const profileCanvas = { width: 300, height: 185, getContext: () => null };
    const timers = new Map();
    let nextTimerId = 1;
    let readyCalls = 0;
    const win = {
      devicePixelRatio: 1,
      location: { hash: "#scene=gusty-afternoon", pathname: "/demos/wind/", search: "" },
      history: { replaceState: () => {} },
      setTimeout: (fn, ms) => {
        const id = nextTimerId++;
        timers.set(id, { fn, ms });
        return id;
      },
      clearTimeout: (id) => { timers.delete(id); },
    };
    const doc = {
      body: { dataset: {} },
      querySelectorAll: () => [],
      getElementById: () => null,
    };

    const ctrl = createWindController({
      wind,
      exec,
      canvas,
      profileCanvas,
      doc,
      win,
      onSceneReady: () => { readyCalls += 1; },
    });
    ctrl.rebuild();
    assert.equal(sims.length, 1);
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(readyCalls, 1);
    assert.equal(timers.size, 1);
    const [[firstId, firstTimer]] = timers.entries();
    assert.equal(firstTimer.ms, LIVE_STEP_INTERVAL_MS);
    timers.delete(firstId);
    firstTimer.fn();
    assert.ok(sims[0].calls.some((c) => c[0] === "advance" && c[1] === LIVE_STEP_SECONDS));

    ctrl.applyHash("#scene=wind-over-ridge&still=1");
    assert.equal(sims.length, 2);
    assert.equal(ctrl.getState().paused, true);
    assert.equal(timers.size, 0);

    ctrl.dispose();
    assert.equal(ctrl.getSim(), null);
    assert.ok(sims[1].calls.some((c) => c[0] === "free"));
  });

  // Counts scene-building bridge calls during boot for both a default hash and a custom shared link, confirming single-build single-solve boot with zero follow-up setWind or setRoughness calls.
  it("builds once with zero follow-up setter calls on default and shared-link boot", async () => {
    for (const { label, hash, expectedScene, expectedSpeed, expectedDir, expectedRoughness } of [
      {
        label: "default ridge hash",
        hash: "",
        expectedScene: "ridge",
        expectedSpeed: 11,
        expectedDir: 270,
        expectedRoughness: 0.03,
      },
      {
        label: "custom shared link",
        hash: "#scene=forest&speed=18&dir=215&z0=0.75",
        expectedScene: "forest",
        expectedSpeed: 18,
        expectedDir: 215,
        expectedRoughness: 0.75,
      },
    ]) {
      const bridgeCalls = [];
      let activeSim = null;
      const wind = {
        scene: (slug) => {
          bridgeCalls.push(["scene", slug]);
          activeSim = makeFakeSim();
          return activeSim;
        },
        sceneWithConfig: (slug, speed, dir, roughness) => {
          bridgeCalls.push(["sceneWithConfig", slug, speed, dir, roughness]);
          activeSim = makeFakeSim();
          return activeSim;
        },
      };
      let prewarmWaits = 0;
      const exec = {
        uploadTexture: () => {},
        uploadMesh: () => {},
        execute: () => {},
        waitForPrewarm: async () => { prewarmWaits += 1; },
      };
      const canvas = { clientWidth: 400, clientHeight: 300, width: 0, height: 0 };
      const profileCanvas = { width: 300, height: 185, getContext: () => null };
      const win = {
        devicePixelRatio: 1,
        location: { hash, pathname: "/demos/wind/", search: "" },
        history: { replaceState: () => {} },
        setTimeout: () => 1,
        clearTimeout: () => {},
      };
      const doc = {
        body: { dataset: {} },
        querySelectorAll: () => [],
        getElementById: () => null,
      };

      const ctrl = createWindController({ wind, exec, canvas, profileCanvas, doc, win });
      await ctrl.bootInitial();

      assert.equal(bridgeCalls.length, 1, `${label}: expected exactly 1 scene-building call`);
      assert.deepEqual(bridgeCalls[0], [
        "sceneWithConfig",
        expectedScene,
        expectedSpeed,
        expectedDir,
        expectedRoughness,
      ]);
      assert.equal(
        activeSim.calls.filter((c) => c[0] === "setWind" || c[0] === "setRoughness").length,
        0,
        `${label}: must not invoke setWind or setRoughness after sceneWithConfig`,
      );
      assert.equal(prewarmWaits, 1);
      assert.equal(doc.body.dataset.ready, "true");
      ctrl.dispose();
    }
  });

  // Verifies instantiateWindScene fallback path plus prepareFrame and presentFrame helpers directly.
  it("exercises instantiateWindScene fallback plus prepareFrame and presentFrame helpers", () => {
    const legacySim = makeFakeSim(3);
    const legacyWind = { scene: () => legacySim };
    instantiateWindScene(legacyWind, { scene: "ridge", speed: 19, dir: 210, roughness: 0.4 });
    assert.ok(legacySim.calls.some((c) => c[0] === "setWind" && c[1] === 19 && c[2] === 210));
    assert.ok(legacySim.calls.some((c) => c[0] === "setRoughness" && c[1] === 0.4));

    const canvas = { clientWidth: 200, clientHeight: 100, width: 0, height: 0 };
    const exec = {
      calls: [],
      uploadMesh() {
        this.calls.push("mesh");
      },
      execute(words) {
        this.calls.push(["exec", words.length]);
      },
    };
    const prep = prepareFrame(legacySim, exec, canvas, { devicePixelRatio: 2 }, -1);
    assert.equal(prep.uploadedVersion, 5);
    assert.equal(canvas.width, 400);
    assert.equal(canvas.height, 200);
    assert.equal(prep.words.length, 2);

    const doc = { getElementById: () => null };
    const profileCanvas = { width: 300, height: 185, getContext: () => null };
    presentFrame(exec, doc, profileCanvas, prep.words, prep.readouts);
    assert.deepEqual(exec.calls, ["mesh", ["exec", 2]]);
  });
});
