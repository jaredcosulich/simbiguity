// Tests for handing a physics frame to the GPU, with a fake world and GPU
// plus a real box_drop WASM reproduction test.

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";

import { decodeCommands, NO_TEXTURE } from "../../js/command-decode.js";
import { loadPhysics } from "../../js/engines/physics.js";
import { drawFrame, drawFramePaced } from "./draw-frame.js";

function fakes(meshCount, { withSurface = false, textureCount = 0, useMapFallback = false, withPaced = false } = {}) {
  const log = [];
  const uploadedMeshes = new Set();
  const uploadedTextures = new Map();
  const world = {
    meshCount,
    textureCount,
    encode: (w, h) => {
      log.push(`encode ${w}x${h}`);
      return new Uint32Array([w, h]);
    },
    meshVertices: (i) => new Float32Array([i]),
    meshIndices: (i) => new Uint32Array([i]),
    ...(withSurface ? { meshSurface: (i) => (i === 0 ? new Float32Array([1, 2, 3, 4]) : null) } : {}),
    texture: (i) => ({
      id: i,
      width: 2,
      height: 2,
      pixels: new Uint8Array(16).fill(i + 1),
      srgb: i % 2 === 0,
    }),
  };
  const gpu = {
    hasMesh: (i) => uploadedMeshes.has(i),
    uploadMesh: (i, _v, _ix, surface) => {
      uploadedMeshes.add(i);
      log.push(surface ? `upload ${i} surface=${surface.length}` : `upload ${i}`);
    },
    ...(useMapFallback
      ? { textures: uploadedTextures }
      : { hasTexture: (i) => uploadedTextures.has(i) }),
    uploadTexture: (id, w, h, pixels, srgb) => {
      uploadedTextures.set(id, { w, h, pixels, srgb });
      log.push(`uploadTexture ${id} ${w}x${h} srgb=${srgb}`);
    },
    execute: (words) => log.push(`execute ${Array.from(words).join(",")}`),
    ...(withPaced
      ? {
          executePaced: async (words) => {
            await Promise.resolve();
            log.push(`executePaced ${Array.from(words).join(",")}`);
          },
        }
      : {}),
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

// draw_frame_forwards_mesh_surface_to_upload_mesh: passes surface UV/tangent
// attributes when world.meshSurface returns a buffer, and omits them when null.
test("draw_frame_forwards_mesh_surface_to_upload_mesh", () => {
  const { world, gpu, log } = fakes(2, { withSurface: true });
  drawFrame(world, gpu, { width: 8, height: 6 });
  assert.deepEqual(log, [
    "encode 8x6",
    "upload 0 surface=4",
    "upload 1",
    "execute 8,6",
  ]);
});

// draw_frame_uploads_each_procedural_texture_once_before_executing: uploads
// every procedural texture on frame 1 before execute and skips re-upload on frame 2.
test("draw_frame_uploads_each_procedural_texture_once_before_executing", () => {
  const { world, gpu, log } = fakes(1, { textureCount: 2 });
  const canvas = { width: 4, height: 3 };
  drawFrame(world, gpu, canvas);
  drawFrame(world, gpu, canvas);
  assert.deepEqual(log, [
    "encode 4x3",
    "upload 0",
    "uploadTexture 0 2x2 srgb=true",
    "uploadTexture 1 2x2 srgb=false",
    "execute 4,3",
    "encode 4x3",
    "execute 4,3",
  ]);
});

// draw_frame_falls_back_to_textures_map_when_has_texture_is_absent: callers
// whose GPU object exposes only the textures Map still upload each texture once.
test("draw_frame_falls_back_to_textures_map_when_has_texture_is_absent", () => {
  const { world, gpu, log } = fakes(0, { textureCount: 1, useMapFallback: true });
  const canvas = { width: 2, height: 2 };
  drawFrame(world, gpu, canvas);
  drawFrame(world, gpu, canvas);
  assert.deepEqual(log, [
    "encode 2x2",
    "uploadTexture 0 2x2 srgb=true",
    "execute 2,2",
    "encode 2x2",
    "execute 2,2",
  ]);
});

// draw_frame_paced_awaits_execute_paced_after_uploading_resources: async paced
// variant uploads meshes and textures once and awaits gpu.executePaced.
test("draw_frame_paced_awaits_execute_paced_after_uploading_resources", async () => {
  const { world, gpu, log } = fakes(1, { withSurface: true, textureCount: 1, withPaced: true });
  const canvas = { width: 16, height: 9 };
  await drawFramePaced(world, gpu, canvas);
  await drawFramePaced(world, gpu, canvas);
  assert.deepEqual(log, [
    "encode 16x9",
    "upload 0 surface=4",
    "uploadTexture 0 2x2 srgb=true",
    "executePaced 16,9",
    "encode 16x9",
    "executePaced 16,9",
  ]);
});

// draw_frame_paced_falls_back_to_sync_execute_when_execute_paced_is_absent:
// works transparently with executors that only implement synchronous execute.
test("draw_frame_paced_falls_back_to_sync_execute_when_execute_paced_is_absent", async () => {
  const { world, gpu, log } = fakes(1, { withPaced: false });
  await drawFramePaced(world, gpu, { width: 8, height: 6 });
  assert.deepEqual(log, ["encode 8x6", "upload 0", "execute 8,6"]);
});

// draw_frame_uploads_textures_referenced_by_box_drop_wasm: loads the real
// physics WASM bridge, encodes a box_drop frame, and verifies every texture id
// bound in the decoded command buffer was uploaded before execute.
test("draw_frame_uploads_textures_referenced_by_box_drop_wasm", async () => {
  const wasmBytes = await readFile(new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url));
  const physics = await loadPhysics(wasmBytes);
  const world = physics.World.create("box_drop");
  try {
    world.step(1 / 60);
    const uploadedMeshes = new Map();
    const uploadedTextures = new Set();
    let executed = false;
    let boundIds = [];
    const gpu = {
      hasMesh: (id) => uploadedMeshes.has(id),
      uploadMesh: (id, verts, idx, surface) => {
        assert.equal(executed, false, `mesh ${id} must be uploaded before execute`);
        uploadedMeshes.set(id, { verts, idx, surface });
      },
      hasTexture: (id) => uploadedTextures.has(id),
      uploadTexture: (id, w, h, pixels) => {
        assert.equal(executed, false, `texture ${id} must be uploaded before execute`);
        assert.ok(w > 0 && h > 0 && pixels.length === w * h * 4, `texture ${id} must carry valid RGBA8 pixels`);
        uploadedTextures.add(id);
      },
      execute: (words) => {
        executed = true;
        const cmds = decodeCommands(words);
        for (const cmd of cmds) {
          if (cmd.op === "textures") {
            for (const id of cmd.ids) {
              if (id !== NO_TEXTURE) {
                boundIds.push(id);
                assert.ok(
                  uploadedTextures.has(id),
                  `CommandBufferError: texture ${id} was never uploaded`,
                );
              }
            }
          }
        }
      },
    };

    drawFrame(world, gpu, { width: 960, height: 540 });
    assert.equal(executed, true);
    assert.ok(boundIds.length > 0, "box_drop frame must bind at least one procedural texture");
    assert.ok(uploadedMeshes.size > 0, "box_drop frame must upload meshes");
  } finally {
    world.free();
  }
});
