import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  FLAGSHIP_MODEL_IDS,
  createCanvasResizer,
  createDrawQueue,
  createFlagshipRebuilder,
  installFlagshipModels,
  wireFlagshipInteractions,
  yieldTask,
} from "./session.js";

function makeEl(dataset = {}) {
  const listeners = new Map();
  return {
    dataset,
    attrs: {},
    textContent: "",
    clientWidth: 640,
    clientHeight: 360,
    width: 0,
    height: 0,
    setAttribute(k, v) {
      this.attrs[k] = v;
    },
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
    },
    emit(type, ev = {}) {
      for (const fn of listeners.get(type) ?? []) fn(ev);
    },
    setPointerCapture() {},
  };
}

function makeFakeDoc() {
  const els = new Map();
  return {
    els,
    getElementById(id) {
      if (!els.has(id)) els.set(id, makeEl());
      return els.get(id);
    },
    querySelectorAll: () => [],
  };
}

function makeFakeRaf() {
  let nextId = 1;
  const pending = new Map();
  return {
    pending,
    raf(fn) {
      const id = nextId++;
      pending.set(id, fn);
      return id;
    },
    cancelRaf(id) {
      pending.delete(id);
    },
    tick(ts = 16.6) {
      const entries = [...pending.entries()];
      pending.clear();
      for (const [, fn] of entries) fn(ts);
    },
  };
}

function makeFakeReadouts(overrides = {}) {
  return {
    preset: "noon",
    mode: "room",
    propCount: 22,
    triangleCount: 36314,
    ev100: 8.0,
    adaptationLuminance: 6.4,
    renderScale: 0.67,
    seed: 101,
    ...overrides,
  };
}

describe("flagship-room session helpers", () => {
  // Installs scanned models only in room mode, exposes yieldTask, and caps backing DPR on software rasterisers.
  it("installs scanned models only in room mode and resizes canvas with dpr cap", async () => {
    let loaded = [];
    const view = { loadModel: (id, bytes) => { loaded = loaded.concat([[id, bytes.byteLength]]); } };
    const models = [[FLAGSHIP_MODEL_IDS[0], new Uint8Array([1, 2, 3])]];

    installFlagshipModels(view, { mode: "studio" }, models);
    assert.deepEqual(loaded, []);
    installFlagshipModels(view, { mode: "room" }, models);
    assert.deepEqual(loaded, [["ceramic_vase", 3]]);

    await yieldTask();

    const canvas = { clientWidth: 400, clientHeight: 250, width: 0, height: 0 };
    const swExec = {
      backend: "webgpu",
      adapterInfo: { isFallbackAdapter: true, vendor: "swiftshader" },
    };
    const resize = createCanvasResizer(canvas, swExec, () => 2);
    assert.deepEqual(resize(), [400, 250]);
    assert.deepEqual([canvas.width, canvas.height], [400, 250]);
  });

  // Coalesces multiple requestRedraw and scheduleDraw calls into one paced draw per animation frame.
  it("coalesces requestRedraw and scheduleDraw into one paced frame per animation frame", async () => {
    const fakeRaf = makeFakeRaf();
    const doc = makeFakeDoc();
    const canvas = { clientWidth: 640, clientHeight: 360, width: 0, height: 0 };
    const overlay = { hidden: false, querySelector: () => ({ textContent: "" }) };
    let events = [];
    const exec = {
      execute: (cmds) => { events = events.concat([["sync", cmds.length]]); },
      executePaced: async (cmds) => {
        events = events.concat([["paced", cmds.length]]);
      },
    };
    const view = {
      frame: (w, h) => Uint32Array.of(w, h),
      readouts: () => makeFakeReadouts(),
    };
    let frameMs = [];
    const queue = createDrawQueue(
      canvas,
      exec,
      overlay,
      () => view,
      (ms) => { frameMs = frameMs.concat([ms]); },
      async () => { events = events.concat([["before-queue"]]); },
      { doc, getDevicePixelRatio: () => 1, now: () => 10, raf: fakeRaf.raf, cancelRaf: fakeRaf.cancelRaf },
    );

    const refit = () => { events = events.concat([["refit"]]); };
    for (let i = 0; i < 12; i += 1) {
      queue.requestRedraw(refit);
      queue.scheduleDraw(refit);
    }
    assert.deepEqual(events, []);
    fakeRaf.tick(16.6);
    await new Promise((r) => setTimeout(r, 0));
    assert.deepEqual(events, [["refit"], ["before-queue"], ["paced", 2]]);
    assert.equal(frameMs.length, 1);

    await queue.draw();
    assert.equal(frameMs.length, 2);
    queue.drawSync();
    assert.equal(events[events.length - 1][0], "sync");
  });

  // Wires pointer look, walk keys, hashchange, and ResizeObserver through requestRedraw without calling drawSync.
  it("wires pointer look walk keys hashchange and resize observer through requestRedraw", () => {
    const doc = makeFakeDoc();
    const win = makeEl();
    win.devicePixelRatio = 1;
    win.location = { hash: "#preset=golden", search: "" };
    const canvas = makeEl();
    canvas.width = 640;
    canvas.height = 360;
    const keys = new Set();
    let state = { preset: "noon", mode: "room", seed: 101, baked: false, lampOnly: false, lamp: 1, carry: 0 };
    let looks = [];
    const view = { look: (dy, dp) => { looks = looks.concat([[dy, dp]]); } };
    let photoStops = 0;
    let loopStarts = 0;
    let redraws = 0;
    let rebuilds = [];
    let surfaceChanges = [];
    let userInputs = 0;
    let observerCallback = null;
    class FakeResizeObserver {
      constructor(cb) {
        observerCallback = cb;
      }
      observe() {}
    }

    wireFlagshipInteractions({
      doc,
      win,
      canvas,
      keys,
      getState: () => state,
      setState: (next) => {
        state = next;
      },
      getView: () => view,
      exec: { backend: "webgl2" },
      loop: { isBreezeActive: () => false, startLoop: () => { loopStarts += 1; }, toggleBreeze: () => true },
      photo: { stop: () => { photoStops += 1; }, toggle: () => {} },
      rebuild: async (patch) => { rebuilds = rebuilds.concat([patch]); },
      onUserInput: () => { userInputs += 1; },
      onSetTextures: () => {},
      onSurfaceHashChange: (opts, applyNow) => { surfaceChanges = surfaceChanges.concat([[opts, applyNow]]); },
      syncBaked: async () => {},
      draw: async () => {},
      requestRedraw: () => { redraws += 1; },
      replaceHash: () => {},
      ResizeObserverImpl: FakeResizeObserver,
    });

    canvas.emit("pointerdown", { clientX: 10, clientY: 20, pointerId: 1 });
    canvas.emit("pointermove", { clientX: 30, clientY: 15 });
    canvas.emit("pointerup");
    assert.equal(photoStops, 1);
    assert.equal(looks.length, 1);
    assert.equal(redraws, 1);

    win.emit("keydown", { code: "KeyW" });
    assert.equal(loopStarts, 1);

    observerCallback();
    assert.equal(redraws, 1);
    canvas.clientWidth = 800;
    observerCallback();
    assert.equal(redraws, 2);

    win.emit("hashchange");
    assert.equal(rebuilds.length, 1);
    assert.equal(rebuilds[0].preset, "golden");
    assert.equal(surfaceChanges[0][1], false);
    assert.equal(userInputs, 4);
  });

  // Reuses the existing view on preset-only switches and frees/recreates the view when mode or seed changes.
  it("rebuilds full scene on mode change and reuses view on preset-only switch", async () => {
    const doc = makeFakeDoc();
    let state = { preset: "noon", mode: "room", seed: 101, baked: true, lampOnly: false, lamp: 1, carry: 0 };
    const ops = [];
    class FakeFlagship {
      constructor(s) {
        this.state = s;
        ops.push(["new", s.mode, s.preset]);
      }
      loadModel(id) { ops.push(["loadModel", id]); }
      setSurfaceDetail(en) { ops.push(["detail", en]); }
      setPreset(p) { ops.push(["setPreset", p]); }
      free() { ops.push(["free"]); }
      meshes() { return []; }
      textures() { return []; }
    }
    let view = new FakeFlagship(state);
    const rebuild = createFlagshipRebuilder({
      doc,
      exec: { backend: "webgl2" },
      Flagship: FakeFlagship,
      scannedModels: [["ceramic_vase", new Uint8Array([1])]],
      getState: () => state,
      setState: (s) => { state = s; },
      getView: () => view,
      setView: (v) => { view = v; },
      surfaces: {
        cancel: () => ops.push(["surfaces.cancel"]),
        start: () => ops.push(["surfaces.start"]),
        isDetailEnabled: () => true,
        getOptions: () => ({ textures: "scanned" }),
      },
      photo: { stop: () => ops.push(["photo.stop"]) },
      loop: { setAdapting: (v) => ops.push(["adapt", v]) },
      syncBaked: async () => ops.push(["syncBaked"]),
      draw: async () => ops.push(["draw"]),
      replaceHash: () => {},
    });

    await rebuild({ preset: "golden" });
    assert.ok(ops.some(([k, v]) => k === "setPreset" && v === "golden"));
    assert.ok(!ops.some(([k]) => k === "free"));

    ops.length = 0;
    await rebuild({ mode: "studio" });
    assert.ok(ops.some(([k]) => k === "free"));
    assert.ok(ops.some(([k, m]) => k === "new" && m === "studio"));
    assert.ok(ops.some(([k]) => k === "surfaces.start"));
  });

  // Verifies frame-paced default flagship draws emit identical canvas dimensions and draw commands to drawSync with zero drift.
  it("flagship_realism_flip_unchanged", async () => {
    const fakeRaf = makeFakeRaf();
    const doc = makeFakeDoc();
    const canvas = { clientWidth: 960, clientHeight: 540, width: 0, height: 0 };
    const overlay = { hidden: false, querySelector: () => ({ textContent: "" }) };
    const syncFrames = [];
    const pacedFrames = [];
    const exec = {
      execute: (cmds) => syncFrames.push(Array.from(cmds)),
      executePaced: async (cmds) => { pacedFrames.push(Array.from(cmds)); },
    };
    const defaultView = {
      frame: (w, h) => Uint32Array.of(0x53424443, 1, w, h, Math.round(0.67 * 1000)),
      readouts: () => makeFakeReadouts({ preset: "noon", mode: "room", renderScale: 0.67 }),
    };

    const queue = createDrawQueue(
      canvas,
      exec,
      overlay,
      () => defaultView,
      () => {},
      null,
      { doc, getDevicePixelRatio: () => 1, now: () => 0, raf: fakeRaf.raf, cancelRaf: fakeRaf.cancelRaf },
    );

    queue.drawSync();
    const syncSize = [canvas.width, canvas.height];

    queue.requestRedraw();
    fakeRaf.tick(16.6);
    await new Promise((r) => setTimeout(r, 0));
    const pacedSize = [canvas.width, canvas.height];

    assert.deepEqual(pacedSize, syncSize);
    assert.equal(syncFrames.length, 1);
    assert.equal(pacedFrames.length, 1);
    const maxDiff = syncFrames[0].reduce((m, v, i) => Math.max(m, Math.abs(v - pacedFrames[0][i])), 0);
    assert.ok(maxDiff <= 0.01, `expected <= 0.01 command drift, got ${maxDiff}`);
  });

  // Verifies drawQueue wires Rust caustic HUD status and rebuild telemetry into #r-caustics and body dataset.
  it("reports caustic HUD status and rebuild timing on live flagship draws", () => {
    const fakeRaf = makeFakeRaf();
    const doc = makeFakeDoc();
    doc.body = { dataset: {} };
    const canvas = { clientWidth: 640, clientHeight: 360, width: 0, height: 0 };
    const overlay = { hidden: false, querySelector: () => ({ textContent: "" }) };
    const exec = {
      backend: "webgpu",
      execute: () => {},
      causticStats: () => ({
        active: true,
        resolution: 512,
        rebuildCount: 1,
        lastRebuildGpuMs: 1.8,
      }),
    };
    const view = {
      frame: () => Uint32Array.of(0x53424443, 1),
      readouts: () => makeFakeReadouts({
        preset: "noon",
        mode: "room",
        causticsStatus: "Caustics: live · WebGPU 512²",
      }),
    };

    const queue = createDrawQueue(
      canvas,
      exec,
      overlay,
      () => view,
      () => {},
      null,
      { doc, getDevicePixelRatio: () => 1, now: () => 0, raf: fakeRaf.raf, cancelRaf: fakeRaf.cancelRaf },
    );

    queue.drawSync();
    assert.match(doc.getElementById("r-caustics").textContent, /Caustics: live · WebGPU 512²/);
    assert.equal(doc.body.dataset.causticRebuilds, "1");
    assert.equal(doc.body.dataset.causticRebuildMs, "1.80");
  });
});
