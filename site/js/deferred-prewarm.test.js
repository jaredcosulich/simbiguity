import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { runDeferredPrewarm } from "./deferred-prewarm.js";

describe("runDeferredPrewarm", () => {
  // Verifies null, unknown, or unsupported executors safely return false without invoking list thunks.
  it("returns false for null or unsupported executors without evaluating thunks", async () => {
    let called = 0;
    const thunk = () => {
      called += 1;
      return ["k"];
    };
    assert.equal(await runDeferredPrewarm(null, thunk, thunk), false);
    assert.equal(await runDeferredPrewarm(undefined, thunk, thunk), false);
    assert.equal(await runDeferredPrewarm({ backend: "unknown" }, thunk, thunk), false);
    assert.equal(await runDeferredPrewarm({ backend: "webgpu" }, thunk, thunk), false);
    assert.equal(await runDeferredPrewarm({ backend: "webgl2" }, thunk, thunk), false);
    assert.equal(called, 0);
  });

  // Verifies WebGPU executors warm non-empty pipeline keys and skip empty key arrays.
  it("warms WebGPU deferred keys from arrays or lazy thunks and skips empty lists", async () => {
    const exec = {
      backend: "webgpu",
      warmed: [],
      async prewarmPipelines(keys) {
        this.warmed.push(...keys);
      },
    };
    assert.equal(await runDeferredPrewarm(exec, [], [27]), false);
    assert.equal(await runDeferredPrewarm(exec, () => [], [27]), false);
    assert.equal(await runDeferredPrewarm(exec, () => ["27:rgba16float:1:0:0:0:0:0"], [27]), true);
    assert.deepEqual(exec.warmed, ["27:rgba16float:1:0:0:0:0:0"]);
  });

  // Verifies WebGL2 executors skip already-compiled programs, compile missing ones, and catch errors cleanly.
  it("warms uncached WebGL2 programs and returns false on compile errors", async () => {
    const exec = {
      backend: "webgl2",
      programs: { 27: { id: 27 } },
      compiled: [],
      async ensureProgramAsync(id) {
        this.compiled.push(id);
      },
    };
    assert.equal(await runDeferredPrewarm(exec, [], []), false);
    assert.equal(await runDeferredPrewarm(exec, [], () => [27, 22]), true);
    assert.deepEqual(exec.compiled, [22]);

    const failingExec = {
      backend: "webgl2",
      programs: {},
      async ensureProgramAsync() {
        throw new Error("link failed");
      },
    };
    assert.equal(await runDeferredPrewarm(failingExec, [], [27]), false);
  });
});
