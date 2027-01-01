import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  AURORA_GL_SHADERS,
  AURORA_WGSL_SHADERS,
  auroraDeferredGlPrograms,
  auroraDeferredPrewarmKeys,
  auroraExecutorOptions,
  auroraInitialGlPrograms,
  auroraPrewarmKeys,
  scheduleDeferredPrewarm,
} from "./startup.js";

describe("aurora startup shader and prewarm helpers", () => {
  // Verifies the scoped WGSL and GLSL shader lists stay frozen at the exact 9 files required by aurora presets.
  it("exposes exact frozen 9-shader WGSL and GLSL allowlists", () => {
    assert.equal(Object.isFrozen(AURORA_WGSL_SHADERS), true);
    assert.equal(Object.isFrozen(AURORA_GL_SHADERS), true);
    assert.equal(AURORA_WGSL_SHADERS.length, 9);
    assert.equal(AURORA_GL_SHADERS.length, 9);
    assert.ok(AURORA_WGSL_SHADERS.includes("pbr.wgsl"));
    assert.ok(AURORA_WGSL_SHADERS.includes("glow.wgsl"));
    assert.ok(AURORA_GL_SHADERS.includes("pbr.frag"));
    assert.ok(AURORA_GL_SHADERS.includes("glow.frag"));
  });

  // Verifies WebGPU initial and deferred prewarm pipeline keys partition fjord and dipole pipelines cleanly.
  it("selects exact WebGPU initial and deferred prewarm keys per preset", () => {
    const fjordKeys = auroraPrewarmKeys("bgra8unorm", { preset: "quiet" });
    assert.equal(fjordKeys.length, 6);
    assert.ok(fjordKeys.includes("4:rgba16float:2:1:1:1:0:0"));
    assert.ok(!fjordKeys.includes("2:rgba16float:2:1:2:1:0:0"));
    assert.ok(fjordKeys.includes("7:bgra8unorm:1:1:0:0:0:0"));
    assert.deepEqual(auroraDeferredPrewarmKeys({ preset: "quiet" }), [
      "2:rgba16float:2:1:2:1:0:0",
    ]);

    const dipoleKeys = auroraPrewarmKeys("rgba8unorm", { preset: "dipole" });
    assert.equal(dipoleKeys.length, 6);
    assert.ok(dipoleKeys.includes("2:rgba16float:2:1:2:1:0:0"));
    assert.ok(!dipoleKeys.includes("4:rgba16float:2:1:1:1:0:0"));
    assert.ok(dipoleKeys.includes("7:rgba8unorm:1:1:0:0:0:0"));
    assert.deepEqual(auroraDeferredPrewarmKeys({ preset: "dipole" }), [
      "4:rgba16float:2:1:1:1:0:0",
    ]);

    // Missing format defaults to bgra8unorm and null state defaults to fjord.
    const fallbackKeys = auroraPrewarmKeys("", null);
    assert.ok(fallbackKeys.includes("7:bgra8unorm:1:1:0:0:0:0"));
    assert.ok(fallbackKeys.includes("4:rgba16float:2:1:1:1:0:0"));
  });

  // Verifies WebGL2 eager and deferred program ID lists omit glow program 2 on fjord boot and include it on dipole boot.
  it("partitions WebGL2 eager and deferred program IDs by preset", () => {
    assert.deepEqual(auroraInitialGlPrograms({ preset: "quiet" }), [3, 4, 5, 6, 7]);
    assert.deepEqual(auroraDeferredGlPrograms({ preset: "quiet" }), [2]);
    assert.deepEqual(auroraInitialGlPrograms({ preset: "substorm" }), [3, 4, 5, 6, 7]);
    assert.deepEqual(auroraInitialGlPrograms({ preset: "dipole" }), [2, 3, 4, 5, 6, 7]);
    assert.deepEqual(auroraDeferredGlPrograms({ preset: "dipole" }), []);
    assert.deepEqual(auroraInitialGlPrograms(undefined), [3, 4, 5, 6, 7]);
  });

  // Verifies auroraExecutorOptions wires scoped shader lists, verifyShaders false, prewarmKeys callback, and eagerPrograms.
  it("builds scoped pickExecutor options for aurora boot", () => {
    const opts = auroraExecutorOptions({ preset: "sar" });
    assert.equal(opts.verifyShaders, false);
    assert.deepEqual(opts.webglAttributes, { antialias: true, preserveDrawingBuffer: true });
    assert.equal(opts.wgslShaderNames, AURORA_WGSL_SHADERS);
    assert.equal(opts.glShaderNames, AURORA_GL_SHADERS);
    assert.deepEqual(opts.eagerPrograms, [3, 4, 5, 6, 7]);
    assert.deepEqual(opts.prewarmKeys("bgra8unorm"), auroraPrewarmKeys("bgra8unorm", { preset: "sar" }));
  });

  // Verifies scheduleDeferredPrewarm handles WebGPU prewarm, WebGL2 async program compile, errors, and null/noop executors.
  it("warms deferred pipelines on WebGPU and WebGL2 and handles no-op or error cases", async () => {
    assert.equal(await scheduleDeferredPrewarm(null, { preset: "quiet" }), false);
    assert.equal(await scheduleDeferredPrewarm({ backend: "webgpu" }, { preset: "quiet" }), false);

    const warmedWebgpu = [];
    const okWgpu = await scheduleDeferredPrewarm(
      {
        backend: "webgpu",
        prewarmPipelines: async (keys) => warmedWebgpu.push(...keys),
      },
      { preset: "quiet" },
    );
    assert.equal(okWgpu, true);
    assert.deepEqual(warmedWebgpu, ["2:rgba16float:2:1:2:1:0:0"]);

    const compiledGl = [];
    const okGl = await scheduleDeferredPrewarm(
      {
        backend: "webgl2",
        programs: {},
        ensureProgramAsync: async (id) => compiledGl.push(id),
      },
      { preset: "quiet" },
    );
    assert.equal(okGl, true);
    assert.deepEqual(compiledGl, [2]);

    // Already compiled program is skipped; dipole has no deferred WebGL2 programs.
    compiledGl.length = 0;
    assert.equal(
      await scheduleDeferredPrewarm(
        {
          backend: "webgl2",
          programs: { 2: {} },
          ensureProgramAsync: async (id) => compiledGl.push(id),
        },
        { preset: "quiet" },
      ),
      true,
    );
    assert.deepEqual(compiledGl, []);
    assert.equal(
      await scheduleDeferredPrewarm(
        {
          backend: "webgl2",
          programs: {},
          ensureProgramAsync: async (id) => compiledGl.push(id),
        },
        { preset: "dipole" },
      ),
      false,
    );

    // Async WebGL2 compilation error returns false cleanly without throwing.
    assert.equal(
      await scheduleDeferredPrewarm(
        {
          backend: "webgl2",
          programs: {},
          ensureProgramAsync: async () => {
            throw new Error("context lost");
          },
        },
        { preset: "quiet" },
      ),
      false,
    );
  });
});
