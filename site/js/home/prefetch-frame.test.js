import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { scheduleFrameHostPrefetch } from "./prefetch-frame.js";

describe("scheduleFrameHostPrefetch", () => {
  // Selects the .simd.wasm URL when SIMD is preferred and fetches with low priority.
  it("prefetches simd frame module at low priority when simd is enabled", () => {
    const calls = [];
    const scheduled = scheduleFrameHostPrefetch({
      simd: true,
      baseUrl: new URL("https://example.test/pkg/simbiguity_frame_wasm.wasm"),
      scheduleFn: (fn) => fn(),
      fetchFn: (url, opts) => {
        calls.push([String(url), opts]);
        return Promise.resolve();
      },
    });
    assert.equal(scheduled, true);
    assert.deepEqual(calls, [
      ["https://example.test/pkg/simbiguity_frame_wasm.simd.wasm", { priority: "low" }],
    ]);
  });

  // Selects the scalar .wasm URL when SIMD is disabled and returns false when no fetch callback is provided.
  it("prefetches scalar frame module when simd is disabled and skips without fetchFn", () => {
    const calls = [];
    assert.equal(
      scheduleFrameHostPrefetch({
        simd: false,
        baseUrl: new URL("https://example.test/pkg/simbiguity_frame_wasm.wasm"),
        scheduleFn: (fn) => fn(),
        fetchFn: (url, opts) => {
          calls.push([String(url), opts]);
          return Promise.resolve();
        },
      }),
      true,
    );
    assert.deepEqual(calls, [
      ["https://example.test/pkg/simbiguity_frame_wasm.wasm", { priority: "low" }],
    ]);

    assert.equal(scheduleFrameHostPrefetch({ fetchFn: null }), false);
  });

  // Swallows rejected fetches so offline or blocked environments never log unhandled rejections.
  it("ignores rejected prefetch requests cleanly", async () => {
    const scheduled = scheduleFrameHostPrefetch({
      simd: true,
      baseUrl: new URL("https://example.test/pkg/simbiguity_frame_wasm.wasm"),
      scheduleFn: (fn) => fn(),
      fetchFn: () => Promise.reject(new Error("offline")),
    });
    assert.equal(scheduled, true);
    await new Promise((r) => setTimeout(r, 0));
  });
});
