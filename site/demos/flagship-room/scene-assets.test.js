// Unit tests for site/demos/flagship-room/scene-assets.js helpers extracted
// from site/demos/flagship-room/demo.js.

import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  advanceInitialCurtain,
  applyInitialCameraPose,
  uploadAssetsTimeSliced,
  uploadSceneAssets,
  uploadSceneMeshes,
  warmUpscalerHistory,
} from "./scene-assets.js";

function makeExecRecorder() {
  const meshes = [];
  const textures = [];
  return {
    meshes,
    textures,
    uploadMesh: (...args) => meshes.push(args),
    uploadTexture: (...args) => textures.push(args),
  };
}

describe("flagship-room scene-assets helpers", () => {
  // Uploads meshes and textures from a render scene view into the GPU executor.
  it("uploads meshes and textures via uploadSceneMeshes and uploadSceneAssets", () => {
    const exec = makeExecRecorder();
    const view = {
      meshes: () => [{ id: 0, vertices: "v", indices: "i", surface: "s", lightmapUvs: "lm" }],
      textures: () => [{ id: 1, width: 4, height: 4, pixels: "px", srgb: true }],
    };

    uploadSceneMeshes(exec, view);
    assert.deepEqual(exec.meshes, [[0, "v", "i", "s", "lm"]]);
    assert.equal(exec.textures.length, 0);

    uploadSceneAssets(exec, view);
    assert.equal(exec.meshes.length, 2);
    assert.deepEqual(exec.textures, [[1, 4, 4, "px", true]]);
  });

  // Steps the curtain in 0.05s increments only in room/reflections modes when state.t > 0.
  it("advances initial curtain only for active room modes with positive time", () => {
    const steps = [];
    const view = { step: (f, s, dt) => steps.push([f, s, dt]) };

    advanceInitialCurtain(view, { mode: "room", t: 0 });
    advanceInitialCurtain(view, { mode: "other", t: 0.2 });
    assert.equal(steps.length, 0);

    advanceInitialCurtain(view, { mode: "room", t: 0.12 });
    assert.equal(steps.length, 3);
    const total = steps.reduce((acc, [, , dt]) => acc + dt, 0);
    assert.ok(Math.abs(total - 0.12) < 1e-9);
  });

  // Walks camera displacement in fixed sub-steps and converts yaw/pitch degrees into radians.
  it("applies initial camera walk offset and yaw/pitch look angles", () => {
    const steps = [];
    const looks = [];
    const view = {
      step: (f, s, dt) => steps.push([f, s, dt]),
      look: (y, p) => looks.push([y, p]),
    };

    applyInitialCameraPose(view, { mode: "other" }, { fwd: 1, str: 0, yaw: 90, pitch: 0 });
    assert.equal(steps.length, 0);
    assert.equal(looks.length, 0);

    applyInitialCameraPose(view, { mode: "reflections" }, { fwd: 0.26, str: 0, yaw: 90, pitch: -45 });
    assert.ok(steps.length >= 2);
    assert.equal(looks.length, 1);
    assert.ok(Math.abs(looks[0][0] - Math.PI / 2) < 1e-9);
    assert.ok(Math.abs(looks[0][1] + Math.PI / 4) < 1e-9);
  });

  // Runs 16 frames when lockedScale is non-null and skips when null.
  it("warms upscaler history only when lockedScale is active", () => {
    let frames = 0;
    let done = 0;
    const exec = { execute: () => { frames++; } };
    const view = { frame: (w, h) => [w, h] };
    const canvas = { width: 320, height: 200 };

    warmUpscalerHistory(exec, view, canvas, null, () => { done++; });
    assert.equal(frames, 0);
    assert.equal(done, 0);

    warmUpscalerHistory(exec, view, canvas, 0.67, () => { done++; });
    assert.equal(frames, 16);
    assert.equal(done, 1);
  });

  // Uploads meshes and textures in time-sliced batches and yields whenever a slice exceeds budgetMs.
  it("uploads assets time-sliced and yields across budget boundaries", async () => {
    const exec = makeExecRecorder();
    let clock = 0;
    let yields = 0;
    const meshes = [
      { id: 0, vertices: "v0", indices: "i0", surface: null, lightmapUvs: null },
      { id: 1, vertices: "v1", indices: "i1", surface: null, lightmapUvs: null },
    ];
    const textures = [
      { id: 0, width: 2, height: 2, pixels: "p0", srgb: true },
      { id: 1, width: 2, height: 2, pixels: "p1", srgb: false },
    ];
    await uploadAssetsTimeSliced(exec, meshes, textures, {
      budgetMs: 10,
      nowMs: () => {
        clock += 6;
        return clock;
      },
      yieldTask: async () => { yields += 1; },
    });
    assert.equal(exec.meshes.length, 2);
    assert.equal(exec.textures.length, 2);
    assert.ok(yields >= 2);

    // Handles null or empty mesh and texture arrays without errors.
    await uploadAssetsTimeSliced(exec, null, null);
    assert.equal(exec.meshes.length, 2);
  });

  // Supports async worker views in uploadSceneMeshes, uploadSceneAssets, and warmUpscalerHistory.
  it("awaits async worker views for uploads and upscaler history warmup", async () => {
    const exec = makeExecRecorder();
    let paced = 0;
    exec.executePaced = async () => { paced += 1; };
    const asyncView = {
      isWorker: true,
      meshes: async () => [{ id: 3, vertices: "v", indices: "i", surface: null, lightmapUvs: null }],
      textures: async () => [{ id: 4, width: 1, height: 1, pixels: "p", srgb: false }],
      frame: async (w, h) => [w, h],
    };
    await uploadSceneAssets(exec, asyncView);
    assert.equal(exec.meshes.length, 1);
    assert.equal(exec.textures.length, 1);
    let done = 0;
    await warmUpscalerHistory(exec, asyncView, { width: 64, height: 40 }, 0.67, () => { done += 1; });
    assert.equal(paced, 16);
    assert.equal(done, 1);
  });
});
