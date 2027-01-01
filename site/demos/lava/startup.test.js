import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  LAVA_EAGER_GL_PROGRAMS,
  LAVA_WGSL_SHADERS,
  lavaExecutorOptions,
  lavaPrewarmKeys,
} from "./startup.js";

describe("lava startup options", () => {
  // Verifies LAVA_WGSL_SHADERS and LAVA_EAGER_GL_PROGRAMS are frozen scoped subsets matching the lava demo passes.
  it("exports frozen scoped WGSL shader and eager GL program lists", () => {
    assert.ok(Object.isFrozen(LAVA_WGSL_SHADERS));
    assert.ok(Object.isFrozen(LAVA_EAGER_GL_PROGRAMS));
    assert.equal(LAVA_WGSL_SHADERS.length, 18);
    assert.equal(LAVA_EAGER_GL_PROGRAMS.length, 15);
    assert.equal(new Set(LAVA_WGSL_SHADERS).size, 18);
    assert.equal(new Set(LAVA_EAGER_GL_PROGRAMS).size, 15);
    assert.ok(LAVA_WGSL_SHADERS.includes("terrain_vert.wgsl"));
    assert.ok(LAVA_WGSL_SHADERS.includes("pbr.wgsl"));
    assert.ok(LAVA_WGSL_SHADERS.includes("composite.wgsl"));
    assert.ok(LAVA_EAGER_GL_PROGRAMS.includes(21));
    assert.ok(LAVA_EAGER_GL_PROGRAMS.includes(7));
  });

  // Verifies lavaPrewarmKeys uses the default bgra8unorm format when omitted and honors custom surface formats.
  it("builds frame 0 WebGPU prewarm keys for default and custom surface formats", () => {
    const defKeys = lavaPrewarmKeys();
    const emptyKeys = lavaPrewarmKeys("");
    const rgbaKeys = lavaPrewarmKeys("rgba8unorm");

    assert.equal(defKeys.length, 15);
    assert.deepEqual(defKeys, emptyKeys);
    assert.ok(defKeys.includes("7:bgra8unorm:1:1:0:0:0:0"));
    assert.ok(defKeys.includes("21:rgba16float:4:1:0:1:1:0"));
    assert.ok(rgbaKeys.includes("7:rgba8unorm:1:1:0:0:0:0"));
    assert.ok(!rgbaKeys.includes("7:bgra8unorm:1:1:0:0:0:0"));
  });

  // Verifies lavaExecutorOptions disables redundant shader verification and wires the scoped WGSL, GL, and prewarm callbacks.
  it("returns scoped pickExecutor options with verifyShaders disabled", () => {
    const opts = lavaExecutorOptions();
    assert.equal(opts.verifyShaders, false);
    assert.deepEqual(opts.webglAttributes, { antialias: true, preserveDrawingBuffer: true });
    assert.equal(opts.wgslShaderNames, LAVA_WGSL_SHADERS);
    assert.equal(opts.eagerPrograms, LAVA_EAGER_GL_PROGRAMS);
    assert.deepEqual(opts.prewarmKeys("rgba8unorm"), lavaPrewarmKeys("rgba8unorm"));
    assert.deepEqual(opts.prewarmKeys(), lavaPrewarmKeys("bgra8unorm"));
  });
});
