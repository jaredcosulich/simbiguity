import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  applyHouseState,
  buildHouseView,
  createHouseDrawLoop,
  HOUSE_SCANNED_MODEL_IDS,
  sizeHouseCanvas,
  yieldTask,
} from "./session.js";
import {
  createHouseBootTimer,
  createHouseGiSettleController,
  finishInitialHouseBoot,
} from "./startup.js";
import { BOB_METRES, START } from "./state.js";

describe("buildHouseView", () => {
  // Instantiates House with seed, loads scanned models, and uploads all meshes and textures.
  it("builds a seeded house view and uploads scanned models meshes and textures", async () => {
    class FakeHouse {
      constructor(seed) {
        this.seed = seed;
        this.loaded = [];
      }

      loadScannedModel(id, bytes) {
        this.loaded.push([id, bytes.byteLength]);
      }

      meshes() {
        return [{ id: 0, vertices: new Float32Array([1]), indices: new Uint32Array([0]), surface: null }];
      }

      textures() {
        return [{ id: 1, width: 2, height: 2, pixels: new Uint8Array(16), srgb: true }];
      }
    }
    const exec = {
      uploadedMeshes: [],
      uploadedTextures: [],
      uploadMesh(id) {
        this.uploadedMeshes.push(id);
      },
      uploadTexture(id) {
        this.uploadedTextures.push(id);
      },
    };
    const payload = new Uint8Array([1, 2, 3]);
    const view = await buildHouseView(
      FakeHouse,
      202,
      [["ceramic_vase", payload]],
      exec,
      async () => {},
    );
    assert.ok(view instanceof FakeHouse);
    assert.ok(HOUSE_SCANNED_MODEL_IDS.includes("scanned_chair"));
    assert.equal(view.seed, 202);
    assert.deepEqual(view.loaded, [["ceramic_vase", payload.byteLength]]);
    assert.deepEqual(exec.uploadedMeshes, [view.meshes()[0].id]);
    assert.deepEqual(exec.uploadedTextures, [view.textures()[0].id]);
  });

  // Passes probes lazy on WebGPU RT GI boot and eager on WebGL2 or ?gi=probes.
  it("requests lazy probes on WebGPU RT GI and eager probes on WebGL2 or gi probes override", async () => {
    const calls = [];
    class FakeHouse {
      constructor(seed, opts) {
        calls.push([seed, opts ?? null]);
      }
      loadScannedModel() {}
      meshes() { return []; }
      textures() { return []; }
    }
    const wgpuExec = { backend: "webgpu", uploadTraceScene() {}, uploadMesh() {}, uploadTexture() {} };
    const glExec = { backend: "webgl2", uploadMesh() {}, uploadTexture() {} };
    await buildHouseView(FakeHouse, 101, [], wgpuExec, async () => {}, null, { search: "", hash: "" });
    await buildHouseView(FakeHouse, 101, [], wgpuExec, async () => {}, null, { search: "?gi=probes", hash: "" });
    await buildHouseView(FakeHouse, 101, [], glExec, async () => {}, null, { search: "", hash: "" });
    assert.deepEqual(calls, [
      [101, { probes: "lazy" }],
      [101, null],
      [101, null],
    ]);
  });

  // yieldTask resolves asynchronously on a subsequent macrotask.
  it("yields via yieldTask", async () => {
    const pending = yieldTask();
    assert.ok(pending instanceof Promise);
    const resolved = await pending;
    assert.equal(resolved, undefined);
  });
});

describe("applyHouseState", () => {
  // Forwards pose, door open states, map mode, head-bob, autofocus aperture, and surface detail.
  it("applies every house state field to the WASM view", () => {
    const calls = [];
    const view = {
      setPose: (...a) => calls.push(["pose", ...a]),
      doorCount: () => 3,
      setDoor: (i, open) => calls.push(["door", i, open]),
      setView: (m) => calls.push(["view", m]),
      setHeadBob: (b) => calls.push(["bob", b]),
      setAutofocus: (en, f) => calls.push(["af", en, f]),
      setSurfaceDetail: (en) => calls.push(["detail", en]),
    };
    applyHouseState(
      view,
      { at: { ...START }, map: true, closed: [1], bob: true, af: true, seed: 101 },
      false,
    );
    assert.deepEqual(calls, [
      ["pose", START.x, START.z, START.yaw, START.pitch],
      ["door", 0, true],
      ["door", 1, false],
      ["door", 2, true],
      ["view", "map"],
      ["bob", BOB_METRES],
      ["af", true, 1.8],
      ["detail", false],
    ]);
  });
});

describe("sizeHouseCanvas", () => {
  // Updates canvas backing dimensions when DPR or scale changes and leaves them intact when unchanged.
  it("scales canvas backing dimensions from client size and render scale", () => {
    const canvas = { clientWidth: 400, clientHeight: 250, width: 0, height: 0 };
    const [w, h] = sizeHouseCanvas(canvas, 0.5, 2);
    assert.deepEqual([w, h], [400, 250]);
    assert.deepEqual([canvas.width, canvas.height], [400, 250]);
    assert.deepEqual(sizeHouseCanvas(canvas, 0.5, 2), [400, 250]);
  });
});

describe("createHouseDrawLoop", () => {
  // Executes paced frames, records sample timings, reports intervals to pacer, and supports reset.
  it("draws paced frames updates samples and resets timings", async () => {
    const canvas = { clientWidth: 320, clientHeight: 200, width: 0, height: 0 };
    const paced = [];
    const pacerCalls = [];
    const afterDraws = [];
    let tick = 10;
    const loop = createHouseDrawLoop({
      canvas,
      exec: {
        executePaced: async (words) => { paced.push(words); },
        lastGpuMs: () => 2.5,
      },
      pacer: {
        scale: 1,
        frame: (...a) => pacerCalls.push(a),
      },
      getView: () => ({ frame: (w, h) => Uint32Array.of(w, h) }),
      onAfterDraw: (ms) => afterDraws.push(ms.slice()),
      getDevicePixelRatio: () => 1,
      now: () => {
        tick += 1.5;
        return tick;
      },
    });
    await loop.draw(16.6);
    assert.equal(paced.length, 1);
    assert.deepEqual([...paced[0]], [320, 200]);
    assert.equal(pacerCalls.length, 1);
    assert.equal(afterDraws.length, 1);
    assert.equal(loop.getFrameMs().length, 1);
    loop.resetFrameMs();
    assert.deepEqual(loop.getFrameMs(), []);
  });

  // Coalesces bursty requestRedraw calls into one paced draw per animation frame and forwards interval timing.
  it("coalesces bursty requestRedraw calls into one paced draw per animation frame", async () => {
    const canvas = { clientWidth: 320, clientHeight: 200, width: 0, height: 0 };
    let paced = [];
    let pacerCalls = [];
    let afterDraws = [];
    const pendingRaf = [];
    let tick = 10;
    const loop = createHouseDrawLoop({
      canvas,
      exec: {
        executePaced: async (words) => { paced = paced.concat([words]); },
        lastGpuMs: () => 2.5,
      },
      pacer: {
        scale: 1,
        frame: (...a) => { pacerCalls = pacerCalls.concat([a]); },
      },
      getView: () => ({ frame: (w, h) => Uint32Array.of(w, h) }),
      onAfterDraw: (ms) => { afterDraws = afterDraws.concat([ms.slice()]); },
      getDevicePixelRatio: () => 1,
      now: () => {
        tick += 1.5;
        return tick;
      },
      raf: (fn) => {
        pendingRaf.push(fn);
        return pendingRaf.length;
      },
    });

    for (let i = 0; i < 10; i += 1) {
      loop.requestRedraw(16.6);
    }
    assert.equal(paced.length, 0);
    assert.equal(pendingRaf.length, 1);

    pendingRaf.shift()(16.6);
    await new Promise((r) => setTimeout(r, 0));

    assert.equal(paced.length, 1);
    assert.equal(pacerCalls.length, 1);
    assert.equal(pacerCalls[0][1], 16.6);
    assert.equal(afterDraws.length, 1);
  });
});

describe("house boot phase marks and progressive GI settle ordering", () => {
  // Records buildHouseView sub-phase marks and measures when a boot timer is supplied.
  it("records buildHouseView sub-phase timings via boot timer", async () => {
    let t = 0;
    const markTimes = new Map();
    const timer = createHouseBootTimer({
      mark(name) {
        t += 5;
        markTimes.set(name, t);
      },
      measure(_name, start, end) {
        return { duration: (markTimes.get(end) ?? 0) - (markTimes.get(start) ?? 0) };
      },
    });
    class FakeHouse {
      loadScannedModel() {}
      meshes() { return []; }
      textures() { return []; }
    }
    await buildHouseView(
      FakeHouse,
      101,
      [],
      { uploadMesh() {}, uploadTexture() {} },
      async () => {},
      timer,
    );
    for (const key of [
      "house:view-new",
      "house:scanned-models",
      "house:mesh-upload",
      "house:texture-upload",
      "house:build-view",
    ]) {
      assert.ok(key in timer.timings, `missing phase measure ${key}`);
      assert.ok(timer.timings[key] >= 0);
    }
  });

  // Verifies ready is signaled before progressive GI settle resolves and motion cancels the active settle.
  it("sets ready before progressive settle resolves and cancels on motion", async () => {
    const doc = { body: { dataset: {} } };
    let settled = false;
    let cancelled = false;
    const giSettle = createHouseGiSettleController({
      exec: { isRtGiFrameActive: () => true },
      draw: async () => {},
      loc: { hash: "", search: "" },
      doc,
      settleRtGiProgressive: (_exec, _draw, opts) => {
        let active = true;
        return {
          isActive: () => active,
          cancel() {
            cancelled = true;
            active = false;
            opts.onDone?.({ cancelled: true, frames: 0 });
          },
          complete() {
            settled = true;
            active = false;
            opts.onDone?.({ cancelled: false, frames: 12 });
          },
        };
      },
    });

    await finishInitialHouseBoot({
      doc,
      win: {},
      exec: { backend: "webgpu" },
      draw: async () => {},
      kickExposureLoop: () => {},
      surfaces: { start: () => {} },
      giSettle,
      loc: { hash: "", search: "" },
      scheduleDeferredPrewarmFn: async () => false,
    });
    assert.equal(doc.body.dataset.ready, "true");
    assert.equal(settled, false);
    assert.equal(giSettle.isActive(), true);

    giSettle.cancel();
    assert.equal(cancelled, true);
    assert.equal(giSettle.isActive(), false);
    assert.equal(doc.body.dataset.giSettled, "cancelled");
  });
});
