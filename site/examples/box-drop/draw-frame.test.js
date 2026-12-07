// Tests for handing a physics frame to the GPU, with a fake world and GPU.

import assert from "node:assert/strict";
import { test } from "node:test";

import { drawFrame } from "./draw-frame.js";

function fakes(meshCount) {
  const log = [];
  const uploaded = new Set();
  const world = {
    meshCount,
    encode: (w, h) => {
      log.push(`encode ${w}x${h}`);
      return new Uint32Array([w, h]);
    },
    meshVertices: (i) => new Float32Array([i]),
    meshIndices: (i) => new Uint32Array([i]),
  };
  const gpu = {
    hasMesh: (i) => uploaded.has(i),
    uploadMesh: (i) => {
      uploaded.add(i);
      log.push(`upload ${i}`);
    },
    execute: (words) => log.push(`execute ${Array.from(words).join(",")}`),
  };
  return { world, gpu, log };
}

// draw_frame_encodes_for_the_canvas_size_and_executes: the frame is encoded
// for the canvas's own width and height, then replayed.
test("draw_frame_encodes_for_the_canvas_size_and_executes", () => {
  const { world, gpu, log } = fakes(0);
  drawFrame(world, gpu, { width: 960, height: 540 });
  assert.deepEqual(log, ["encode 960x540", "execute 960,540"]);
});

// draw_frame_uploads_each_mesh_once: two frames over two meshes upload each
// mesh on the first frame only; the second frame just executes.
test("draw_frame_uploads_each_mesh_once", () => {
  const { world, gpu, log } = fakes(2);
  const canvas = { width: 4, height: 3 };
  drawFrame(world, gpu, canvas);
  drawFrame(world, gpu, canvas);
  assert.deepEqual(log, [
    "encode 4x3", "upload 0", "upload 1", "execute 4,3",
    "encode 4x3", "execute 4,3",
  ]);
});

// draw_frame_uploads_meshes_before_executing: the executor needs every mesh
// a frame names before it replays the frame.
test("draw_frame_uploads_meshes_before_executing", () => {
  const { world, gpu, log } = fakes(1);
  drawFrame(world, gpu, { width: 1, height: 1 });
  assert.ok(log.indexOf("upload 0") < log.indexOf("execute 1,1"));
});
