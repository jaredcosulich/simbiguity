import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  buildMoistureControlHandlers,
  buildMoisturePointerHandlers,
  createMoistureController,
  encodeMoistureFrame,
  presentMoistureFrame,
  resizeMoistureCanvas,
  stepMoistureFrame,
  uploadMoistureAssets,
  uploadMoistureTextures,
} from "./controller.js";

function makeFakeSim(overrides = {}) {
  const readouts = {
    scene: "cloth",
    material: "cotton",
    time_s: 0,
    temp_c: 21,
    rh_pct: 50,
    porosity_pct: 40,
    sorptivity_mm_sqrt_s: 0.25,
    es_kpa: 2.487,
    vpd_kpa: 1.244,
    absorbed_ul: 1.5,
    surface_ul: 0.25,
    ring_ratio: 1.2,
    grain_aspect: 1.0,
    mean_sat_pct: 45,
    cold_sat_pct: 80,
    ...overrides,
  };
  const calls = [];
  return {
    calls,
    meshes: () => [{ id: 0, vertices: new Float32Array([1]), indices: new Uint32Array([0]), surface: null }],
    textures: () => [
      { id: 0, width: 2, height: 2, pixels: new Uint8Array(16), srgb: true },
      { id: 1, width: 2, height: 2, pixels: new Uint8Array(16), srgb: false },
    ],
    frame(w, h) {
      calls.push(["frame", w, h]);
      return new Uint32Array([w, h]);
    },
    readouts: () => readouts,
    advance(dt) {
      calls.push(["advance", dt]);
    },
    drip(u, v, code) {
      calls.push(["drip", u, v, code]);
    },
    dripScreen(px, py, w, h, code) {
      calls.push(["dripScreen", px, py, w, h, code]);
      return px >= 0;
    },
    setAir(t, rh) {
      calls.push(["setAir", t, rh]);
    },
    orbit(dy, dp) {
      calls.push(["orbit", dy, dp]);
    },
    zoom(f) {
      calls.push(["zoom", f]);
    },
    free() {
      calls.push(["free"]);
    },
  };
}

function makeFakeDoc() {
  const byId = new Map();
  return {
    body: { dataset: {} },
    getElementById(id) {
      if (!byId.has(id)) {
        byId.set(id, { id, textContent: "", value: "", hidden: false, disabled: false, classList: { toggle() {} }, dataset: {} });
      }
      return byId.get(id);
    },
    querySelectorAll() {
      return [];
    },
  };
}

describe("moisture controller extracted helpers", () => {
  // Verifies uploadMoistureTextures and uploadMoistureAssets forward every mesh and texture to the executor.
  it("uploads moisture meshes and textures to the executor", () => {
    const sim = makeFakeSim();
    const meshes = [];
    const textures = [];
    const exec = {
      uploadMesh: (id, v, i, s) => meshes.push([id, v.length, i.length, s]),
      uploadTexture: (id, w, h, p, srgb) => textures.push([id, w, h, p.length, srgb]),
    };

    assert.equal(uploadMoistureTextures(sim, exec), 2);
    assert.equal(textures.length, 2);

    const counts = uploadMoistureAssets(sim, exec);
    assert.deepEqual(counts, { meshCount: 1, textureCount: 2 });
    assert.equal(meshes.length, 1);
    assert.equal(textures.length, 4);
  });

  // Verifies resizeMoistureCanvas, encodeMoistureFrame, and presentMoistureFrame update canvas dimensions, timing, and executor calls.
  it("resizes canvas encodes frames with timing and presents readouts", () => {
    const canvas = { clientWidth: 400, clientHeight: 300, width: 0, height: 0 };
    assert.deepEqual(resizeMoistureCanvas(canvas, 2), [800, 600]);
    assert.equal(canvas.width, 800);
    assert.equal(canvas.height, 600);
    // Calling again at same size is a clean no-op.
    assert.deepEqual(resizeMoistureCanvas(canvas, 2), [800, 600]);

    const sim = makeFakeSim();
    const timing = {};
    const cmds = encodeMoistureFrame(sim, canvas, 1, timing);
    assert.deepEqual([...cmds], [400, 300]);
    assert.equal(typeof timing.encodeMs, "number");
    assert.ok(timing.encodeMs >= 0);

    const executed = [];
    const doc = makeFakeDoc();
    presentMoistureFrame({ execute: (c) => executed.push(c) }, doc, sim, "cloth", cmds);
    assert.equal(executed.length, 1);
    assert.equal(executed[0], cmds);
  });

  // Verifies stepMoistureFrame handles null sim, paused clean/dirty frames, and live simulation advances.
  it("steps paused dirty and live moisture animation frames accurately", () => {
    const sim = makeFakeSim();
    let uploads = 0;
    let draws = 0;
    const uploadTextures = () => { uploads += 1; };
    const draw = () => { draws += 1; };

    assert.deepEqual(
      stepMoistureFrame({ sim: null, paused: false, dirty: true, dt: 0.016, speed: 30, scale: 1, uploadTextures, draw }),
      { drew: false, dirty: true },
    );
    assert.deepEqual(
      stepMoistureFrame({ sim, paused: true, dirty: false, dt: 0.016, speed: 30, scale: 1, uploadTextures, draw }),
      { drew: false, dirty: false },
    );
    assert.deepEqual(
      stepMoistureFrame({ sim, paused: true, dirty: true, dt: 0.016, speed: 30, scale: 1, uploadTextures, draw }),
      { drew: true, dirty: false },
    );
    assert.equal(draws, 1);
    assert.equal(uploads, 0);

    const timing = {};
    assert.deepEqual(
      stepMoistureFrame({ sim, paused: false, dirty: false, dt: 0.05, speed: 10, scale: 1, timing, uploadTextures, draw }),
      { drew: true, dirty: false },
    );
    assert.equal(uploads, 1);
    assert.equal(draws, 2);
    assert.equal(typeof timing.stepMs, "number");
    assert.deepEqual(sim.calls.at(-1), ["advance", 0.5]);

    assert.deepEqual(
      stepMoistureFrame({ sim, paused: false, dirty: false, dt: 0, speed: 10, scale: 1, uploadTextures, draw }),
      { drew: false, dirty: false },
    );
  });

  // Verifies buildMoistureControlHandlers and buildMoisturePointerHandlers route every UI and pointer callback to ctx.
  it("builds control and pointer handlers delegating to controller context", () => {
    const events = [];
    const ctx = {
      go: (patch) => events.push(["go", patch]),
      setLiquid: (l) => events.push(["liquid", l]),
      dripCentre: () => events.push(["dripCentre"]),
      setSpeed: (s) => events.push(["speed", s]),
      togglePause: () => events.push(["togglePause"]),
      setAir: (t, rh) => events.push(["air", t, rh]),
      orbit: (dy, dp) => events.push(["orbit", dy, dp]),
      zoom: (f) => events.push(["zoom", f]),
      dripAt: (x, y) => events.push(["dripAt", x, y]),
    };

    const c = buildMoistureControlHandlers(ctx);
    c.onScene("paper");
    c.onLiquid("coffee");
    c.onDripCentre();
    c.onSpeed(60);
    c.onTogglePause();
    c.onRestart();
    c.onAir(25, 40);

    const p = buildMoisturePointerHandlers(ctx);
    p.onOrbit(0.1, -0.2);
    p.onZoom(1.1);
    p.onDripAt(12, 34);

    assert.deepEqual(events, [
      ["go", { scene: "paper", liquid: "ink", speed: 10, t: 0, still: false }],
      ["liquid", "coffee"],
      ["dripCentre"],
      ["speed", 60],
      ["togglePause"],
      ["go", { t: 0, still: false }],
      ["air", 25, 40],
      ["orbit", 0.1, -0.2],
      ["zoom", 1.1],
      ["dripAt", 12, 34],
    ]);
  });

  // Verifies createMoistureController manages bootInitial, applyHash, markDirty, stepFrame, and dispose cleanly.
  it("orchestrates scene boot hash changes frame stepping and disposal", async () => {
    const createdSims = [];
    const moisture = {
      LIQUIDS: { water: 0, tea: 1, coffee: 2, ink: 3 },
      scene(slug) {
        const s = makeFakeSim({ scene: slug, temp_c: 22, rh_pct: 45, time_s: 0 });
        createdSims.push([slug, s]);
        return s;
      },
    };
    const exec = {
      uploadMesh() {},
      uploadTexture() {},
      execute() {},
    };
    const canvas = { clientWidth: 320, clientHeight: 200, width: 0, height: 0 };
    const doc = makeFakeDoc();
    const win = {
      devicePixelRatio: 1,
      location: { hash: "#scene=glass&still=1", pathname: "/demos/moisture/", search: "" },
      history: { replaceState() {} },
    };

    const controller = createMoistureController({
      moisture,
      exec,
      canvas,
      pacer: { scale: 1 },
      doc,
      win,
      bindDom: false,
    });

    await controller.bootInitial();
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(controller.getState().scene, "glass");
    assert.equal(controller.getState().paused, true);
    assert.equal(controller.stepFrame(0.016, 1, {}), false);

    controller.markDirty();
    assert.equal(controller.stepFrame(0.016, 1, {}), true);

    controller.applyHash("#scene=plaster");
    assert.equal(controller.getState().scene, "plaster");
    assert.equal(createdSims.length, 2);
    assert.ok(createdSims[0][1].calls.some((c) => c[0] === "free"));

    controller.dispose();
    assert.equal(controller.getSim(), null);
  });
});
