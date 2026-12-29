import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { handsApi } from "./hands.js";
import { READOUT } from "./readouts.js";
import { PRESET } from "./state.js";

/** Fake `physics_hands_*` exports over a tiny memory, recording calls. */
function fakeExports({ fail = false } = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const msg = new TextEncoder().encode("invalid hands handle");
  new Uint8Array(memory.buffer).set(msg, 0);
  new Float32Array(memory.buffer, 64, 6).set([1, 2, 3, 4, 5, 6]);
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 256, 2).set([42, 43]);
  const calls = [];
  const rec = (name, ret = 0) => (...args) => { calls.push([name, ...args]); return ret; };
  return {
    calls,
    memory,
    physics_last_error_ptr: () => 0,
    physics_last_error_len: () => msg.length,
    physics_hands_new: () => (fail ? 0 : 3),
    physics_hands_frame: rec("frame", 2),
    physics_hands_pointer_down: rec("down", 2),
    physics_hands_pointer_move: rec("move"),
    physics_hands_pointer_up: rec("up"),
    physics_hands_push: rec("push"),
    physics_hands_tilt: rec("tilt"),
    physics_hands_precision: rec("precision"),
    physics_hands_preset: rec("preset"),
    physics_hands_pause: rec("pause"),
    physics_hands_idle: () => 1,
    physics_hands_mesh_count: () => 1,
    physics_hands_mesh_vertices_len: () => 6,
    physics_hands_mesh_vertices_ptr: () => 64,
    physics_hands_mesh_indices_len: () => 3,
    physics_hands_mesh_indices_ptr: () => 128,
    physics_hands_encode: () => 2,
    physics_hands_commands_ptr: () => 256,
    physics_hands_readout: (h, i) => i * 10,
    physics_hands_free: () => -1,
  };
}

describe("handsApi", () => {
  // Each method is one plain call on the room's handle; booleans become
  // 0/1 and preset names become their ABI numbers.
  it("forwards calls with the handle", () => {
    const w = fakeExports();
    const room = new (handsApi(w))();
    assert.equal(room.frame(0.016), 2);
    room.move(1, 2, 3, 4);
    room.up();
    room.push(0.01);
    room.tilt(0.1);
    room.precision(true);
    room.preset("drawer-out");
    room.pause(false);
    assert.deepEqual(w.calls, [
      ["frame", 3, 0.016], ["move", 3, 1, 2, 3, 4], ["up", 3], ["push", 3, 0.01], ["tilt", 3, 0.1],
      ["precision", 3, 1], ["preset", 3, PRESET["drawer-out"]], ["pause", 3, 0],
    ]);
  });

  // pointer_down answers 1 + the body (0 = nothing); the class gives the
  // body itself, or -1.
  it("turns pointer_down's answer into a body index", () => {
    const room = new (handsApi(fakeExports()))();
    assert.equal(room.down(10, 20, 800, 600), 1);
  });

  // Meshes, frames and readouts are read straight out of shared memory.
  it("reads meshes, frames and readouts from memory", () => {
    const room = new (handsApi(fakeExports()))();
    const [m] = room.meshes();
    assert.equal(m.id, 0);
    assert.deepEqual([...m.vertices], [1, 2, 3, 4, 5, 6]);
    assert.deepEqual([...m.indices], [0, 1, 2]);
    assert.deepEqual([...room.encode(64, 40)], [42, 43]);
    assert.equal(room.idle(64, 40), true);
    const r = room.readouts();
    assert.equal(r.door, READOUT.door * 10);
    assert.equal(r.boxTilt, READOUT.boxTilt * 10);
    assert.equal(r.marbleSpeed, READOUT.marbleSpeed * 10);
    assert.equal(Object.keys(r).length, 14);
  });

  // A failed status throws with the message Rust left in memory; a room
  // that could not be built throws at once.
  it("throws Rust's error message", () => {
    const room = new (handsApi(fakeExports()))();
    assert.throws(() => room.free(), /Hands error: invalid hands handle/);
    assert.throws(() => new (handsApi(fakeExports({ fail: true })))(), /Hands error/);
  });
});
