import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  createBrowserStageTimers,
  runStreamSlice,
  startPostFirstFrameScans,
  uploadAllResources,
} from "./stream.js";
import { installWorldBench, rendererDisplayLabel, wireWorldSession } from "./session.js";

describe("createBrowserStageTimers and runStreamSlice", () => {
  // Paces stream steps under the soft stop budget and accumulates per-stage timings.
  it("paces stream steps under soft stop budget and records stage durations", () => {
    let clock = 100;
    const now = () => clock;
    const stages = [1, 2, 2, 5];
    let idx = 0;
    const world = {
      _streamStage: 1,
      isStreamDone: () => world._streamStage >= 5,
      streamStep: () => {
        clock += 1.5;
        world._streamStage = stages[Math.min(idx++, stages.length - 1)];
        return world._streamStage;
      },
    };
    const timers = createBrowserStageTimers(12.0);
    const first = runStreamSlice(world, timers, { now });
    assert.equal(first.done, false);
    assert.ok(first.sliceMs <= 3.5);
    assert.ok(timers.rings > 0 || timers.rocks > 0);

    const second = runStreamSlice(world, timers, { now });
    assert.equal(second.done, true);
    assert.equal(runStreamSlice(world, timers, { now }).sliceMs, 0);
  });

  // Uploads every mesh and texture from world into executor and returns uploaded counts.
  it("uploads meshes and textures to executor", () => {
    let meshIds = 0;
    let texIds = 0;
    const exec = {
      uploadMesh: (id) => { meshIds += id + 1; },
      uploadTexture: (id) => { texIds += id + 1; },
    };
    const world = {
      meshes: () => [{ id: 0, vertices: [], indices: [], surface: null }],
      textures: () => [{ id: 1, width: 2, height: 2, pixels: [], srgb: true }],
    };
    const counts = uploadAllResources(exec, world);
    assert.equal(counts.meshes, 1);
    assert.equal(counts.textures, 1);
    assert.equal(meshIds, 1);
    assert.equal(texIds, 2);
  });

  // Streams terrain atlas and upgrades rock slots from scanned models asynchronously.
  it("upgrades rock slots and notifies onUpgrade when scans complete", async () => {
    let upgradedCount = 0;
    let loadedSlot = -1;
    const exec = { uploadMesh: () => {}, uploadTexture: () => {} };
    const world = {
      meshes: () => [],
      textures: () => [],
      loadRock: (slot) => { loadedSlot = slot; },
    };
    const upgraded = await startPostFirstFrameScans(
      exec,
      world,
      () => { upgradedCount += 1; },
      {
        streamAtlas: (_e, { onUpgrade }) => { onUpgrade(); },
        loadModels: async () => [[0, new Uint8Array([1, 2, 3])]],
      },
    );
    assert.equal(upgraded, true);
    assert.equal(loadedSlot, 0);
    assert.equal(upgradedCount, 2);
  });
});

describe("session helpers", () => {
  // Reports WebGPU, WebGL2, and software fallback clearly in HUD text.
  it("formats WebGPU WebGL2 and software labels cleanly", () => {
    assert.equal(rendererDisplayLabel({ backend: "webgpu" }), "WebGPU");
    assert.equal(rendererDisplayLabel({ backend: "webgl2" }), "WebGL2");
    assert.equal(
      rendererDisplayLabel({ backend: "webgpu", adapterInfo: { isFallbackAdapter: true } }),
      "WebGPU (software)",
    );
    assert.equal(
      rendererDisplayLabel({
        backend: "webgl2",
        gl: { RENDERER: 1, getExtension: () => null, getParameter: () => "Google SwiftShader" },
      }),
      "WebGL2 (software)",
    );
  });

  // Wires keyboard door toggle, hash navigation and bench hooks cleanly against world.
  it("wires session listeners and installs worldBench telemetry hooks", async () => {
    const winListeners = {};
    let replacedUrl = "";
    const win = {
      location: { pathname: "/world", search: "", hash: "#look-back&hour=18.5&door=shut" },
      history: { replaceState: (_s, _t, u) => { replacedUrl = u; } },
      addEventListener: (type, fn) => { (winListeners[type] ||= []).push(fn); },
      removeEventListener: () => {},
    };
    const canvas = { addEventListener: () => {}, setPointerCapture: () => {} };
    const doc = { getElementById: () => null, querySelectorAll: () => [] };
    let state = { place: "inside", hour: 12, doorOpen: true, seed: 1, noFloat: false, pauseStream: false };
    let frames = 0;
    let doorState = true;
    const world = {
      isStreamDone: () => true,
      readouts: () => ({ inside: false, ev100: 14 }),
      setHour: () => {},
      setDoor: (open) => { doorState = open; },
      setPlace: () => {},
      setPose: () => {},
      look: () => {},
      step: () => {},
    };
    const prevRaf = globalThis.requestAnimationFrame;
    const prevCancel = globalThis.cancelAnimationFrame;
    globalThis.requestAnimationFrame = () => 1;
    globalThis.cancelAnimationFrame = () => {};
    try {
      wireWorldSession({
        doc,
        win,
        canvas,
        world,
        getState: () => state,
        setState: (next) => { state = next; },
        onWalkInput: () => {},
        scheduleFrame: () => { frames += 1; },
      });
      for (const fn of winListeners.keydown || []) {
        fn({ code: "KeyE", target: { tagName: "CANVAS" }, preventDefault: () => {} });
      }
      assert.equal(doorState, false);
      assert.match(replacedUrl, /door=shut/);

      for (const fn of winListeners.hashchange || []) fn();
      assert.equal(state.place, "look-back");
      assert.equal(state.hour, 18.5);

      const telemetry = { firstFrameReadyMs: 320, streamCompleteMs: 1200, streamSliceMaxMs: 2.5 };
      installWorldBench({
        world,
        telemetry,
        scheduleFrame: () => { frames += 1; },
        drawFrameOnce: async () => "drawn",
      });
      assert.equal(globalThis.__worldBench.firstFrameReadyMs, 320);
      assert.equal(globalThis.__worldBench.isStreamDone(), true);
      assert.equal(await globalThis.__worldBench.drawNow(), "drawn");
      assert.ok(frames >= 2);
    } finally {
      delete globalThis.__worldBench;
      if (prevRaf === undefined) delete globalThis.requestAnimationFrame;
      else globalThis.requestAnimationFrame = prevRaf;
      if (prevCancel === undefined) delete globalThis.cancelAnimationFrame;
      else globalThis.cancelAnimationFrame = prevCancel;
    }
  });
});
