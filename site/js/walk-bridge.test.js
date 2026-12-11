import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { loadWalk, WALK_READOUT_COUNT, walkClass, walkReadoutsFromArray } from "./walk-bridge.js";

describe("loadWalk", () => {
  // Loading fetches the .wasm, instantiates it, and hands back a Walk class
  // over its exports; a negative status from the bridge becomes an error
  // carrying the message the bridge left in its memory.
  it("instantiates the bridge and reports its errors", async () => {
    const memory = { buffer: new ArrayBuffer(64) };
    new Uint8Array(memory.buffer, 0, 5).set([111, 111, 112, 115, 33]); // "oops!"
    const exports = { memory, walk_new: () => -2, walk_last_error_ptr: () => 0, walk_last_error_len: () => 5 };
    const realFetch = globalThis.fetch;
    const realInstantiate = WebAssembly.instantiate;
    const fetched = [];
    globalThis.fetch = async (url) => { fetched.push(String(url)); return { arrayBuffer: async () => new ArrayBuffer(8) }; };
    WebAssembly.instantiate = async () => ({ instance: { exports } });
    try {
      const { Walk, exports: w } = await loadWalk("pkg/simbiguity_walk_wasm.wasm");
      assert.deepEqual(fetched, ["pkg/simbiguity_walk_wasm.wasm"]);
      assert.equal(w, exports);
      assert.throws(() => new Walk(), /oops!/);
    } finally {
      globalThis.fetch = realFetch;
      WebAssembly.instantiate = realInstantiate;
    }
  });
});

describe("walkReadoutsFromArray", () => {
  // Every slot gets its name, in the order walk.rs writes them; the
  // grounded flag crosses the bridge as 1 or 0 and comes back a boolean.
  // The last four describe the loose props: how many move, how many
  // sleep, the ramp's grip on its crate and that crate's speed.
  it("names every walk readout slot", () => {
    const r = [1, 2, 3, 45, -10, 1, 1.4, -0.5, 20, 7, 3.25, 2, 23, 0.5, 0.6, 11.2, 42.5];
    assert.deepEqual(walkReadoutsFromArray(r), {
      x: 1, y: 2, z: 3, yaw: 45, pitch: -10,
      grounded: true, speed: 1.4, verticalSpeed: -0.5, slope: 20,
      target: 7, targetDistance: 3.25,
      moving: 2, asleep: 23, rampFriction: 0.5, rampCrateSpeed: 0.6,
      ev100: 11.2, adaptationLuminance: 42.5,
    });
    assert.equal(walkReadoutsFromArray(new Float64Array(WALK_READOUT_COUNT)).grounded, false);
  });

  // A short buffer means the page and the bridge disagree; it is reported
  // instead of being read as undefined.
  it("rejects a short walk readout buffer", () => {
    assert.throws(() => walkReadoutsFromArray([1, 2, 3]), /need 17 numbers, got 3/);
  });
});

/** Fake bridge exports: one walk with one 3-vertex mesh. */
function fakeExports() {
  const memory = { buffer: new ArrayBuffer(2048) };
  new Float32Array(memory.buffer, 0, 9).set([0, 1, 2, 3, 4, 5, 6, 7, 8]);
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 256, 4).set([1, 2, 3, 4]);
  new Float64Array(memory.buffer, 512, 17).set([0, 0, 5, 0, 0, 1, 0, 0, 0, 2, 4, 0, 25, 0.5, 0, 10.5, 35.0]);
  new Uint8Array(memory.buffer, 1024, 4).set([87, 97, 108, 108]); // "Wall"
  const calls = [];
  const rec = (name, ret = 0) => (...a) => { calls.push([name, ...a]); return ret; };
  const w = {
    memory,
    walk_new: rec("new", 2),
    walk_mesh_count: () => 1,
    walk_mesh_vertices_ptr: () => 0, walk_mesh_vertices_len: () => 9,
    walk_mesh_indices_ptr: () => 128, walk_mesh_indices_len: () => 3,
    walk_set_input: rec("input"),
    walk_advance: rec("advance", 3),
    walk_step_exposure: rec("stepExposure"),
    walk_look: rec("look"),
    walk_set_pose: rec("pose"),
    walk_encode: rec("encode", 4),
    walk_commands_ptr: () => 256,
    walk_readouts: () => 17, walk_readouts_ptr: () => 512,
    walk_target_label_len: () => 4, walk_target_label_ptr: () => 1024,
    walk_push: rec("push", 1),
    walk_reset_props: rec("reset"),
    walk_set_ramp_wetness: rec("wet"),
    walk_free: rec("free", -1),
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("walkClass", () => {
  // Meshes and frames are copied out of linear memory, so later wasm calls
  // that move or reuse that memory cannot change them.
  it("copies walk meshes and frames out of linear memory", () => {
    const { w } = fakeExports();
    const walk = new (walkClass(w, check, new TextDecoder()))();
    const [m] = walk.meshes();
    const frame = walk.frame(320, 200);
    new Uint32Array(w.memory.buffer, 0, 128).fill(0);
    assert.deepEqual(Array.from(m.vertices), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    assert.deepEqual(Array.from(frame), [1, 2, 3, 4]);
  });

  // Input, steps, looking and posing go to the bridge with the handle, and
  // advance reports how many fixed steps ran.
  it("forwards controls with the handle", () => {
    const { w, calls } = fakeExports();
    const walk = new (walkClass(w, check, new TextDecoder()))();
    walk.setInput(1, 0);
    assert.equal(walk.advance(1 / 20), 3);
    walk.stepExposure(0.05);
    walk.look(5, -2);
    walk.setPose(-6, 0, 3.5, 0, -10);
    assert.deepEqual(calls.slice(1), [
      ["input", 2, 1, 0], ["advance", 2, 1 / 20], ["stepExposure", 2, 0.05], ["look", 2, 5, -2], ["pose", 2, -6, 0, 3.5, 0, -10],
    ]);
  });

  // Readouts come back named and the crosshair's target as text; an error
  // status (here from free) is thrown instead of ignored.
  it("reads readouts and the target label", () => {
    const { w } = fakeExports();
    const walk = new (walkClass(w, check, new TextDecoder()))();
    assert.equal(walk.readouts().z, 5);
    assert.equal(walk.readouts().grounded, true);
    assert.equal(walk.targetLabel(), "Wall");
    assert.equal(walk.readouts().asleep, 25);
    assert.throws(() => walk.free(), /status -1/);
  });

  // The prop controls go to the bridge with the handle; push answers
  // whether something was in reach to push.
  it("pushes, resets props and wets the ramp", () => {
    const { w, calls } = fakeExports();
    const walk = new (walkClass(w, check, new TextDecoder()))();
    assert.equal(walk.push(), true);
    walk.resetProps();
    walk.setRampWetness(0.75);
    assert.deepEqual(calls.slice(1), [["push", 2], ["reset", 2], ["wet", 2, 0.75]]);
  });

  // Procedural textures are copied out of linear memory when exported, and empty otherwise.
  it("copies procedural textures out of linear memory", () => {
    const { w } = fakeExports();
    const walk = new (walkClass(w, check, new TextDecoder()))();
    assert.deepEqual(walk.textures(), []);
    new Uint8Array(w.memory.buffer, 1200, 4).set([10, 20, 30, 255]);
    w.walk_texture_count = () => 1;
    w.walk_texture_width = () => 1;
    w.walk_texture_height = () => 1;
    w.walk_texture_srgb = () => 1;
    w.walk_texture_pixels_ptr = () => 1200;
    w.walk_texture_pixels_len = () => 4;
    const [t] = walk.textures();
    assert.equal(t.id, 0);
    assert.equal(t.srgb, true);
    assert.deepEqual(Array.from(t.pixels), [10, 20, 30, 255]);
    assert.notEqual(t.pixels.buffer, w.memory.buffer);
  });
});
