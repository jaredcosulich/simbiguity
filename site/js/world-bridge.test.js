import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  STREAM_STAGES,
  WORLD_PLACES,
  WORLD_READOUT_COUNT,
  worldClass,
  worldReadoutsFromArray,
} from "./world-bridge.js";

describe("worldReadoutsFromArray", () => {
  // Names every slot in the exact order world.rs writes them.
  it("names every world readout slot", () => {
    const raw = [
      1.2, 42.6, -3.5,
      0.0, 1, 1.0, 28, 16807,
      14.2, 2400.0, 5, 100.0,
      12.0, 1.0,
      18.5, 4.2, 6.1, 12.0, 1.4,
      125,
    ];
    assert.deepEqual(worldReadoutsFromArray(raw), {
      eye: { x: 1.2, y: 42.6, z: -3.5 },
      inside: false,
      cellsDrawn: 1,
      outsideSeen: true,
      nodesDrawn: 28,
      clipmapVertices: 16807,
      ev100: 14.2,
      adaptationLuminance: 2400.0,
      streamStageCode: 5,
      streamStage: "done",
      streamPct: 100.0,
      hour: 12.0,
      doorOpen: true,
      stageMs: { core: 18.5, rings: 4.2, rocks: 6.1, fields: 12.0, colliders: 1.4 },
      rocksVisible: 125,
    });
  });

  // Clamps out-of-range stream stage codes into the valid STREAM_STAGES table.
  it("clamps out of range stream stage codes", () => {
    const raw = new Array(WORLD_READOUT_COUNT).fill(0);
    raw[10] = 99;
    assert.equal(worldReadoutsFromArray(raw).streamStage, STREAM_STAGES[STREAM_STAGES.length - 1]);
    raw[10] = -4;
    assert.equal(worldReadoutsFromArray(raw).streamStage, "core");
  });

  // Rejects a short readout array instead of returning undefined fields.
  it("rejects a short world readout buffer", () => {
    assert.throws(
      () => worldReadoutsFromArray(new Float64Array(WORLD_READOUT_COUNT - 1)),
      /need 20 numbers, got 19/,
    );
  });
});

function fakeWorldExports() {
  const memory = { buffer: new ArrayBuffer(2048) };
  new Float32Array(memory.buffer, 0, 6).set([1, 2, 3, 0, 1, 0]);
  new Float32Array(memory.buffer, 64, 6).set([0, 0, 1, 0, 0, 1]);
  new Uint32Array(memory.buffer, 128, 3).set([0, 1, 2]);
  new Uint8Array(memory.buffer, 256, 4).set([200, 180, 160, 255]);
  new Uint32Array(memory.buffer, 384, 4).set([10, 20, 30, 40]);
  new Float64Array(memory.buffer, 512, WORLD_READOUT_COUNT).set([
    0, 40, 1.5, 1, 1, 1, 20, 7203, 7.5, 15, 5, 100, 12, 1, 10, 2, 3, 4, 1, 40,
  ]);
  const calls = [];
  const w = {
    memory,
    render_world_new: (...a) => { calls.push(["new", ...a]); return 9; },
    render_world_mesh_count: () => 2,
    render_world_mesh_vertices_len: () => 6,
    render_world_mesh_vertices_ptr: () => 0,
    render_world_mesh_indices_len: () => 3,
    render_world_mesh_indices_ptr: () => 128,
    render_world_mesh_surface_len: (_, i) => (i === 1 ? 6 : 0),
    render_world_mesh_surface_ptr: () => 64,
    render_world_texture_count: () => 1,
    render_world_texture_width: () => 1,
    render_world_texture_height: () => 1,
    render_world_texture_srgb: () => 1,
    render_world_texture_pixels_len: () => 4,
    render_world_texture_pixels_ptr: () => 256,
    render_world_stream_step: (...a) => { calls.push(["streamStep", ...a]); return 5; },
    render_world_step: (...a) => { calls.push(["step", ...a]); return 0; },
    render_world_look: (...a) => { calls.push(["look", ...a]); return 0; },
    render_world_set_hour: (...a) => { calls.push(["setHour", ...a]); return 0; },
    render_world_set_door: (...a) => { calls.push(["setDoor", ...a]); return 0; },
    render_world_set_place: (...a) => { calls.push(["setPlace", ...a]); return 0; },
    render_world_set_pose: (...a) => { calls.push(["setPose", ...a]); return 0; },
    render_world_load_rock: (...a) => { calls.push(["loadRock", ...a]); return 0; },
    render_mem_alloc: () => 1024,
    render_mem_free: (...a) => { calls.push(["memFree", ...a]); },
    render_world_encode: (...a) => { calls.push(["encode", ...a]); return 4; },
    render_world_commands_ptr: () => 384,
    render_world_readouts: () => WORLD_READOUT_COUNT,
    render_world_readouts_ptr: () => 512,
    render_world_free: (h) => { calls.push(["free", h]); return -1; },
  };
  return { w, calls };
}

const check = (s) => {
  if (s < 0) throw new Error(`status ${s}`);
  return s;
};

describe("worldClass", () => {
  // Forwards constructor options, streaming steps, controls and place codes.
  it("forwards controls and streaming steps with place codes", () => {
    const { w, calls } = fakeWorldExports();
    const World = worldClass(w, check);
    const v = new World({ seed: 42, hour: 18.5 });
    assert.equal(v.handle, 9);
    assert.equal(v.isStreamDone(), false);
    assert.equal(v.streamStep(3.5), 5);
    assert.equal(v.isStreamDone(), true);
    v.step(1, 0, 0.016);
    v.look(0.1, -0.05);
    v.setHour(12.0);
    v.setDoor(false);
    v.setPlace("look-back");
    v.setPose(1, -5, 180, -4);
    assert.deepEqual(calls, [
      ["new", 42, 18.5],
      ["streamStep", 9, 3.5],
      ["step", 9, 1, 0, 0.016],
      ["look", 9, 0.1, -0.05],
      ["setHour", 9, 12.0],
      ["setDoor", 9, 0],
      ["setPlace", 9, WORLD_PLACES["look-back"]],
      ["setPose", 9, 1, -5, 180, -4],
    ]);
  });

  // Copies meshes, optional surface buffers, textures, frames and readouts from linear memory.
  it("copies meshes textures frames and readouts from linear memory", () => {
    const { w, calls } = fakeWorldExports();
    const v = new (worldClass(w, check))();
    const meshes = v.meshes();
    assert.equal(meshes.length, 2);
    assert.equal(meshes[0].surface, null);
    assert.equal(meshes[1].surface.length, 6);
    const textures = v.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual([...v.frame(320, 200)], [10, 20, 30, 40]);
    assert.equal(v.readouts().inside, true);
    v.loadRock(0, new Uint8Array([1, 2, 3]));
    assert.ok(calls.some((c) => c[0] === "loadRock" && c[2] === 0 && c[4] === 3));
    assert.ok(calls.some((c) => c[0] === "memFree" && c[1] === 1024 && c[2] === 3));
  });

  // Propagates non-zero bridge error codes through the check helper.
  it("propagates bridge status errors on free", () => {
    const { w } = fakeWorldExports();
    const v = new (worldClass(w, check))();
    assert.throws(() => v.free(), /status -1/);
  });
});
