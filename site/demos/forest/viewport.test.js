import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createForestController, createGpuSyncer, warmForestPrograms } from "./viewport.js";

describe("warmForestPrograms", () => {
  // Pre-compiles instanced PBR, instanced depth, impostor, and grass shader programs in order.
  it("precompiles instanced pbr depth impostor and grass programs", async () => {
    const compiled = [];
    const ids = await warmForestPrograms({ getProgram: (id) => compiled.push(id) });
    assert.deepEqual(ids, [22, 29, 23, 24]);
    assert.deepEqual(compiled, ids);
  });
});

describe("createGpuSyncer", () => {
  // Uploads meshes and textures only when version counters change or after reset.
  it("uploads dirty meshes and textures once per version and reuploads after reset", () => {
    const meshesUploaded = [];
    const texUploaded = [];
    const exec = {
      uploadMesh: (id) => meshesUploaded.push(id),
      uploadTexture: (id) => texUploaded.push(id),
    };
    let mv = 1;
    let tv = 1;
    const stand = {
      meshVersion: () => mv,
      meshes: () => [{ id: 0, vertices: new Float32Array(3), indices: new Uint32Array(3), surface: null }],
      textureVersion: () => tv,
      textures: () => [{ id: 0, width: 1, height: 1, pixels: new Uint8Array(4), srgb: false }],
    };

    const syncer = createGpuSyncer(exec);
    syncer.sync(stand);
    syncer.sync(stand);
    assert.equal(meshesUploaded.length, 1);
    assert.equal(texUploaded.length, 1);

    tv = 2;
    syncer.sync(stand);
    assert.equal(meshesUploaded.length, 1);
    assert.equal(texUploaded.length, 2);

    syncer.reset();
    syncer.sync(stand);
    assert.equal(meshesUploaded.length, 2);
    assert.equal(texUploaded.length, 3);
  });
});

describe("createForestController", () => {
  // Rebuilds stand, uploads GPU assets, executes paced frame, and toggles playback cleanly.
  it("rebuilds stand renders frames and toggles playback state", async () => {
    const noop = () => {};
    const ctx2d = {
      save: noop, restore: noop, scale: noop, clearRect: noop, fillRect: noop,
      strokeRect: noop, beginPath: noop, moveTo: noop, lineTo: noop, closePath: noop,
      fill: noop, stroke: noop, arc: noop, fillText: noop, setLineDash: noop,
      fillStyle: "", strokeStyle: "", lineWidth: 1, font: "", textAlign: "", textBaseline: "",
    };
    const makeCanvas = () => ({ width: 0, height: 0, clientWidth: 640, clientHeight: 400, getContext: () => ctx2d });
    const standCanvas = makeCanvas();
    const baCanvas = makeCanvas();
    const yodaCanvas = makeCanvas();
    const yodaCard = { hidden: true };

    let freed = 0;
    let execCount = 0;
    let pacedCount = 0;
    let lastSeason = null;
    const fakeStand = {
      setYear: noop,
      setSunHour: noop,
      setSeason: (d, t) => { lastSeason = [d, t]; },
      setCamera: noop,
      step: noop,
      readouts: () => ({
        year: 300, treeCount: 100, densityHa: 280, totalBa: 40,
        pioneerStemShare: 0.1, tolerantBaShare: 0.8, meanFloorLight: 0.1, meanLai: 4.5,
        maxHeightM: 35, maxDbhCm: 80, meanMassKg: 400, fallenCount: 5, yodaSlope: -1.4, lastFelledId: 0,
      }),
      instances: () => new Float32Array(10),
      history: () => new Float32Array(24),
      meshVersion: () => 1,
      meshes: () => [],
      textureVersion: () => 1,
      textures: () => [],
      frame: () => new Uint32Array([1, 2, 3]),
      free: () => { freed += 1; },
    };
    const plants = { forest: () => fakeStand };
    const exec = {
      uploadMesh: noop,
      uploadTexture: noop,
      execute: () => { execCount += 1; },
      executePaced: async () => { pacedCount += 1; },
    };

    const origDoc = globalThis.document;
    const origWin = globalThis.window;
    const origLoc = globalThis.location;
    const origHist = globalThis.history;
    const origRaf = globalThis.requestAnimationFrame;
    const origCancel = globalThis.cancelAnimationFrame;
    globalThis.document = {
      body: { dataset: {} },
      getElementById: () => null,
      querySelectorAll: () => [],
    };
    globalThis.window = { devicePixelRatio: 1 };
    globalThis.location = { hash: "#preset=succession&year=300" };
    globalThis.history = { replaceState: noop };
    globalThis.requestAnimationFrame = () => 7;
    globalThis.cancelAnimationFrame = noop;

    try {
      const ctrl = createForestController({ plants, exec, standCanvas, baCanvas, yodaCanvas, yodaCard });
      assert.equal(ctrl.isPlaying(), false);
      await ctrl.rebuild();
      assert.equal(pacedCount, 1);
      assert.deepEqual(lastSeason, [185, 22]);
      assert.equal(ctrl.lastReadouts.year, 300);

      ctrl.render();
      assert.equal(execCount, 1);

      // Coalesce bursty texture-upgrade callbacks on main-thread stands through executePaced.
      let releasePaced;
      exec.executePaced = () => new Promise((resolve) => {
        pacedCount += 1;
        releasePaced = resolve;
      });
      ctrl.renderUpgrade();
      ctrl.renderUpgrade();
      ctrl.renderUpgrade();
      assert.equal(pacedCount, 2);
      releasePaced();
      await Promise.resolve();
      assert.equal(pacedCount, 3);
      releasePaced();
      await Promise.resolve();
      exec.executePaced = async () => { pacedCount += 1; };

      ctrl.togglePlay();
      assert.equal(ctrl.isPlaying(), true);
      ctrl.stopPlay();
      assert.equal(ctrl.isPlaying(), false);

      await ctrl.rebuild();
      assert.equal(freed, 1);
    } finally {
      globalThis.document = origDoc;
      globalThis.window = origWin;
      globalThis.location = origLoc;
      globalThis.history = origHist;
      globalThis.requestAnimationFrame = origRaf;
      globalThis.cancelAnimationFrame = origCancel;
    }
  });
});
