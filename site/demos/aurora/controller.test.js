import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  applyStateToScene,
  createAuroraController,
  LIVE_STEP_INTERVAL_MS,
  LIVE_STEP_SECONDS,
  resetUploadedResourcesForPresetSwitch,
  syncSceneGpuResources,
} from "./controller.js";

function makeFakeSim() {
  let version = 1;
  const log = [];
  return {
    log,
    step: (dt) => {
      log.push(["step", dt]);
      version += 1;
    },
    setParams: (kp, e0) => {
      log.push(["setParams", kp, e0]);
      version += 1;
    },
    triggerSubstorm: (s) => {
      log.push(["triggerSubstorm", s]);
      version += 1;
    },
    setCamera: (y, p, d) => {
      log.push(["setCamera", y, p, d]);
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
      preset: "quiet",
      kp: 2.0,
      energyKev: 2.4,
      ovalLatDeg: 64.8,
      powerGw: 18.0,
      peakGreenKm: 124.0,
      peakRedKm: 267.0,
      peakVioletKm: 112.0,
      redAboveGreenKm: 143.0,
      lShell: 5.51,
      lossConeDeg: 3.55,
      bEqNt: 186.0,
      energyDrift: 1e-15,
      mirrorBounces: 0,
      precipitations: 0,
      profile: [[100, 1, 0, 0], [260, 0, 1, 0]],
    }),
    free: () => log.push(["free"]),
  };
}

function makeFakeEl(extra = {}) {
  const listeners = new Map();
  const el = {
    textContent: "",
    value: "",
    hidden: false,
    dataset: {},
    addEventListener: (t, fn) => listeners.set(t, fn),
    setAttribute: () => {},
    trigger: (t) => listeners.get(t)?.({ target: el }),
    ...extra,
  };
  return el;
}

describe("syncSceneGpuResources", () => {
  // Uploads meshes and textures only when sim.meshVersion advances.
  it("uploads meshes and textures once per meshVersion change", () => {
    const sim = makeFakeSim();
    const exec = {
      uploaded: [],
      uploadMesh(id) {
        this.uploaded.push(["mesh", id]);
      },
      uploadTexture(id) {
        this.uploaded.push(["tex", id]);
      },
    };
    const v1 = syncSceneGpuResources(sim, exec, -1);
    const v2 = syncSceneGpuResources(sim, exec, v1);
    assert.equal(v1, sim.meshVersion());
    assert.equal(v2, v1);
    assert.deepEqual(exec.uploaded, [["mesh", 0], ["tex", 0]]);
  });

  // With per-id versions, a live step uploads only dirty curtain meshes/textures and orbit uploads only water texture.
  it("uploads only dirty curtain resources on live step and water texture on orbit", () => {
    let globalVersion = 1;
    const meshVersions = [1, 1, 1, 1, 1];
    const texVersions = [1, 1, 1, 1];
    const sim = {
      copiedMeshes: [],
      copiedTextures: [],
      meshVersion: () => globalVersion,
      meshCount: () => meshVersions.length,
      meshVersionAt: (id) => meshVersions[id],
      mesh(id) {
        this.copiedMeshes.push(id);
        return {
          id,
          vertices: new Float32Array([id]),
          indices: new Uint32Array([0]),
          surface: null,
        };
      },
      textureCount: () => texVersions.length,
      textureVersion: (id) => texVersions[id],
      texture(id) {
        this.copiedTextures.push(id);
        return { id, width: 1, height: 1, pixels: new Uint8Array(4), srgb: true };
      },
    };
    const exec = {
      uploaded: [],
      uploadMesh(id) {
        this.uploaded.push(["mesh", id]);
      },
      uploadTexture(id) {
        this.uploaded.push(["tex", id]);
      },
    };
    const cache = { meshes: new Map(), textures: new Map() };

    // Initial sync uploads every mesh (0..4) and texture (0..3).
    let v = syncSceneGpuResources(sim, exec, -1, cache);
    assert.equal(v, 1);
    assert.deepEqual(sim.copiedMeshes, [0, 1, 2, 3, 4]);
    assert.deepEqual(sim.copiedTextures, [0, 1, 2, 3]);

    // Live step bumps only curtain meshes (3, 4) and curtain texture (3).
    exec.uploaded.length = 0;
    sim.copiedMeshes.length = 0;
    sim.copiedTextures.length = 0;
    globalVersion += 1;
    meshVersions[3] += 1;
    meshVersions[4] += 1;
    texVersions[3] += 1;
    v = syncSceneGpuResources(sim, exec, v, cache);
    assert.equal(v, 2);
    assert.deepEqual(sim.copiedMeshes, [3, 4]);
    assert.deepEqual(sim.copiedTextures, [3]);
    assert.deepEqual(exec.uploaded, [["mesh", 3], ["mesh", 4], ["tex", 3]]);

    // Orbit bumps only water reflection texture (1) and zero meshes.
    exec.uploaded.length = 0;
    sim.copiedMeshes.length = 0;
    sim.copiedTextures.length = 0;
    globalVersion += 1;
    texVersions[1] += 1;
    v = syncSceneGpuResources(sim, exec, v, cache);
    assert.equal(v, 3);
    assert.deepEqual(sim.copiedMeshes, []);
    assert.deepEqual(sim.copiedTextures, [1]);
    assert.deepEqual(exec.uploaded, [["tex", 1]]);
  });
});

describe("createAuroraController", () => {
  // Manages scene rebuilds, camera/time hash restoration, live stepping timer, sliders, substorm trigger, and pause.
  it("manages scene lifecycle timers controls and hash updates", () => {
    const sims = [];
    const aurora = {
      scene: (preset) => {
        const s = makeFakeSim();
        s.preset = preset;
        sims.push(s);
        return s;
      },
    };
    const executed = [];
    const exec = {
      uploadMesh: () => {},
      uploadTexture: () => {},
      execute: (buf) => executed.push(buf.length),
    };
    const timers = new Map();
    let nextTimer = 1;
    const win = {
      devicePixelRatio: 1,
      location: { hash: "#preset=quiet&t=0.5&cam=10,5,45" },
      history: {
        replaceState: (_s, _t, h) => {
          win.location.hash = h;
        },
      },
      setTimeout: (fn, ms) => {
        const id = nextTimer++;
        timers.set(id, { fn, ms });
        return id;
      },
      clearTimeout: (id) => timers.delete(id),
    };
    const tabs = [
      makeFakeEl({ dataset: { preset: "quiet" } }),
      makeFakeEl({ dataset: { preset: "substorm" } }),
    ];
    const byId = new Map([
      ["kp-slider", makeFakeEl({ value: "2.0" })],
      ["e0-slider", makeFakeEl({ value: "2.4" })],
      ["substorm-btn", makeFakeEl()],
      ["pause", makeFakeEl()],
      ["restart", makeFakeEl()],
      ["dipole-box", makeFakeEl()],
    ]);
    const doc = {
      getElementById: (id) => byId.get(id) ?? null,
      querySelectorAll: (sel) => (sel === ".tabs button[data-preset]" ? tabs : []),
    };
    const canvas = { clientWidth: 400, clientHeight: 300, width: 0, height: 0 };

    const ctrl = createAuroraController({ canvas, chartCanvas: null, aurora, exec, doc, win });
    ctrl.rebuild();

    assert.equal(sims.length, 1);
    assert.equal(ctrl.getSim(), sims[0]);
    assert.ok(sims[0].log.some(([op, v]) => op === "step" && v === 0.5));
    assert.ok(sims[0].log.some(([op]) => op === "setCamera"));
    assert.equal(timers.size, 1);

    // Fire one scheduled live timer tick.
    const [[tid, entry]] = Array.from(timers.entries());
    assert.equal(entry.ms, LIVE_STEP_INTERVAL_MS);
    timers.delete(tid);
    entry.fn();
    assert.ok(sims[0].log.some(([op, v]) => op === "step" && v === LIVE_STEP_SECONDS));

    // Trigger sliders, substorm pulse, pause, preset switch, restart, and applyHash.
    byId.get("kp-slider").value = "6.0";
    byId.get("kp-slider").trigger("input");
    byId.get("e0-slider").value = "8.0";
    byId.get("e0-slider").trigger("input");
    byId.get("substorm-btn").trigger("click");
    assert.ok(sims[0].log.some(([op, kp, e0]) => op === "setParams" && kp === 6 && e0 === 8));
    assert.ok(sims[0].log.some(([op]) => op === "triggerSubstorm"));

    // Pause clears pending timer and preserves paused state across preset tab switch.
    byId.get("pause").trigger("click");
    assert.equal(timers.size, 0);
    tabs[1].trigger("click");
    assert.equal(sims.length, 2);
    assert.equal(sims[1].preset, "substorm");
    assert.ok(sims[0].log.some(([op]) => op === "free"));
    assert.equal(timers.size, 0);

    // Restart resumes playback; applyHash rebuilds from a new hash.
    byId.get("restart").trigger("click");
    assert.equal(sims.length, 3);
    assert.equal(timers.size, 1);

    ctrl.applyHash("#preset=dipole&still=1");
    assert.equal(sims.length, 4);
    assert.equal(sims[3].preset, "dipole");
    assert.equal(timers.size, 0);
    assert.ok(executed.length >= 6);
  });

  // Verifies applyStateToScene skips redundant setParams on default preset parameters and applies overrides when non-default.
  it("applies only non-default params time and camera via applyStateToScene", () => {
    const defaultSim = makeFakeSim();
    applyStateToScene(defaultSim, {
      preset: "quiet",
      kp: 2.0,
      e0: 2.4,
      t: 0,
      cam: null,
    });
    assert.deepEqual(defaultSim.log, []);

    const overrideSim = makeFakeSim();
    applyStateToScene(overrideSim, {
      preset: "quiet",
      kp: 6.5,
      e0: 2.4,
      t: 1.25,
      cam: [90, 45, 50],
    });
    assert.equal(overrideSim.log.length, 3);
    assert.deepEqual(overrideSim.log[0], ["setParams", 6.5, 2.4]);
    assert.deepEqual(overrideSim.log[1], ["step", 1.25]);
    assert.equal(overrideSim.log[2][0], "setCamera");
    assert.ok(Math.abs(overrideSim.log[2][1] - Math.PI / 2) < 1e-9);
    assert.equal(overrideSim.log[2][3], 50);
  });

  // Verifies resetUploadedResourcesForPresetSwitch preserves static fjord resources across fjord switches and resets on dipole switches.
  it("preserves static fjord GPU caches across fjord switches and clears on dipole", () => {
    const cache = {
      meshes: new Map([
        [0, 1],
        [1, 1],
        [2, 1],
        [3, 4],
        [4, 4],
      ]),
      textures: new Map([
        [0, 1],
        [1, 2],
        [2, 1],
        [3, 5],
      ]),
    };
    const kept = resetUploadedResourcesForPresetSwitch(cache, true, true);
    assert.equal(kept, cache);
    assert.deepEqual(Array.from(kept.meshes.keys()), [0, 1, 2]);
    assert.deepEqual(Array.from(kept.textures.keys()), [0, 2]);

    const cleared = resetUploadedResourcesForPresetSwitch(kept, true, false);
    assert.equal(cleared.meshes.size, 0);
    assert.equal(cleared.textures.size, 0);

    const fresh = resetUploadedResourcesForPresetSwitch(null, true, true);
    assert.equal(fresh.meshes.size, 0);
    assert.equal(fresh.textures.size, 0);
  });

  // Verifies bootInitial overlaps scene setup with waitForPrewarm, executes frame 0 once, fires onSceneReady, and reuses static fjord GPU assets when switching presets.
  it("overlaps bootInitial with prewarm and reuses static fjord GPU uploads on preset switch", async () => {
    let releasePrewarm;
    const prewarmGate = new Promise((resolve) => {
      releasePrewarm = resolve;
    });
    const makeVersionedSim = (preset) => {
      const log = [];
      return {
        preset,
        log,
        meshVersion: () => 1,
        meshCount: () => 5,
        meshVersionAt: () => 1,
        mesh: (id) => ({
          id,
          vertices: new Float32Array([id]),
          indices: new Uint32Array([0]),
          surface: null,
        }),
        textureCount: () => 4,
        textureVersion: () => 1,
        texture: (id) => ({ id, width: 1, height: 1, pixels: new Uint8Array(4), srgb: true }),
        setParams: (kp, e0) => log.push(["setParams", kp, e0]),
        step: (dt) => log.push(["step", dt]),
        setCamera: () => {},
        frame: () => new Uint32Array([1]),
        readouts: () => ({
          preset,
          kp: 2.0,
          energyKev: 2.4,
          ovalLatDeg: 64.8,
          powerGw: 18.0,
          peakGreenKm: 124.0,
          peakRedKm: 267.0,
          peakVioletKm: 112.0,
          redAboveGreenKm: 143.0,
          lShell: 5.51,
          lossConeDeg: 3.55,
          bEqNt: 186.0,
          energyDrift: 1e-15,
          mirrorBounces: 0,
          precipitations: 0,
          profile: [],
        }),
        free: () => log.push(["free"]),
      };
    };
    const sims = [];
    const exec = {
      events: [],
      uploaded: [],
      uploadMesh(id) {
        this.uploaded.push(["mesh", id]);
      },
      uploadTexture(id) {
        this.uploaded.push(["tex", id]);
      },
      async waitForPrewarm() {
        this.events.push("waitForPrewarm");
        await prewarmGate;
      },
      execute() {
        this.events.push("execute");
      },
    };
    const aurora = {
      scene: (preset) => {
        const s = makeVersionedSim(preset);
        sims.push(s);
        exec.events.push(`scene:${preset}`);
        return s;
      },
    };
    const win = {
      devicePixelRatio: 1,
      location: { hash: "#preset=quiet&still=1" },
      history: {
        replaceState: (_s, _t, h) => {
          win.location.hash = h;
        },
      },
      setTimeout: () => 1,
      clearTimeout: () => {},
    };
    const doc = {
      getElementById: () => null,
      querySelectorAll: () => [],
    };
    const canvas = { clientWidth: 320, clientHeight: 240, width: 0, height: 0 };

    const ctrl = createAuroraController({
      canvas,
      chartCanvas: null,
      aurora,
      exec,
      doc,
      win,
      onSceneReady: () => exec.events.push("ready"),
    });

    const bootPromise = ctrl.bootInitial();
    assert.deepEqual(exec.events, ["scene:quiet", "waitForPrewarm"]);
    assert.equal(sims[0].log.some(([op]) => op === "setParams"), false);
    assert.deepEqual(exec.uploaded, [
      ["mesh", 0],
      ["mesh", 1],
      ["mesh", 2],
      ["mesh", 3],
      ["mesh", 4],
      ["tex", 0],
      ["tex", 1],
      ["tex", 2],
      ["tex", 3],
    ]);

    releasePrewarm();
    await bootPromise;
    assert.deepEqual(exec.events, ["scene:quiet", "waitForPrewarm", "execute", "ready"]);

    // Switching from quiet to substorm skips static fjord meshes (0..2) and textures (0, 2).
    exec.uploaded.length = 0;
    ctrl.applyHash("#preset=substorm&still=1");
    assert.deepEqual(exec.uploaded, [
      ["mesh", 3],
      ["mesh", 4],
      ["tex", 1],
      ["tex", 3],
    ]);
  });
});
