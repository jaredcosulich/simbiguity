import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  SURF_GL_SHADERS,
  SURF_WGSL_SHADERS,
  createBootTimer,
  runInitialBoot,
  scheduleDeferredPrewarm,
  surfDeferredGlPrograms,
  surfDeferredPrewarmKeys,
  surfExecutorOptions,
  surfInitialGlPrograms,
  surfPrewarmKeys,
} from "./startup.js";

describe("surf startup shader and prewarm helpers", () => {
  // Verifies shader allowlists and prewarm key sets scope frame 0 for plunging vs spilling presets.
  it("scopes shader lists and prewarm keys for plunging and spilling presets", () => {
    assert.equal(SURF_WGSL_SHADERS.length, 17);
    assert.equal(SURF_GL_SHADERS.length, 17);

    const plungingKeys = surfPrewarmKeys("bgra8unorm", { preset: "plunging", dye: false });
    const spillingKeys = surfPrewarmKeys("rgba8unorm", { preset: "spilling", dye: false });
    const spillingDyeKeys = surfPrewarmKeys("rgba8unorm", { preset: "spilling", dye: true });
    assert.equal(plungingKeys.length, 13);
    assert.equal(spillingKeys.length, 12);
    assert.equal(spillingDyeKeys.length, 13);
    assert.ok(plungingKeys.includes("7:bgra8unorm:1:1:0:0:0:0"));
    assert.ok(spillingKeys.includes("7:rgba8unorm:1:1:0:0:0:0"));
    assert.ok(plungingKeys.includes("3:rgba16float:4:1:0:1:1:0"));
    assert.ok(!spillingKeys.includes("3:rgba16float:4:1:0:1:1:0"));
    assert.ok(spillingDyeKeys.includes("3:rgba16float:4:1:0:1:1:0"));

    // Falls back to bgra8unorm when fmt is omitted.
    assert.ok(surfPrewarmKeys("", null).includes("7:bgra8unorm:1:1:0:0:0:0"));

    assert.deepEqual(surfDeferredPrewarmKeys({ preset: "plunging", dye: false }), [
      "27:rgba16float:1:0:0:0:0:0",
    ]);
    assert.deepEqual(surfDeferredPrewarmKeys({ preset: "spilling", dye: false }), [
      "27:rgba16float:1:0:0:0:0:0",
      "3:rgba16float:4:1:0:1:1:0",
    ]);

    assert.equal(surfInitialGlPrograms({ preset: "plunging", dye: false }).includes(3), true);
    assert.equal(surfInitialGlPrograms({ preset: "spilling", dye: false }).includes(3), false);
    assert.deepEqual(surfDeferredGlPrograms({ preset: "plunging", dye: false }), [27]);
    assert.deepEqual(surfDeferredGlPrograms({ preset: "spilling", dye: false }), [27, 3]);

    const opts = surfExecutorOptions({ preset: "plunging", dye: false });
    assert.equal(opts.verifyShaders, false);
    assert.equal(opts.wgslShaderNames, SURF_WGSL_SHADERS);
    assert.equal(opts.glShaderNames, SURF_GL_SHADERS);
    assert.equal(opts.prewarmKeys("bgra8unorm").length, 13);
    assert.deepEqual(opts.eagerPrograms, surfInitialGlPrograms({ preset: "plunging", dye: false }));
  });

  // Verifies createBootTimer records rounded measures and tolerates missing or throwing performance APIs.
  it("records rounded timings and tolerates missing or throwing performance APIs", () => {
    const perfApi = {
      marks: [],
      mark(n) {
        this.marks.push(n);
      },
      measure(name) {
        return { name, duration: 14.5678 };
      },
    };
    const timer = createBootTimer(perfApi);
    timer.mark("a");
    timer.mark("b");
    timer.measure("step", "a", "b");
    assert.deepEqual(perfApi.marks, ["a", "b"]);
    assert.equal(timer.timings.step, 14.57);

    const throwingTimer = createBootTimer({
      mark: () => {
        throw new Error("boom");
      },
      measure: () => {
        throw new Error("boom");
      },
    });
    assert.doesNotThrow(() => throwingTimer.mark("x"));
    assert.doesNotThrow(() => throwingTimer.measure("y", "x", "x"));
    assert.deepEqual(throwingTimer.timings, {});

    const nullTimer = createBootTimer(null);
    assert.doesNotThrow(() => nullTimer.mark("x"));
    assert.doesNotThrow(() => nullTimer.measure("y", "x", "x"));
  });

  // Verifies scheduleDeferredPrewarm handles WebGPU, WebGL2 cached/uncached programs, errors, and null executors.
  it("warms deferred pipelines on WebGPU and WebGL2 and handles error paths", async () => {
    assert.equal(await scheduleDeferredPrewarm(null, { preset: "plunging" }), false);
    assert.equal(await scheduleDeferredPrewarm({ backend: "unknown" }, { preset: "plunging" }), false);

    const warmedGpu = [];
    const gpuOk = await scheduleDeferredPrewarm(
      {
        backend: "webgpu",
        prewarmPipelines: async (keys) => {
          warmedGpu.push(...keys);
        },
      },
      { preset: "spilling", dye: false },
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
    const glOk = await scheduleDeferredPrewarm(glExec, { preset: "spilling", dye: false });
    assert.equal(glOk, true);
    assert.deepEqual(glExec.warmed, [3]);

    const glFail = await scheduleDeferredPrewarm(
      {
        backend: "webgl2",
        programs: {},
        ensureProgramAsync: async () => {
          throw new Error("compile failed");
        },
      },
      { preset: "plunging", dye: false },
    );
    assert.equal(glFail, false);
  });

  // Verifies runInitialBoot builds and encodes before awaiting waitForPrewarm then presents and records surf timings.
  it("overlaps scene build and encode with waitForPrewarm before presenting frame zero", async () => {
    const order = [];
    let releasePrewarm;
    const prewarmGate = new Promise((resolve) => {
      releasePrewarm = resolve;
    });
    const timer = createBootTimer({
      mark: (n) => order.push(`mark:${n}`),
      measure: (name) => ({ name, duration: 6.25 }),
    });

    const bootPromise = runInitialBoot({
      buildScene: () => order.push("build"),
      prepareCurrentFrame: () => {
        order.push("prepare");
        return { words: new Uint32Array([9]), readouts: { ok: true } };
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

    assert.ok(order.includes("build"));
    assert.ok(order.includes("prepare"));
    assert.ok(order.includes("wait-start"));
    assert.equal(order.some((e) => e.startsWith("present:")), false);

    releasePrewarm();
    await bootPromise;

    assert.ok(order.indexOf("prepare") < order.indexOf("wait-start"));
    assert.ok(order.indexOf("wait-end") < order.indexOf("present:9:true"));
    assert.ok(order.indexOf("present:9:true") < order.indexOf("ready"));
    assert.equal(timer.timings["surf:scene"], 6.25);
    assert.equal(timer.timings["surf:prewarm-wait"], 6.25);
    assert.equal(timer.timings["surf:first-frame"], 6.25);
  });
});
