import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { ACTION, mechanismsApi } from "./mechanisms.js";
import { PRESET } from "./state.js";

/** Fake `physics_mech_*` exports over a tiny memory, recording calls. */
function fakeExports({ fail = false } = {}) {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const bytes = new Uint8Array(memory.buffer);
  const msg = new TextEncoder().encode("invalid mechanisms handle");
  bytes.set(msg, 0);
  // One mesh: 6 floats of vertices at byte 64, 3 indices at byte 128;
  // the command buffer at byte 256.
  new Float32Array(memory.buffer, 64, 6).set([1, 2, 3, 4, 5, 6]);
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Uint32Array(memory.buffer, 256, 2).set([42, 43]);
  const calls = [];
  const readouts = [2.5, 47.1, 1, 38, -40, 12, 3, 3.27, 13.08, 25, 29.43, 0, 98.1, 12];
  return {
    calls,
    memory,
    physics_last_error_ptr: () => 0,
    physics_last_error_len: () => msg.length,
    physics_mech_new: () => (fail ? 0 : 5),
    physics_mech_frame: (h, dt) => { calls.push(["frame", h, dt]); return 2; },
    physics_mech_act: (h, a) => { calls.push(["act", h, a]); return 0; },
    physics_mech_preset: (h, p) => { calls.push(["preset", h, p]); return 0; },
    physics_mech_pause: (h, on) => { calls.push(["pause", h, on]); return 0; },
    physics_mech_idle: () => 1,
    physics_mech_mesh_count: () => 1,
    physics_mech_mesh_vertices_len: () => 6,
    physics_mech_mesh_vertices_ptr: () => 64,
    physics_mech_mesh_indices_len: () => 3,
    physics_mech_mesh_indices_ptr: () => 128,
    physics_mech_encode: () => 2,
    physics_mech_commands_ptr: () => 256,
    physics_mech_readout: (h, i) => readouts[i],
    physics_mech_free: () => -1,
  };
}

describe("mechanismsApi", () => {
  // Action and preset names become the bridge's numbers, pause becomes
  // 1 or 0, and frame passes seconds through and returns the steps run.
  it("sends actions, presets, pauses and frames to the bridge", () => {
    const w = fakeExports();
    const room = new (mechanismsApi(w))();
    room.preset("drawer-out");
    room.act("lock");
    room.pause(true);
    assert.equal(room.frame(0.016), 2);
    assert.deepEqual(w.calls, [
      ["preset", 5, PRESET["drawer-out"]],
      ["act", 5, ACTION.lock],
      ["pause", 5, 1],
      ["frame", 5, 0.016],
    ]);
    assert.equal(room.idle(10, 10), true);
  });

  // Meshes and the frame's commands are views straight onto the engine's
  // memory: no copying, just the right offsets and lengths.
  it("reads meshes and commands out of shared memory", () => {
    const room = new (mechanismsApi(fakeExports()))();
    const [mesh] = room.meshes();
    assert.equal(mesh.id, 0);
    assert.deepEqual(Array.from(mesh.vertices), [1, 2, 3, 4, 5, 6]);
    assert.deepEqual(Array.from(mesh.indices), [0, 1, 2]);
    assert.deepEqual(Array.from(room.encode(800, 600)), [42, 43]);
  });

  // Readouts come back by name, in the bridge's slot order.
  it("reads the room's readouts by name", () => {
    const room = new (mechanismsApi(fakeExports()))();
    assert.deepEqual(room.readouts(), {
      time: 2.5,
      door: 47.1,
      locked: 1,
      drawer: 38,
      lever: -40,
      lamp: 12,
      sleeping: 3,
      atwoodAccel: 3.27,
      atwoodTension: 13.08,
      sash: 25,
      sashTension: 29.43,
      sashParted: 0,
      tackleTension: 98.1,
      tackle: 12,
    });
  });

  // A negative status is the bridge refusing: it becomes an Error carrying
  // the bridge's own message, as does a room that could not be made.
  it("turns a refused room call into an error with the bridge message", () => {
    const room = new (mechanismsApi(fakeExports()))();
    assert.throws(() => room.free(), /invalid mechanisms handle/);
    assert.throws(() => new (mechanismsApi(fakeExports({ fail: true })))(), /Mechanisms error/);
  });
});
