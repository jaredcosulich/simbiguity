import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  WIND_GL_SHADERS,
  WIND_WGSL_SHADERS,
  createBootTimer,
  runInitialBoot,
  scheduleDeferredPrewarm,
  windDeferredGlPrograms,
  windDeferredPrewarmKeys,
  windExecutorOptions,
  windInitialGlPrograms,
  windPrewarmKeys,
} from "./startup.js";

describe("wind startup shader and prewarm helpers", () => {
  // Verifies shader allowlists and prewarm key sets scope frame 0 cleanly for ridge vs forest presets.
  it("scopes shader lists and prewarm keys for ridge and forest presets", () => {
    assert.equal(WIND_WGSL_SHADERS.length, 21);
    assert.equal(WIND_GL_SHADERS.length, 21);

    const ridgeKeys = windPrewarmKeys("bgra8unorm", { scene: "ridge" });
    const forestKeys = windPrewarmKeys("rgba8unorm", { scene: "forest" });
    assert.equal(ridgeKeys.length, 15);
    assert.equal(forestKeys.length, 16);
    assert.ok(ridgeKeys.includes("7:bgra8unorm:1:1:0:0:0:0"));
    assert.ok(forestKeys.includes("7:rgba8unorm:1:1:0:0:0:0"));
    assert.ok(!ridgeKeys.includes("22:rgba16float:4:1:0:1:1:0"));
    assert.ok(forestKeys.includes("22:rgba16float:4:1:0:1:1:0"));

    // Falls back to bgra8unorm when fmt is omitted.
    assert.ok(windPrewarmKeys("", null).includes("7:bgra8unorm:1:1:0:0:0:0"));

    assert.deepEqual(windDeferredPrewarmKeys({ scene: "ridge" }), [
      "27:rgba16float:1:0:0:0:0:0",
      "22:rgba16float:4:1:0:1:1:0",
    ]);
    assert.deepEqual(windDeferredPrewarmKeys({ scene: "forest" }), [
      "27:rgba16float:1:0:0:0:0:0",
    ]);

    assert.equal(windInitialGlPrograms({ scene: "ridge" }).includes(22), false);
    assert.equal(windInitialGlPrograms({ scene: "forest" }).includes(22), true);
    assert.deepEqual(windDeferredGlPrograms({ scene: "ridge" }), [27, 22]);
    assert.deepEqual(windDeferredGlPrograms({ scene: "forest" }), [27]);

    const opts = windExecutorOptions({ scene: "ridge" });
    assert.equal(opts.verifyShaders, false);
    assert.equal(opts.wgslShaderNames, WIND_WGSL_SHADERS);
    assert.equal(opts.glShaderNames, WIND_GL_SHADERS);
    assert.equal(opts.prewarmKeys("bgra8unorm").length, 15);
    assert.deepEqual(opts.eagerPrograms, windInitialGlPrograms({ scene: "ridge" }));
  });

  // Verifies createBootTimer records rounded measures and ignores missing or throwing Performance APIs.
  it("records rounded timings and tolerates missing or throwing performance APIs", () => {
    const perfApi = {
      marks: [],
      mark(n) {
        this.marks.push(n);
      },
      measure(name) {
        return { name, duration: 12.3456 };
      },
    };
    const timer = createBootTimer(perfApi);
    timer.mark("a");
    timer.mark("b");
    timer.measure("step", "a", "b");
    assert.deepEqual(perfApi.marks, ["a", "b"]);
    assert.equal(timer.timings.step, 12.35);

    const throwingTimer = createBootTimer({
      mark: () => { throw new Error("boom"); },
      measure: () => { throw new Error("boom"); },
    });
    assert.doesNotThrow(() => throwingTimer.mark("x"));
    assert.doesNotThrow(() => throwingTimer.measure("y", "x", "x"));
    assert.deepEqual(throwingTimer.timings, {});

    const nullTimer = createBootTimer(null);
    assert.doesNotThrow(() => nullTimer.mark("x"));
    assert.doesNotThrow(() => nullTimer.measure("y", "x", "x"));
  });

  // Verifies scheduleDeferredPrewarm handles WebGPU, WebGL2 with cached programs, error paths, and null executors.
  it("warms deferred pipelines on WebGPU and WebGL2 and handles error paths", async () => {
    assert.equal(await scheduleDeferredPrewarm(null, { scene: "ridge" }), false);
    assert.equal(await scheduleDeferredPrewarm({ backend: "unknown" }, { scene: "ridge" }), false);

    const warmedGpu = [];
    const gpuOk = await scheduleDeferredPrewarm(
      {
        backend: "webgpu",
        prewarmPipelines: async (keys) => { warmedGpu.push(...keys); },
      },
      { scene: "ridge" },
    );
    assert.equal(gpuOk, true);
    assert.equal(warmedGpu.length, 2);

    const glExec = {
      backend: "webgl2",
      programs: { 27: {} },
      warmed: [],
      async ensureProgramAsync(id) {
        this.warmed.push(id);
      },
    };
    const glOk = await scheduleDeferredPrewarm(glExec, { scene: "ridge" });
    assert.equal(glOk, true);
    assert.deepEqual(glExec.warmed, [22]);

    const glFail = await scheduleDeferredPrewarm(
      {
        backend: "webgl2",
        programs: {},
        ensureProgramAsync: async () => { throw new Error("compile failed"); },
      },
      { scene: "forest" },
    );
    assert.equal(glFail, false);
  });

  // Verifies runInitialBoot builds and encodes before awaiting waitForPrewarm then presents and marks timings.
  it("overlaps scene build and encode with waitForPrewarm before presenting frame zero", async () => {
    const order = [];
    let releasePrewarm;
    const prewarmGate = new Promise((resolve) => { releasePrewarm = resolve; });
    const timer = createBootTimer({
      mark: (n) => order.push(`mark:${n}`),
      measure: (name) => ({ name, duration: 4.5 }),
    });

    const bootPromise = runInitialBoot({
      buildScene: () => order.push("build"),
      prepareCurrentFrame: () => {
        order.push("prepare");
        return { words: new Uint32Array([7]), readouts: { ok: true } };
      },
      presentCurrentFrame: (words, readouts) => {
        order.push(`present:${words[0]}:${readouts.ok}`);
      },
      exec: {
        waitForPrewarm: async () => {
          order.push("wait-start");
          await prewarmGate;
          order.push("wait-end");
        },
      },
      finishReady: () => order.push("ready"),
      timer,
    });

    // Build and encode run synchronously before prewarm resolves; present waits.
    assert.ok(order.includes("build"));
    assert.ok(order.includes("prepare"));
    assert.ok(order.includes("wait-start"));
    assert.equal(order.some((e) => e.startsWith("present:")), false);

    releasePrewarm();
    await bootPromise;

    assert.ok(order.indexOf("prepare") < order.indexOf("wait-start"));
    assert.ok(order.indexOf("wait-end") < order.indexOf("present:7:true"));
    assert.ok(order.indexOf("present:7:true") < order.indexOf("ready"));
    assert.equal(timer.timings["wind:scene"], 4.5);
    assert.equal(timer.timings["wind:prewarm-wait"], 4.5);
    assert.equal(timer.timings["wind:first-frame"], 4.5);
  });
});
