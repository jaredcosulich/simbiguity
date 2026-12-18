import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  advanceInitialErosion,
  createLandscapeController,
  initialTerrainViewMode,
  presetGridSize,
  yieldTask,
} from "./controller.js";

function makeStubs(initialHash = "") {
  let hash = initialHash;
  const hashes = [];
  const uploads = [];
  const frames = [];
  const rafQueue = [];
  const cancelled = [];

  const doc = {
    elements: new Map(),
    getElementById(id) {
      if (!this.elements.has(id)) {
        this.elements.set(id, {
          textContent: "",
          value: "",
          hidden: false,
          attrs: {},
          setAttribute(k, v) { this.attrs[k] = v; },
        });
      }
      return this.elements.get(id);
    },
    querySelectorAll() { return []; },
  };

  const baseCalls = [];
  class FakeLandscape {
    constructor(opts) { this.opts = opts; baseCalls.push(["new", opts.world]); }
    meshes() { return [{ id: 0, vertices: new Float32Array([1]), indices: new Uint32Array([0]), surface: null }]; }
    textures() { return [{ id: 1, width: 1, height: 1, pixels: new Uint8Array([255, 0, 0, 255]), srgb: true }]; }
    setSky(h, t) { baseCalls.push(["setSky", h, t]); }
    setRain(r) { baseCalls.push(["setRain", r]); }
    setView(v) { baseCalls.push(["setView", v]); }
    setWorld(w) { baseCalls.push(["setWorld", w]); }
    setDebugRings(r) { baseCalls.push(["setDebugRings", r]); }
    look(y, p) { baseCalls.push(["look", y, p]); }
    step(f, s, dt) { baseCalls.push(["step", f, s, dt]); }
    reset() { baseCalls.push(["reset"]); }
    frame(w, h) { return new Uint32Array([1, w, h]); }
    readouts() {
      return {
        eye: { x: 0, y: 20, z: 0 },
        groundY: 18,
        hour: 12,
        sunElevationDeg: 45,
        turbidity: 2,
        transmittance4km: [0.9, 0.85, 0.78],
        transmittance10kmG: 0.72,
        clipmapRings: 7,
        clipmapVertices: 1000,
        lod0Count: 10,
        lodCoarseCount: 20,
        impostorCount: 100,
      };
    }
  }

  const terrainCalls = [];
  const makeTerrainWorld = ({ preset, seed, size }) => {
    let yr = 0;
    let st = 0;
    terrainCalls.push(["world", preset, seed, size]);
    return {
      preset,
      meshes() { return [{ id: 0, vertices: new Float32Array([2]), indices: new Uint32Array([0]), surface: null }]; },
      setSky(h, t) { terrainCalls.push(["setSky", h, t]); },
      setView(v) { terrainCalls.push(["setView", v]); },
      setDebugRings(r) { terrainCalls.push(["setDebugRings", r]); },
      stepYears(y) { yr += y; terrainCalls.push(["stepYears", y]); },
      stepStorm(s) { st += s; terrainCalls.push(["stepStorm", s]); },
      years() { return yr; },
      stormSeconds() { return st; },
      look(y, p) { terrainCalls.push(["look", y, p]); },
      move(f, s, dt) { terrainCalls.push(["move", f, s, dt]); },
      reset() { yr = 0; st = 0; terrainCalls.push(["reset"]); },
      free() { terrainCalls.push(["free", preset]); },
      frame(w, h) { return new Uint32Array([2, w, h]); },
      readouts() {
        return {
          eye: { x: 0, y: 560, z: 1180 },
          groundY: 120,
          hour: 10,
          sunElevationDeg: 40,
          turbidity: 2,
          transmittance4km: [0.9, 0.85, 0.78],
          transmittance10kmG: 0.72,
          clipmapRings: 6,
          clipmapVertices: 8000,
          elapsedYears: yr,
          elapsedStormSeconds: st,
          reliefMeters: 150,
        };
      },
    };
  };

  let renderLoads = 0;
  let terrainLoads = 0;
  const ctrl = createLandscapeController({
    doc,
    canvas: { width: 0, height: 0 },
    unsupported: {},
    exec: {
      uploadMesh: (...args) => uploads.push(["mesh", args[0]]),
      uploadTexture: (...args) => uploads.push(["tex", args[0]]),
    },
    loadRenderApi: async () => { renderLoads += 1; return FakeLandscape; },
    loadTerrainApi: async () => { terrainLoads += 1; return { world: makeTerrainWorld }; },
    drawFrame: (_exec, cmd) => frames.push(Array.from(cmd)),
    measureCanvas: () => [640, 400],
    getHash: () => hash,
    replaceHash: (h) => { hash = h; hashes.push(h); },
    requestFrame: (fn) => { rafQueue.push(fn); return rafQueue.length; },
    cancelFrame: (id) => cancelled.push(id),
    yieldFn: async () => {},
  });

  return {
    ctrl,
    doc,
    uploads,
    frames,
    hashes,
    baseCalls,
    terrainCalls,
    rafQueue,
    cancelled,
    setHash: (h) => { hash = h; },
    counts: () => ({ renderLoads, terrainLoads }),
  };
}

describe("presetGridSize", () => {
  // Uses a 96 grid for fast storm virtual pipes and 128 for geological presets.
  it("returns 96 for storm and 128 for geological presets", () => {
    assert.equal(presetGridSize("storm"), 96);
    assert.equal(presetGridSize("plateau"), 128);
    assert.equal(presetGridSize("mesa"), 128);
  });
});

describe("yieldTask", () => {
  // Resolves asynchronously on the next macrotask turn without throwing.
  it("resolves on a macrotask turn", async () => {
    const res = await yieldTask();
    assert.equal(res, undefined);
  });
});

describe("initialTerrainViewMode", () => {
  // Defaults erosion views to fly unless the URL hash explicitly sets view.
  it("defaults to fly unless view is present in the hash", () => {
    assert.equal(initialTerrainViewMode("#world=plateau", "walk"), "fly");
    assert.equal(initialTerrainViewMode("#world=plateau&view=walk", "walk"), "walk");
  });
});

describe("advanceInitialErosion", () => {
  // Splits large initial geological years and storm seconds into responsive chunks.
  it("advances initial geological years and storm seconds in bounded chunks", async () => {
    const geoSteps = [];
    let yields = 0;
    await advanceInitialErosion(
      { stepYears: (y) => geoSteps.push(y), stepStorm: () => {} },
      { preset: "plateau", years: 500_000, storm: 0 },
      async () => { yields += 1; },
    );
    assert.deepEqual(geoSteps, [200_000, 200_000, 100_000]);
    assert.equal(yields, 2);

    const stormSteps = [];
    await advanceInitialErosion(
      { stepYears: () => {}, stepStorm: (s) => stormSteps.push(s) },
      { preset: "storm", years: 0, storm: 50 },
      async () => {},
    );
    assert.deepEqual(stormSteps, [24, 24, 2]);
  });
});

describe("createLandscapeController", () => {
  // Loads only the base render bridge on default hills startup and draws once.
  it("initializes base hills without loading the terrain WASM bridge", async () => {
    const env = makeStubs("");
    await env.ctrl.initialize();
    assert.deepEqual(env.counts(), { renderLoads: 1, terrainLoads: 0 });
    assert.equal(env.frames.length, 1);
    assert.equal(env.frames[0][0], 1);
  });

  // Loads only the terrain bridge for erosion hash URLs and advances initial years.
  it("initializes erosion preset lazily and steps requested years", async () => {
    const env = makeStubs("#world=plateau&years=300000");
    await env.ctrl.initialize();
    assert.deepEqual(env.counts(), { renderLoads: 0, terrainLoads: 1 });
    assert.equal(env.ctrl.state.hour, 10);
    assert.equal(env.ctrl.state.view, "fly");
    assert.equal(env.frames[0][0], 2);
    assert.deepEqual(
      env.terrainCalls.filter((c) => c[0] === "stepYears"),
      [["stepYears", 200_000], ["stepYears", 100_000]],
    );
  });

  // Switches between erosion presets and base hills, runs play-pause RAF loop and resets.
  it("handles preset switches, erosion steps, play-pause loop, camera and reset", async () => {
    const env = makeStubs("");
    await env.ctrl.initialize();

    await env.ctrl.selectErosionPreset("storm");
    assert.equal(env.ctrl.erosion.preset, "storm");

    await env.ctrl.stepErosion(20);
    assert.equal(env.ctrl.erosion.storm, 20);

    await env.ctrl.toggleErode();
    assert.equal(env.ctrl.eroding, true);
    assert.equal(env.rafQueue.length, 1);
    env.rafQueue[0]();
    assert.equal(env.ctrl.erosion.storm, 23);

    await env.ctrl.toggleErode();
    assert.equal(env.ctrl.eroding, false);
    assert.equal(env.cancelled.length, 1);

    env.ctrl.look(0.1, -0.05);
    env.ctrl.walk({ forward: 1, strafe: 0, turn: 1 }, 0.05);
    assert.equal(env.terrainCalls.some((c) => c[0] === "move"), true);

    env.ctrl.resetView();
    assert.equal(env.ctrl.erosion.storm, 0);

    await env.ctrl.updateBaseState({ world: "empty" });
    assert.equal(env.ctrl.erosion.preset, null);
    assert.equal(env.terrainCalls.some((c) => c[0] === "free"), true);

    env.setHash("#world=mesa&years=200000");
    await env.ctrl.handleHashChange();
    assert.equal(env.ctrl.erosion.preset, "mesa");
  });

  // Forwards rain wetness patches to the base view and triggers atlas upgrade only on demand.
  it("applies rain state and runs scanned atlas upgrade after startup", async () => {
    let upgradeCalls = 0;
    const env = makeStubs("#view=wet-valley&rain=0.95");
    await env.ctrl.initialize();
    await env.ctrl.updateBaseState({ rain: 0.85 });
    assert.equal(
      env.baseCalls.some((c) => c[0] === "setRain" && Math.abs(c[1] - 0.85) < 1e-6),
      true,
    );

    const streamCtrl = createLandscapeController({
      doc: env.doc,
      canvas: { width: 0, height: 0 },
      unsupported: {},
      exec: { uploadMesh: () => {}, uploadTexture: () => {} },
      loadRenderApi: async () => class {
        meshes() { return []; }
        textures() { return []; }
        setSky() {}
        setRain() {}
        setView() {}
        setWorld() {}
        setDebugRings() {}
        frame(w, h) { return new Uint32Array([1, w, h]); }
        readouts() {
          return {
            eye: { x: 0, y: 20, z: 0 }, groundY: 18, hour: 12, sunElevationDeg: 45,
            turbidity: 2, transmittance4km: [0.9, 0.85, 0.78], transmittance10kmG: 0.72,
            clipmapRings: 7, clipmapVertices: 1000, lod0Count: 0, lodCoarseCount: 0, impostorCount: 0,
          };
        }
      },
      loadTerrainApi: async () => ({ world: () => null }),
      drawFrame: async () => {},
      measureCanvas: () => [640, 400],
      getHash: () => "",
      replaceHash: () => {},
      requestFrame: () => 1,
      cancelFrame: () => {},
      yieldFn: async () => {},
      streamAtlas: async (_exec, opts) => {
        upgradeCalls += 1;
        opts.onUpgrade?.();
      },
    });
    await streamCtrl.initialize();
    assert.equal(upgradeCalls, 0);
    streamCtrl.startAtlasUpgrade();
    assert.equal(upgradeCalls, 1);
    streamCtrl.startAtlasUpgrade();
    assert.equal(upgradeCalls, 1);
  });
});
