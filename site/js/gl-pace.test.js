import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { flushAndAwaitFence, isPaceFlushTarget } from "./gl-pace.js";

describe("isPaceFlushTarget", () => {
  // Identifies the major offscreen pipeline stage boundaries that trigger an intermediate flush.
  it("matches major offscreen targets and ignores null or other ids", () => {
    for (const id of [0, 26, 35, 39]) assert.equal(isPaceFlushTarget(id), true);
    assert.equal(isPaceFlushTarget(null), false);
    assert.equal(isPaceFlushTarget(1), false);
    assert.equal(isPaceFlushTarget(99), false);
  });
});

describe("flushAndAwaitFence", () => {
  // Falls back to gl.flush plus a macrotask yield when fenceSync is unavailable.
  it("falls back to flush and yield when fenceSync is absent", async () => {
    let flushed = 0;
    const result = await flushAndAwaitFence({ flush: () => { flushed += 1; } });
    assert.equal(result, "fallback");
    assert.equal(flushed, 1);
  });

  // Returns fallback without calling deleteSync when fenceSync returns null.
  it("returns fallback when fenceSync yields null", async () => {
    let deleted = 0;
    const gl = {
      SYNC_GPU_COMMANDS_COMPLETE: 1,
      fenceSync: () => null,
      clientWaitSync: () => 0,
      deleteSync: () => { deleted += 1; },
    };
    assert.equal(await flushAndAwaitFence(gl), "fallback");
    assert.equal(deleted, 0);
  });

  // Polls clientWaitSync until signaled and always deletes the sync object.
  it("polls until signaled and deletes the sync object", async () => {
    const events = [];
    let polls = 0;
    const syncObj = { id: 7 };
    const gl = {
      SYNC_GPU_COMMANDS_COMPLETE: 1,
      SYNC_FLUSH_COMMANDS_BIT: 2,
      ALREADY_SIGNALED: 10,
      CONDITION_SATISFIED: 11,
      WAIT_FAILED: 12,
      TIMEOUT_EXPIRED: 13,
      fenceSync: () => { events.push("fence"); return syncObj; },
      flush: () => { events.push("flush"); },
      clientWaitSync: (s) => {
        assert.equal(s, syncObj);
        polls += 1;
        return polls < 2 ? 13 : 11;
      },
      deleteSync: (s) => { assert.equal(s, syncObj); events.push("delete"); },
    };
    const result = await flushAndAwaitFence(gl, { timeoutMs: 500, pollMs: 1 });
    assert.equal(result, "signaled");
    assert.equal(polls, 2);
    assert.deepEqual(events, ["fence", "flush", "delete"]);
  });

  // Stops polling immediately on lost context and still frees the sync object.
  it("stops on lost context and frees sync", async () => {
    let deleted = 0;
    const gl = {
      SYNC_GPU_COMMANDS_COMPLETE: 1,
      SYNC_FLUSH_COMMANDS_BIT: 2,
      ALREADY_SIGNALED: 10,
      CONDITION_SATISFIED: 11,
      WAIT_FAILED: 12,
      isContextLost: () => true,
      fenceSync: () => ({ id: 1 }),
      clientWaitSync: () => 99,
      deleteSync: () => { deleted += 1; },
    };
    assert.equal(await flushAndAwaitFence(gl, { timeoutMs: 500, pollMs: 1 }), "lost");
    assert.equal(deleted, 1);
  });

  // Caps waiting at timeoutMs and cleans up the sync handle.
  it("returns timeout when the deadline expires and deletes sync", async () => {
    let deleted = 0;
    const gl = {
      SYNC_GPU_COMMANDS_COMPLETE: 1,
      SYNC_FLUSH_COMMANDS_BIT: 2,
      ALREADY_SIGNALED: 10,
      CONDITION_SATISFIED: 11,
      WAIT_FAILED: 12,
      fenceSync: () => ({ id: 2 }),
      clientWaitSync: () => 99,
      deleteSync: () => { deleted += 1; },
    };
    assert.equal(await flushAndAwaitFence(gl, { timeoutMs: 5, pollMs: 1 }), "timeout");
    assert.equal(deleted, 1);
  });
});
