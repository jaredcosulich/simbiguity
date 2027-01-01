import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { READOUT, SWITCH, hashHex, smoothApi } from "./smooth.js";

describe("hashHex", () => {
  // The 64-bit hash crosses the bridge as two exact 32-bit halves and is
  // shown as 16 hex digits, zero-padded so equal states read equal.
  it("joins the halves as sixteen hex digits", () => {
    assert.equal(hashHex(0xdeadbeef, 0x1), "deadbeef00000001");
    assert.equal(hashHex(0, 0), "0000000000000000");
    assert.equal(hashHex(0xffffffff, 0xffffffff), "ffffffffffffffff");
  });
});

/** Fake `physics_smooth_*` exports over a tiny memory, recording calls. */
function fakeExports({ fail = false } = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const bytes = new Uint8Array(memory.buffer);
  const msg = new TextEncoder().encode("bad handle");
  bytes.set(msg, 0);
  const calls = [];
  const readouts = [1.5, 90, 1, 0.25, 0.1, 0.2, 0xabcdef01, 0x23456789];
  return {
    calls,
    memory,
    physics_last_error_ptr: () => 0,
    physics_last_error_len: () => msg.length,
    physics_smooth_new: () => (fail ? 0 : 7),
    physics_smooth_frame: (h, dt) => { calls.push(["frame", h, dt]); return 1; },
    physics_smooth_set: (h, which, on) => { calls.push(["set", h, which, on]); return which > 4 ? -2 : 0; },
    physics_smooth_set_render_scale: (h, scale) => { calls.push(["scale", h, scale]); return 0; },
    physics_smooth_idle: () => 1,
    physics_smooth_readout: (h, i) => readouts[i],
    physics_smooth_free: () => -1,
  };
}

describe("smoothApi", () => {
  // Switch names map to the bridge's switch numbers and on/off to 1/0;
  // frame passes seconds through and returns the steps run.
  it("sends switches and frames to the bridge", () => {
    const w = fakeExports();
    const view = new (smoothApi(w))();
    view.set("taa", false);
    view.set("heavy", true);
    assert.equal(view.frame(0.007), 1);
    assert.deepEqual(w.calls, [
      ["set", 7, SWITCH.taa, 0],
      ["set", 7, SWITCH.heavy, 1],
      ["frame", 7, 0.007],
    ]);
    assert.equal(view.idle(10, 10), true);
  });

  // Readouts come back by name, with the hash rebuilt from its halves.
  it("reads the readouts by name", () => {
    const view = new (smoothApi(fakeExports()))();
    assert.deepEqual(view.readouts(), {
      time: 1.5, steps: 90, lastSteps: 1, alpha: 0.25, bob: [0.1, 0.2], hash: "abcdef0123456789",
    });
    assert.equal(Object.keys(READOUT).length, 8);
  });

  // A negative status is the bridge refusing: it becomes an Error carrying
  // the bridge's own message, as does a view that could not be made.
  it("turns failures into errors with the bridge message", () => {
    const view = new (smoothApi(fakeExports()))();
    assert.throws(() => view.free(), /bad handle/);
    assert.throws(() => new (smoothApi(fakeExports({ fail: true })))(), /Smoothness error: bad handle/);
  });

  // Forwards setRenderScale to physics_smooth_set_render_scale and skips cleanly when unavailable.
  it("forwards render scale override to the physics wasm bridge", () => {
    const w = fakeExports();
    const view = new (smoothApi(w))();
    view.setRenderScale(0.67);
    assert.deepEqual(w.calls, [["scale", 7, 0.67]]);

    const legacy = fakeExports();
    delete legacy.physics_smooth_set_render_scale;
    const legacyView = new (smoothApi(legacy))();
    legacyView.setRenderScale(0.5);
    assert.deepEqual(legacy.calls, []);
  });

  // Forwards stepResolution, setResolutionBounds, and renderScale to physics wasm and falls back cleanly when absent.
  it("forwards dynamic resolution governor calls to the physics wasm bridge", () => {
    const w = fakeExports();
    w.physics_smooth_step_resolution = (h, cost, iv, gpu) => {
      w.calls.push(["stepRes", h, cost, iv, gpu]);
      return 0.72;
    };
    w.physics_smooth_set_resolution_bounds = (h, lo, hi) => {
      w.calls.push(["bounds", h, lo, hi]);
      return 0;
    };
    w.physics_smooth_render_scale = (h) => {
      w.calls.push(["getScale", h]);
      return 0.72;
    };
    const view = new (smoothApi(w))();
    assert.equal(view.stepResolution(26, 28, null), 0.72);
    view.setResolutionBounds(0.5, 0.9);
    assert.equal(view.renderScale(), 0.72);
    assert.deepEqual(w.calls, [
      ["stepRes", 7, 26, 28, -1],
      ["bounds", 7, 0.5, 0.9],
      ["getScale", 7],
    ]);

    const legacy = fakeExports();
    const legacyView = new (smoothApi(legacy))();
    assert.equal(legacyView.stepResolution(26, 28, 20), 1);
    legacyView.setResolutionBounds(0.5, 0.9);
    assert.equal(legacyView.renderScale(), 1);
  });
});
