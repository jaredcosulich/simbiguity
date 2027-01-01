import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DUNES_WGSL_SHADERS,
  createBootTimer,
  dunesDeferredGlPrograms,
  dunesDeferredPrewarmKeys,
  dunesExecutorOptions,
  dunesInitialGlPrograms,
  dunesPrewarmKeys,
  runInitialBoot,
  scheduleDeferredPrewarm,
} from "./startup.js";

describe("dunes startup shader and prewarm helpers", () => {
  // Verifies dunesPrewarmKeys and dunesDeferredPrewarmKeys split frame-0 and deferred pipelines per preset.
  it("splits WebGPU prewarm keys between initial and deferred sets", () => {
    const barchanKeys = dunesPrewarmKeys("bgra8unorm", { scene: "barchans" });
    assert.equal(barchanKeys.length, 14);
    assert.ok(barchanKeys.includes("7:bgra8unorm:1:1:0:0:0:0"));
    assert.ok(!barchanKeys.includes("4:rgba16float:4:1:0:1:1:0"));

    const barchanDeferred = dunesDeferredPrewarmKeys({ scene: "barchans" });
    assert.equal(barchanDeferred.length, 3);
    assert.ok(barchanDeferred.includes("4:rgba16float:4:1:0:1:1:0"));
    assert.ok(barchanDeferred.includes("8:r32float:1:1:0:1:1:2"));

    const fenceKeys = dunesPrewarmKeys("rgba8unorm", { scene: "snowfence" });
    assert.equal(fenceKeys.length, 16);
    assert.ok(fenceKeys.includes("7:rgba8unorm:1:1:0:0:0:0"));
    assert.ok(fenceKeys.includes("4:rgba16float:4:1:0:1:1:0"));
    assert.ok(fenceKeys.includes("8:r32float:1:1:0:1:1:2"));

    const fenceDeferred = dunesDeferredPrewarmKeys({ scene: "snowfence" });
    assert.deepEqual(fenceDeferred, ["27:rgba16float:1:0:0:0:0:0"]);

    // Falls back to bgra8unorm when fmt or state is omitted.
    const fallbackKeys = dunesPrewarmKeys("", null);
    assert.ok(fallbackKeys.includes("7:bgra8unorm:1:1:0:0:0:0"));
  });

  // Verifies dunesInitialGlPrograms and dunesDeferredGlPrograms partition WebGL2 programs per preset.
  it("partitions WebGL2 eager and deferred programs by preset", () => {
    const barchanEager = dunesInitialGlPrograms({ scene: "barchans" });
    const barchanDeferred = dunesDeferredGlPrograms({ scene: "barchans" });
    assert.equal(barchanEager.length, 14);
    assert.deepEqual(barchanDeferred, [27, 4, 8]);

    const fenceEager = dunesInitialGlPrograms({ scene: "snowfence" });
    const fenceDeferred = dunesDeferredGlPrograms({ scene: "snowfence" });
    assert.equal(fenceEager.length, 16);
    assert.ok(fenceEager.includes(4) && fenceEager.includes(8));
    assert.deepEqual(fenceDeferred, [27]);
  });

  // Verifies dunesExecutorOptions scopes WGSL shaders, preserves WebGL2 early-start shader parity, disables shader verification, and wires prewarm hooks.
  it("builds scoped pickExecutor options with 19 WGSL shaders and disabled verifyShaders", () => {
    const opts = dunesExecutorOptions({ scene: "barchans" });
    assert.equal(opts.wgslShaderNames, DUNES_WGSL_SHADERS);
    assert.equal("glShaderNames" in opts, false);
    assert.equal(opts.wgslShaderNames.length, 19);
    assert.equal(opts.verifyShaders, false);
    assert.deepEqual(opts.webglAttributes, { antialias: true, preserveDrawingBuffer: true });
    assert.equal(opts.prewarmKeys("bgra8unorm").length, 14);
    assert.equal(opts.eagerPrograms.length, 14);
  });
});

function makeTrace() {
  const items = [];
  return {
    push: (value) => { items.push(value); },
    list: () => [...items],
  };
}

describe("dunes startup timing and boot orchestration", () => {
  // Verifies createBootTimer records rounded measures and ignores missing or throwing performance APIs.
  it("records rounded timings and tolerates missing or failing performance APIs", () => {
    const marks = makeTrace();
    const timer = createBootTimer({
      mark: (name) => marks.push(name),
      measure: (_name, _start, _end) => ({ duration: 12.3456 }),
    });
    timer.mark("a");
    timer.mark("b");
    timer.measure("phase", "a", "b");
    assert.deepEqual(marks.list(), ["a", "b"]);
    assert.equal(timer.timings.phase, 12.35);

    const broken = createBootTimer({
      mark: () => { throw new Error("unsupported"); },
      measure: () => { throw new Error("unsupported"); },
    });
    broken.mark("x");
    broken.measure("y", "x", "z");
    assert.deepEqual(broken.timings, {});

    const nullTimer = createBootTimer(null);
    nullTimer.mark("x");
    nullTimer.measure("y", "x", "z");
    assert.deepEqual(nullTimer.timings, {});
  });

  // Verifies runInitialBoot overlaps scene build and encode before awaiting prewarm, then presents and finishes ready.
  it("builds and prepares frame 0 before awaiting prewarm and presenting", async () => {
    const order = makeTrace();
    let presented = null;
    const timer = createBootTimer({
      mark: (name) => order.push(`mark:${name}`),
      measure: (name) => {
        order.push(`measure:${name}`);
        return { duration: 4.5 };
      },
    });
    await runInitialBoot({
      buildScene: () => order.push("build"),
      prepareCurrentFrame: () => {
        order.push("prepare");
        return { words: new Uint32Array([7, 8]), readouts: { u_star: 0.48 } };
      },
      presentCurrentFrame: (words, readouts) => {
        order.push("present");
        presented = { words, readouts };
      },
      exec: {
        waitForPrewarm: async () => {
          order.push("waitForPrewarm");
        },
      },
      finishReady: () => order.push("ready"),
      timer,
    });
    const seq = order.list();
    assert.ok(seq.indexOf("build") < seq.indexOf("prepare"));
    assert.ok(seq.indexOf("prepare") < seq.indexOf("waitForPrewarm"));
    assert.ok(seq.indexOf("waitForPrewarm") < seq.indexOf("present"));
    assert.ok(seq.indexOf("present") < seq.indexOf("ready"));
    assert.deepEqual(Array.from(presented.words), [7, 8]);
    assert.equal(timer.timings["dunes:scene"], 4.5);
    assert.equal(timer.timings["dunes:prewarm-wait"], 4.5);
    assert.equal(timer.timings["dunes:first-frame"], 4.5);

    // Also succeeds when exec has no waitForPrewarm and timer is null.
    const noWaitOrder = makeTrace();
    await runInitialBoot({
      buildScene: () => noWaitOrder.push("build"),
      prepareCurrentFrame: () => ({ words: new Uint32Array([1]), readouts: {} }),
      presentCurrentFrame: () => noWaitOrder.push("present"),
      exec: {},
      finishReady: () => noWaitOrder.push("ready"),
    });
    assert.deepEqual(noWaitOrder.list(), ["build", "present", "ready"]);
  });

  // Verifies scheduleDeferredPrewarm warms WebGPU pipelines, WebGL2 programs, and handles missing or throwing executors.
  it("warms deferred WebGPU pipelines and WebGL2 programs and handles failures safely", async () => {
    assert.equal(await scheduleDeferredPrewarm(null, { scene: "barchans" }), false);
    assert.equal(await scheduleDeferredPrewarm({ backend: "unknown" }, { scene: "barchans" }), false);

    let warmedKeys = null;
    const okGpu = await scheduleDeferredPrewarm(
      {
        backend: "webgpu",
        prewarmPipelines: async (keys) => { warmedKeys = keys; },
      },
      { scene: "barchans" },
    );
    assert.equal(okGpu, true);
    assert.equal(warmedKeys.length, 3);

    const warmedGl = makeTrace();
    const okGl = await scheduleDeferredPrewarm(
      {
        backend: "webgl2",
        programs: { 4: {} },
        ensureProgramAsync: async (id) => { warmedGl.push(id); },
      },
      { scene: "barchans" },
    );
    assert.equal(okGl, true);
    assert.deepEqual(warmedGl.list(), [27, 8]);

    const failedGl = await scheduleDeferredPrewarm(
      {
        backend: "webgl2",
        programs: {},
        ensureProgramAsync: async () => { throw new Error("compile failed"); },
      },
      { scene: "snowfence" },
    );
    assert.equal(failedGl, false);
  });
});
