import assert from "node:assert/strict";
import { beforeEach, describe, it } from "node:test";

import {
  computeCanvasDims,
  createRiversController,
  syncSceneAssets,
  uploadSceneTextures,
} from "./controller.js";

function fakeElement(extra = {}) {
  const attrs = {};
  const listeners = {};
  return {
    textContent: "",
    value: "",
    hidden: false,
    disabled: false,
    dataset: {},
    attrs,
    listeners,
    setAttribute(k, v) {
      attrs[k] = v;
    },
    addEventListener(type, fn) {
      (listeners[type] ??= []).push(fn);
    },
    fire(type, event = {}) {
      for (const fn of listeners[type] ?? []) fn(event);
    },
    ...extra,
  };
}

function fakeDocument() {
  const ids = {};
  const tabs = ["valley", "dam-break", "weir", "basin"].map((scene) =>
    fakeElement({ dataset: { scene } }),
  );
  const only = [
    fakeElement({ dataset: { only: "dam-break" } }),
    fakeElement({ dataset: { only: "weir valley" } }),
  ];
  return {
    body: { dataset: {} },
    ids,
    tabs,
    only,
    getElementById(id) {
      return (ids[id] ??= fakeElement());
    },
    querySelectorAll(selector) {
      if (selector === ".tabs button") return tabs;
      if (selector === "[data-only]") return only;
      return [];
    },
  };
}

function makeFakeApi() {
  const calls = [];
  let version = 1;
  const snap = {
    width: 4,
    height: 3,
    cellSize: 2.0,
    bed: new Float64Array(12).fill(1.0),
    depth: new Float64Array(12).fill(0.5),
    froude: new Float64Array(12).fill(0.4),
    readouts: {
      time: 1.0,
      maxDepth: 0.5,
      maxSpeed: 1.2,
      maxFroude: 0.4,
      waterVolume: 20,
      wetFraction: 0.5,
      outletDischarge: 2.0,
      manningN: 0.03,
      rainMmHr: 0,
      structureValue: 0,
    },
  };
  return {
    calls,
    createScene(opts) {
      calls.push(["createScene", opts.scene]);
      version += 1;
      return snap;
    },
    step(n, dt) {
      calls.push(["step", n, dt]);
      version += 1;
      return snap;
    },
    breachDam() {
      calls.push(["breachDam"]);
      version += 1;
      return snap;
    },
    setRain(r) {
      calls.push(["setRain", r]);
      version += 1;
      return snap;
    },
    setWeir(h) {
      calls.push(["setWeir", h]);
      version += 1;
      return snap;
    },
    setManning(n) {
      calls.push(["setManning", n]);
      version += 1;
      return snap;
    },
    setOverlay(ov) {
      calls.push(["setOverlay", ov]);
      version += 1;
    },
    clickTerrain(px, py, w, h) {
      calls.push(["clickTerrain", px, py, w, h]);
      version += 1;
      return snap;
    },
    meshVersion: () => version,
    meshes: () => [
      { id: 0, vertices: new Float32Array(6), indices: new Uint32Array(3), surface: new Float32Array(6) },
      { id: 1, vertices: new Float32Array(6), indices: new Uint32Array(3), surface: new Float32Array(6) },
    ],
    textures: () => [
      { id: 0, width: 2, height: 2, srgb: true, pixels: new Uint8Array(16) },
      { id: 1, width: 2, height: 2, srgb: false, pixels: new Uint8Array(16) },
    ],
    renderFrame(w, h) {
      calls.push(["renderFrame", w, h]);
      return new Uint32Array([1, 2, 3]);
    },
  };
}

let doc;
beforeEach(() => {
  doc = fakeDocument();
  globalThis.document = doc;
});

describe("computeCanvasDims", () => {
  // computeCanvasDims respects DPR up to 2 and enforces minimum 320x240 backing size
  it("clamps DPR to 2 and enforces minimum dimensions", () => {
    assert.deepEqual(computeCanvasDims({ clientWidth: 640, clientHeight: 480 }, 1.5), [960, 720]);
    assert.deepEqual(computeCanvasDims({ clientWidth: 640, clientHeight: 480 }, 3.0), [1280, 960]);
    assert.deepEqual(computeCanvasDims({ clientWidth: 100, clientHeight: 80 }, 1.0), [320, 240]);
  });
});

describe("uploadSceneTextures and syncSceneAssets", () => {
  // uploadSceneTextures forwards every texture from the API to the WebGL2 executor
  it("uploads every texture to the executor", () => {
    const uploaded = [];
    const exec = { uploadTexture: (id, width, height, pixels, srgb) => uploaded.push({ id, width, height, pixels, srgb }) };
    const api = makeFakeApi();
    const expected = api.textures();
    uploadSceneTextures(api, exec);
    assert.deepEqual(
      uploaded.map((u) => [u.id, u.width, u.height, u.srgb]),
      expected.map((t) => [t.id, t.width, t.height, t.srgb]),
    );
  });

  // syncSceneAssets uploads meshes and textures only when meshVersion advances
  it("uploads meshes and textures only when version changes", () => {
    let meshUploads = 0;
    let texUploads = 0;
    const exec = {
      uploadMesh: () => { meshUploads += 1; },
      uploadTexture: () => { texUploads += 1; },
    };
    const api = makeFakeApi();
    const v1 = syncSceneAssets(api, exec, -1);
    assert.equal(v1, 1);
    assert.equal(meshUploads, 2);
    assert.equal(texUploads, 2);

    const v2 = syncSceneAssets(api, exec, v1);
    assert.equal(v2, 1);
    assert.equal(meshUploads, 2);
    assert.equal(texUploads, 2);
  });

  // syncSceneAssets uploads only water mesh on flowing ticks, nothing on still ticks, and dynamic textures only on overlay toggles
  it("uploads water mesh terrain and textures independently with split versions", () => {
    let water = 1;
    let terrain = 1;
    let texture = 1;
    const allMeshes = [0, 1, 2, 3].map((id) => ({
      id,
      vertices: new Float32Array(6),
      indices: new Uint32Array(3),
      surface: new Float32Array(6),
    }));
    const allTextures = [0, 1, 2, 3, 4, 5, 6].map((id) => ({
      id,
      width: 2,
      height: 2,
      srgb: id % 2 === 0,
      pixels: new Uint8Array(16),
    }));
    const api = {
      waterMeshVersion: () => water,
      terrainVersion: () => terrain,
      textureVersion: () => texture,
      waterMeshId: () => 3,
      mesh: (id) => allMeshes[id],
      meshes: () => allMeshes,
      textures: () => allTextures,
    };
    const makeExec = () => {
      const meshes = [];
      const textures = [];
      return {
        uploadMesh: (id) => meshes.push(id),
        uploadTexture: (id) => textures.push(id),
        take() {
          return { meshes: meshes.splice(0), textures: textures.splice(0) };
        },
      };
    };
    const exec = makeExec();

    // Initial sync uploads all terrain meshes, water mesh, static atlas, and dynamic textures.
    let synced = syncSceneAssets(api, exec, -1);
    let batch = exec.take();
    assert.deepEqual(synced, { water: 1, terrain: 1, texture: 1 });
    assert.deepEqual(batch.meshes, [0, 1, 2, 3]);
    assert.deepEqual(batch.textures, [0, 1, 2, 3, 4, 5, 6]);

    // Still scene tick: no versions changed -> zero uploads.
    synced = syncSceneAssets(api, exec, synced);
    batch = exec.take();
    assert.deepEqual(batch.meshes, []);
    assert.deepEqual(batch.textures, []);

    // Flowing tick with unchanged bed and stable textures: uploads ONLY water mesh id 3.
    water = 2;
    synced = syncSceneAssets(api, exec, synced);
    batch = exec.take();
    assert.deepEqual(synced, { water: 2, terrain: 1, texture: 1 });
    assert.deepEqual(batch.meshes, [3]);
    assert.deepEqual(batch.textures, []);

    // Flowing tick where dynamic textures changed: uploads water mesh + dynamic textures 3..6 only (no terrain, no static atlas 0..2).
    water = 3;
    texture = 3;
    synced = syncSceneAssets(api, exec, synced);
    batch = exec.take();
    assert.deepEqual(batch.meshes, [3]);
    assert.deepEqual(batch.textures, [3, 4, 5, 6]);

    // Overlay toggle on still scene: uploads ONLY dynamic textures 3..6, zero meshes.
    texture = 4;
    synced = syncSceneAssets(api, exec, synced);
    batch = exec.take();
    assert.deepEqual(batch.meshes, []);
    assert.deepEqual(batch.textures, [3, 4, 5, 6]);

    // Dam breach / weir height change: uploads terrain meshes + static atlas (and water if bumped).
    terrain = 5;
    water = 5;
    synced = syncSceneAssets(api, exec, synced);
    batch = exec.take();
    assert.deepEqual(batch.meshes, [0, 1, 2, 3]);
    assert.deepEqual(batch.textures, [0, 1, 2]);
  });
});

describe("createRiversController", () => {
  // createRiversController builds scenes, syncs GPU assets, handles clicks, and disposes cleanly
  it("builds scenes renders frames handles terrain clicks and disposes timers", () => {
    const api = makeFakeApi();
    const executed = [];
    const exec = {
      uploadMesh() {},
      uploadTexture() {},
      execute(words, w, h) {
        executed.push([words.length, w, h]);
      },
    };
    let cleared = 0;
    let scheduledFn = null;
    const win = {
      devicePixelRatio: 1,
      location: { hash: "#scene=dam-break" },
      history: { replaceState() {} },
      setTimeout(fn) {
        scheduledFn = fn;
        return 42;
      },
      clearTimeout() {
        cleared += 1;
      },
    };
    const canvas = {
      clientWidth: 640,
      clientHeight: 480,
      width: 640,
      height: 480,
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 640, height: 480 }),
    };

    const ctrl = createRiversController({ canvas, api, exec, doc, win });
    ctrl.build();
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(executed.length, 1);
    assert.equal(typeof scheduledFn, "function");

    const hit = ctrl.handleTerrainClick(320, 240);
    assert.equal(hit, true);
    assert.equal(ctrl.getState().damBreak, true);

    // Run one live animation step and verify it advances and redraws.
    scheduledFn();
    assert.ok(api.calls.some((c) => c[0] === "step"));

    ctrl.dispose();
    assert.ok(cleared > 0);
  });

  // createRiversController uses executePaced asynchronously and clears Loading status before marking ready
  it("paces frames asynchronously when executor provides executePaced", async () => {
    const api = makeFakeApi();
    const paced = [];
    const exec = {
      uploadMesh() {},
      uploadTexture() {},
      async executePaced(words) {
        paced.push(words.length);
        return true;
      },
    };
    let scheduledFn = null;
    const win = {
      devicePixelRatio: 1,
      location: { hash: "#scene=dam-break" },
      history: { replaceState() {} },
      setTimeout(fn) {
        scheduledFn = fn;
        return 7;
      },
      clearTimeout() {},
    };
    const canvas = {
      clientWidth: 640,
      clientHeight: 480,
      width: 640,
      height: 480,
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 640, height: 480 }),
    };

    const ctrl = createRiversController({ canvas, api, exec, doc, win });
    ctrl.build();
    assert.equal(doc.body.dataset.ready, "false");
    assert.equal(doc.getElementById("status").textContent, "Loading…");
    await new Promise((r) => setTimeout(r, 10));
    assert.equal(paced.length, 1);
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(doc.getElementById("status").textContent, "");
    assert.equal(typeof scheduledFn, "function");

    scheduledFn();
    await new Promise((r) => setTimeout(r, 10));
    assert.equal(paced.length, 2);
    ctrl.dispose();
  });
});
