import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { breakageApi, encodeBootArgs } from "./breakage.js";
import { buildControlHandlers, initialUiState, main } from "./demo.js";

function makeFakeExports(overrides = {}) {
  const mem = new WebAssembly.Memory({ initial: 1 });
  const errBytes = new TextEncoder().encode("bad breakage handle");
  new Uint8Array(mem.buffer, 64, errBytes.length).set(errBytes);
  return {
    memory: mem,
    physics_last_error_ptr: () => 64,
    physics_last_error_len: () => errBytes.length,
    physics_breakage_new: () => 1,
    physics_breakage_new_with: () => 1,
    physics_breakage_preset: () => 0,
    physics_breakage_set_height: () => 0,
    physics_breakage_set_floor: () => 0,
    physics_breakage_set_seed: () => 0,
    physics_breakage_drop: () => 0,
    physics_breakage_seek: () => 0,
    physics_breakage_frame: () => 1,
    physics_breakage_pause: () => 0,
    physics_breakage_orbit: () => 0,
    physics_breakage_zoom: () => 0,
    physics_breakage_idle: () => 1,
    physics_breakage_mesh_count: () => 1,
    physics_breakage_mesh_vertices_ptr: () => 128,
    physics_breakage_mesh_vertices_len: () => 6,
    physics_breakage_mesh_indices_ptr: () => 256,
    physics_breakage_mesh_indices_len: () => 3,
    physics_breakage_encode: () => 4,
    physics_breakage_commands_ptr: () => 512,
    physics_breakage_readout: (_h, i) => i * 1.5,
    physics_breakage_hash_lo: () => 0x89abcdef,
    physics_breakage_hash_hi: () => 0x01234567,
    physics_breakage_free: () => 0,
    ...overrides,
  };
}

function makeFakeElement(dataset = {}) {
  const attrs = new Map();
  const listeners = new Map();
  return {
    dataset: { ...dataset },
    value: "",
    textContent: "",
    clientWidth: 640,
    clientHeight: 400,
    width: 640,
    height: 400,
    setAttribute(k, v) { attrs.set(k, v); },
    getAttribute(k) { return attrs.get(k); },
    addEventListener(ev, fn) { listeners.set(ev, fn); },
    listeners,
  };
}

function makeFakeDocument() {
  const canvas = makeFakeElement();
  const pauseBtn = makeFakeElement();
  const heightSlider = makeFakeElement();
  const heightValue = makeFakeElement();
  const dropBtn = makeFakeElement();
  const presetBtns = [
    makeFakeElement({ preset: "glass-stone" }),
    makeFakeElement({ preset: "drop-bench" }),
  ];
  const floorBtns = [
    makeFakeElement({ floor: "stone" }),
    makeFakeElement({ floor: "oak" }),
  ];
  const readouts = [makeFakeElement({ readout: "totalPieces" })];
  return {
    body: { dataset: {} },
    getElementById(id) { return id === "view" ? canvas : null; },
    querySelector(sel) {
      if (sel === "#pause") return pauseBtn;
      if (sel === "#height") return heightSlider;
      if (sel === "#height-value") return heightValue;
      if (sel === "#drop") return dropBtn;
      return null;
    },
    querySelectorAll(sel) {
      if (sel === "[data-preset]") return presetBtns;
      if (sel === "[data-floor]") return floorBtns;
      if (sel === "[data-readout]") return readouts;
      return [];
    },
  };
}

function makeCreateSpy(returnHandle = 7) {
  const recorded = [];
  const exports = makeFakeExports({
    physics_breakage_new_with: (...args) => {
      recorded.push(args);
      return returnHandle;
    },
  });
  return { exports, recordedCalls: () => recorded };
}

function makeControlHarness() {
  const doc = makeFakeDocument();
  const log = [];
  const refreshArgs = [];
  const demo = {
    preset: (n) => log.push(`preset:${n}`),
    setFloor: (f) => log.push(`floor:${f}`),
    setHeight: (h) => log.push(`height:${h}`),
    seek: (s) => log.push(`seek:${s}`),
    drop: () => log.push("drop"),
    pause: (p) => log.push(`pause:${p}`),
  };
  const ui = { preset: "glass-stone", floor: "stone", height: 0.75, paused: true };
  return {
    doc,
    demo,
    ui,
    refresh: (p) => refreshArgs.push(p),
    events: () => log,
    refreshes: () => refreshArgs,
  };
}

async function runBootWithRebuildCounter(hash) {
  let rebuildCalls = 0;
  const calledExports = [];
  const countRebuild = (name, ret) => (...args) => {
    rebuildCalls += 1;
    calledExports.push([name, ...args]);
    return ret;
  };
  const exports = makeFakeExports({
    physics_breakage_new: countRebuild("new", 1),
    physics_breakage_new_with: countRebuild("new_with", 1),
    physics_breakage_preset: countRebuild("preset", 0),
    physics_breakage_set_floor: countRebuild("set_floor", 0),
    physics_breakage_set_height: countRebuild("set_height", 0),
    physics_breakage_set_seed: countRebuild("set_seed", 0),
    physics_breakage_drop: countRebuild("drop", 0),
    physics_breakage_seek: countRebuild("seek", 0),
  });

  const doc = makeFakeDocument();
  const uploaded = [];
  let loopStarted = false;
  await main({
    document: doc,
    window: { devicePixelRatio: 1 },
    location: { hash },
    loadPhysics: async () => ({ bridge: { exports } }),
    pickExecutor: async () => ({
      uploadMesh: (id) => uploaded.push(id),
      execute: () => {},
    }),
    startFrameLoop: (tick) => {
      loopStarted = true;
      tick(1 / 60, 1);
    },
    yieldTick: async () => {},
  });
  return {
    rebuildCalls,
    calledExports,
    firstExportName: calledExports[0]?.[0] ?? null,
    ready: doc.body.dataset.ready,
    loopStarted,
    uploadedCount: uploaded.length,
  };
}

describe("breakageApi", () => {
  // Wraps handle lifecycle, controls, meshes, encoding, readouts and 64-bit state hash assembly.
  it("wraps WASM exports and assembles 64-bit state hash", () => {
    const Breakage = breakageApi(makeFakeExports());
    const d = new Breakage();
    d.preset("drop-bench");
    d.setHeight(1.2);
    d.setFloor("oak");
    d.setSeed(7);
    d.drop();
    d.seek(20);
    assert.equal(d.frame(1 / 60), 1);
    d.pause(true);
    d.orbit(0.1, 0.2);
    d.zoom(1.1);
    assert.equal(d.idle(320, 200), true);
    const meshes = d.meshes();
    assert.equal(meshes.length, 1);
    assert.equal(meshes[0].vertices.length, 6);
    assert.equal(meshes[0].indices.length, 3);
    assert.equal(d.encode(320, 200).length, 4);
    assert.equal(d.readouts().totalPieces, 4.5);
    assert.equal(d.stateHash(), 0x0123456789abcdefn);
    d.free();
  });

  // Encodes default, overridden, zero, and unknown boot options into C ABI sentinel values.
  it("encodes boot config options into ABI sentinels", () => {
    assert.deepEqual(encodeBootArgs(), [0, -1, -1, 0, -1]);
    assert.deepEqual(
      encodeBootArgs({ preset: "drop-bench", floor: "oak", height: 1.8, seed: 77, steps: 24 }),
      [4, 1, 1.8, 77, 24],
    );
    assert.deepEqual(
      encodeBootArgs({ preset: "glass-carpet", floor: "carpet", height: 0, seed: 0, steps: 0 }),
      [1, 2, 0, 0, 0],
    );
    assert.deepEqual(
      encodeBootArgs({ preset: "unknown-preset", floor: "lava" }),
      [99, 99, -1, 0, -1],
    );
  });

  // Breakage.create invokes physics_breakage_new_with once and throws decoded error when handle is 0.
  it("creates single-build handle and throws decoded error on zero handle", () => {
    const spy = makeCreateSpy(7);
    const Breakage = breakageApi(spy.exports);
    const d = Breakage.create({ preset: "window-pane", floor: "stone", height: 1.25, steps: 10 });
    assert.equal(d.handle, 7);
    assert.deepEqual(spy.recordedCalls(), [[3, 0, 1.25, 0, 10]]);

    const failSpy = makeCreateSpy(0);
    const FailBreakage = breakageApi(failSpy.exports);
    assert.throws(() => FailBreakage.create(), /Breakage error: bad breakage handle/);
  });

  // Negative status codes decode the last error message from WASM linear memory and throw.
  it("throws decoded error message when WASM returns negative status", () => {
    const Breakage = breakageApi(makeFakeExports({
      physics_breakage_preset: () => -2,
    }));
    const d = new Breakage();
    assert.throws(() => d.preset("glass-stone"), /Breakage error: bad breakage handle/);
  });
});

describe("breakage demo boot and controls", () => {
  // Derives initial UI control state defaults and explicit overrides from parsed URL hashes.
  it("derives initial UI state from parsed hash options", () => {
    assert.deepEqual(
      initialUiState({ preset: "glass-carpet", floor: null, height: null, steps: null, paused: null }),
      { preset: "glass-carpet", floor: "carpet", height: 0.75, paused: true },
    );
    assert.deepEqual(
      initialUiState({ preset: "drop-bench", floor: "oak", height: 1.8, steps: 12, paused: false }),
      { preset: "drop-bench", floor: "oak", height: 1.8, paused: false },
    );
  });

  // Exercises preset, floor, height, drop, and pause handlers to verify demo calls and UI sync.
  it("wires interactive control handlers for preset floor height drop and pause", () => {
    const h = makeControlHarness();
    const handlers = buildControlHandlers(h.doc, h.demo, h.ui, h.refresh);

    handlers.onFloor("oak");
    assert.equal(h.ui.floor, "oak");
    assert.equal(h.ui.paused, false);

    handlers.onHeight(1.6);
    assert.equal(h.ui.preset, "drop-bench");
    assert.equal(h.ui.height, 1.6);

    handlers.onPreset("porcelain-heights");
    assert.equal(h.ui.preset, "porcelain-heights");
    assert.equal(h.ui.floor, "oak");

    handlers.onDrop();
    handlers.onPause();
    assert.equal(h.ui.paused, true);
    assert.deepEqual(h.events(), [
      "floor:oak",
      "preset:drop-bench",
      "floor:oak",
      "height:1.6",
      "preset:porcelain-heights",
      "drop",
      "pause:true",
    ]);
    assert.deepEqual(h.refreshes(), [false, false, true, false]);
  });

  // Target acceptance test breakage_boot_rebuilds_once: counts all rebuilding WASM exports during main across default and shared-link hashes and asserts exactly 1 scene build.
  it("breakage_boot_rebuilds_once", async () => {
    const hashes = [
      "",
      "#preset=glass-carpet",
      "#preset=glass-stone&floor=oak&height=1.80",
      "#preset=drop-bench&floor=carpet&height=1.20&steps=30&paused=0",
      "#preset=window-pane&paused=1",
    ];

    for (const hash of hashes) {
      const outcome = await runBootWithRebuildCounter(hash);
      assert.equal(
        outcome.rebuildCalls,
        1,
        `expected exactly 1 rebuild call for hash "${hash}", got ${outcome.rebuildCalls}: ${JSON.stringify(outcome.calledExports)}`,
      );
      assert.equal(outcome.firstExportName, "new_with");
      assert.equal(outcome.ready, "true");
      assert.equal(outcome.loopStarted, true);
      assert.ok(outcome.uploadedCount >= 1);
    }
  });
});
