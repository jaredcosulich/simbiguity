import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  AVALANCHE_EAGER_GL_PROGRAMS,
  AVALANCHE_WGSL_SHADERS,
  avalancheExecutorOptions,
  avalanchePrewarmKeys,
} from "./startup.js";

describe("avalanche startup configuration", () => {
  // Ensures WebGPU prewarm keys cover the avalanche render passes and respect the screen format.
  it("builds scoped WebGPU prewarm keys using the provided or default screen format", () => {
    const defaultKeys = avalanchePrewarmKeys();
    assert.ok(defaultKeys.includes("4:rgba16float:4:1:0:1:1:0"));
    assert.ok(defaultKeys.includes("21:rgba16float:4:1:0:1:1:0"));
    assert.ok(defaultKeys.includes("7:bgra8unorm:1:1:0:0:0:0"));

    const rgbaKeys = avalanchePrewarmKeys("rgba8unorm");
    assert.equal(rgbaKeys.length, defaultKeys.length);
    assert.ok(rgbaKeys.includes("7:rgba8unorm:1:1:0:0:0:0"));
  });

  // Ensures avalancheExecutorOptions wires scoped WGSL shaders, eager WebGL2 programs, and prewarm keys.
  it("returns scoped executor options with frozen shader and GL program lists", () => {
    assert.ok(Object.isFrozen(AVALANCHE_WGSL_SHADERS));
    assert.ok(Object.isFrozen(AVALANCHE_EAGER_GL_PROGRAMS));
    assert.ok(AVALANCHE_WGSL_SHADERS.includes("terrain_vert.wgsl"));
    assert.ok(AVALANCHE_WGSL_SHADERS.includes("pbr.wgsl"));
    assert.ok(AVALANCHE_EAGER_GL_PROGRAMS.includes(21));

    const opts = avalancheExecutorOptions();
    assert.equal(opts.verifyShaders, false);
    assert.deepEqual(opts.webglAttributes, { antialias: true, preserveDrawingBuffer: true });
    assert.equal(opts.wgslShaderNames, AVALANCHE_WGSL_SHADERS);
    assert.equal(opts.eagerPrograms, AVALANCHE_EAGER_GL_PROGRAMS);
    assert.deepEqual(opts.prewarmKeys("rgba8unorm"), avalanchePrewarmKeys("rgba8unorm"));
  });
});
