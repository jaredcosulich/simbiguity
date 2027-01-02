import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  GLACIERS_EAGER_GL_PROGRAMS,
  GLACIERS_WGSL_SHADERS,
  glaciersExecutorOptions,
  glaciersPrewarmKeys,
} from "./startup.js";

describe("glaciersPrewarmKeys", () => {
  // Returns the 13 frame-0 WebGPU pipeline keys using bgra8unorm when no format is supplied.
  it("defaults screen format to bgra8unorm and returns 13 pipeline keys", () => {
    const keys = glaciersPrewarmKeys();
    assert.equal(keys.length, 13);
    assert.equal(keys[0], "21:rgba16float:4:1:0:1:1:0");
    assert.equal(keys[keys.length - 1], "7:bgra8unorm:1:1:0:0:0:0");
  });

  // Substitutes a custom swap-chain texture format into the final composite pipeline key.
  it("substitutes custom screen format in the final composite key", () => {
    const keys = glaciersPrewarmKeys("rgba8unorm");
    assert.equal(keys.length, 13);
    assert.equal(keys[keys.length - 1], "7:rgba8unorm:1:1:0:0:0:0");
    assert.equal(glaciersPrewarmKeys("").at(-1), "7:bgra8unorm:1:1:0:0:0:0");
  });
});

describe("glaciersExecutorOptions", () => {
  // Exposes scoped WGSL shader list, eager WebGL2 program IDs, and prewarm callback without glShaderNames byte drift.
  it("returns scoped WGSL list eager program IDs and prewarmKeys callback", () => {
    const opts = glaciersExecutorOptions();
    assert.deepEqual(opts.webglAttributes, { antialias: true, preserveDrawingBuffer: true });
    assert.equal(opts.verifyShaders, false);
    assert.equal(opts.wgslShaderNames, GLACIERS_WGSL_SHADERS);
    assert.equal(opts.glShaderNames, undefined);
    assert.equal(opts.eagerPrograms, GLACIERS_EAGER_GL_PROGRAMS);
    assert.equal(GLACIERS_WGSL_SHADERS.length, 16);
    assert.equal(GLACIERS_EAGER_GL_PROGRAMS.length, 13);
    assert.ok(Object.isFrozen(GLACIERS_WGSL_SHADERS));
    assert.ok(Object.isFrozen(GLACIERS_EAGER_GL_PROGRAMS));
    assert.deepEqual(opts.prewarmKeys("bgra8unorm"), glaciersPrewarmKeys("bgra8unorm"));
  });
});
