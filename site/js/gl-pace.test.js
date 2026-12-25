import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  applyPaceAction,
  flushAndAwaitFence,
  glFenceDone,
  isPaceFlushTarget,
  paceCommandAction,
  paceWordAction,
} from "./gl-pace.js";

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

describe("paceCommandAction", () => {
  // Returns none when no draws are pending, no offscreen target is bound, or command is null.
  it("returns none when idle or unbound or missing command", () => {
    assert.equal(paceCommandAction({ op: "bindTarget", id: null }, 0, true), "none");
    assert.equal(paceCommandAction({ op: "bindTarget", id: null }, 500, false), "none");
    assert.equal(paceCommandAction(null, 500, true), "none");
    assert.equal(paceCommandAction({ op: "draw" }, 2000, true), "none");
  });

  // Requests a final fence when returning to the default framebuffer after offscreen draws.
  it("returns fence-final on bindTarget null with pending draws", () => {
    assert.equal(paceCommandAction({ op: "bindTarget", id: null }, 1, true), "fence-final");
  });

  // Requests a fence before the main scene pass once heavy shadow work accumulated, else a flush.
  it("paces main scene bindTarget 0 with fence above 400 draws and flush below", () => {
    assert.equal(paceCommandAction({ op: "bindTarget", id: 0 }, 399, true), "flush");
    assert.equal(paceCommandAction({ op: "bindTarget", id: 0 }, 400, true), "fence");
    assert.equal(paceCommandAction({ op: "bindTarget", id: 26 }, 500, true), "flush");
    assert.equal(paceCommandAction({ op: "bindTarget", id: 12 }, 500, true), "none");
  });

  // Splits massive multi-room shadow cube-face and cascade-layer batches at 1200 draws.
  it("returns fence on cubeFace and shadowLayer at or above 1200 draws", () => {
    assert.equal(paceCommandAction({ op: "cubeFace" }, 1199, true), "none");
    assert.equal(paceCommandAction({ op: "cubeFace" }, 1200, true), "fence");
    assert.equal(paceCommandAction({ op: "shadowLayer" }, 1200, true), "fence");
  });
});

describe("applyPaceAction", () => {
  // Dispatches fence-final, fence, flush, and none actions and reports whether it awaited a fence.
  it("awaits fences for fence actions and flushes synchronously for flush", async () => {
    let flushes = 0;
    const gl = { flush: () => { flushes += 1; } };
    assert.equal(await applyPaceAction(gl, "none"), false);
    assert.equal(flushes, 0);
    assert.equal(await applyPaceAction(gl, "flush"), false);
    assert.equal(flushes, 1);
    assert.equal(await applyPaceAction(gl, "fence"), true);
    assert.equal(flushes, 2);
    assert.equal(await applyPaceAction(gl, "fence-final"), true);
    assert.equal(flushes, 3);
  });
});

describe("paceWordAction", () => {
  // Matches paceCommandAction for screen bindTarget, main scene threshold, flush targets, and shadow thresholds.
  it("matches paceCommandAction across screen scene flush and shadow opcodes", () => {
    assert.equal(paceWordAction(16, 0xffffffff, 0, true), "none");
    assert.equal(paceWordAction(16, 0xffffffff, 500, false), "none");
    assert.equal(paceWordAction(8, 0, 2000, true), "none");
    assert.equal(paceWordAction(16, 0xffffffff, 1, true), "fence-final");
    assert.equal(paceWordAction(16, 0, 399, true), "flush");
    assert.equal(paceWordAction(16, 0, 400, true), "fence");
    assert.equal(paceWordAction(16, 26, 500, true), "flush");
    assert.equal(paceWordAction(16, 12, 500, true), "none");
    assert.equal(paceWordAction(19, 0, 1199, true), "none");
    assert.equal(paceWordAction(19, 0, 1200, true), "fence");
    assert.equal(paceWordAction(37, 0, 1200, true), "fence");
  });
});

describe("glFenceDone", () => {
  // Polls clientWaitSync once per rAF until signaled, invokes onDone with clock timestamp, and deletes the sync object.
  it("polls fenceSync per rAF until signaled and invokes onDone", () => {
    const rafs = [];
    const syncObj = { id: 42 };
    let polls = 0;
    let deleted = 0;
    let flushed = 0;
    let doneAt = null;
    const gl = {
      SYNC_GPU_COMMANDS_COMPLETE: 1,
      ALREADY_SIGNALED: 10,
      CONDITION_SATISFIED: 11,
      WAIT_FAILED: 12,
      TIMEOUT_EXPIRED: 13,
      fenceSync: () => syncObj,
      flush: () => { flushed += 1; },
      clientWaitSync: (s) => {
        assert.equal(s, syncObj);
        polls += 1;
        return polls < 2 ? 13 : 11;
      },
      deleteSync: (s) => {
        assert.equal(s, syncObj);
        deleted += 1;
      },
    };
    let clock = 25;
    glFenceDone(gl, (ts) => { doneAt = ts; }, {
      raf: (fn) => rafs.push(fn),
      now: () => clock,
    });
    assert.equal(flushed, 1);
    assert.equal(rafs.length, 1);
    rafs.shift()();
    assert.equal(doneAt, null);
    assert.equal(rafs.length, 1);
    clock = 41.5;
    rafs.shift()();
    assert.equal(doneAt, 41.5);
    assert.equal(deleted, 1);
  });

  // Falls back cleanly without fenceSync and supports cancellation and lost contexts.
  it("handles missing fenceSync cancellation and lost context safely", () => {
    const rafs = [];
    let called = 0;
    glFenceDone({ flush: () => {} }, () => { called += 1; }, {
      raf: (fn) => rafs.push(fn),
      now: () => 10,
    });
    rafs.shift()();
    assert.equal(called, 1);

    let deleted = 0;
    let doneAfterCancel = false;
    const gl = {
      SYNC_GPU_COMMANDS_COMPLETE: 1,
      ALREADY_SIGNALED: 10,
      CONDITION_SATISFIED: 11,
      WAIT_FAILED: 12,
      fenceSync: () => ({ id: 2 }),
      clientWaitSync: () => 10,
      deleteSync: () => { deleted += 1; },
    };
    const cancel = glFenceDone(gl, () => { doneAfterCancel = true; }, {
      raf: (fn) => rafs.push(fn),
      now: () => 20,
    });
    cancel();
    rafs.shift()();
    assert.equal(deleted, 1);
    assert.equal(doneAfterCancel, false);
  });
});
