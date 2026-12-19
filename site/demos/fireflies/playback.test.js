// Unit tests for site/demos/fireflies/playback.js: GPU asset sync, paced
// drawing, and worker/main-thread animation loop control.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { FramePacer } from "../../js/frame-pacer.js";
import { createFirefliesPlayback } from "./playback.js";

describe("createFirefliesPlayback", () => {
  // Syncs main-thread and worker GPU assets, executes paced frames, and drives worker live loop.
  it("syncs assets executes paced frames and runs worker and main loops", async () => {
    const uploads = { meshes: 0, textures: 0, flushed: 0, paced: 0 };
    const huds = [];
    const exec = {
      uploadMesh: () => { uploads.meshes += 1; },
      uploadTexture: () => { uploads.textures += 1; },
      executePaced: async () => { uploads.paced += 1; },
    };

    let sim = {
      isWorker: false,
      meshVersion: () => 1,
      meshes: () => [{ id: 0, vertices: new Float32Array(3), indices: new Uint32Array(3), surface: null }],
      textures: () => [{ id: 0, width: 1, height: 1, pixels: new Uint8Array(4), srgb: false }],
      frame: () => new Uint32Array([1, 2, 3]),
      readouts: () => ({ time: 0.5 }),
      advance: () => {},
    };
    const state = { play: true, t: 0 };

    const pb = createFirefliesPlayback({
      pacer: new FramePacer(),
      getSim: () => sim,
      getExec: () => exec,
      getState: () => state,
      measureCanvas: () => [640, 400],
      drawHudFromReadouts: (r) => huds.push(r),
    });

    await pb.drawFrame();
    assert.equal(uploads.meshes, 1);
    assert.equal(uploads.textures, 1);
    assert.equal(uploads.paced, 1);
    assert.equal(huds.length, 1);

    pb.resetUploads();
    pb.syncSceneResources();
    assert.equal(uploads.meshes, 2);

    // Switch to worker sim and exercise worker live loop.
    let started = false;
    let stopped = false;
    sim = {
      isWorker: true,
      flushGpuAssets: () => { uploads.flushed += 1; },
      frame: () => new Uint32Array([4, 5]),
      encode: async () => {},
      readouts: () => ({ time: 1.0 }),
      sample: () => ({ seq: 1, alpha: 1, commands: new Uint32Array([6, 7]), curr: { stepMs: 1, encodeMs: 0.5, readouts: { time: 1.25 } } }),
      startLoop: async () => { started = true; },
      stopLoop: async () => { stopped = true; },
    };

    const origRaf = globalThis.requestAnimationFrame;
    const origCancel = globalThis.cancelAnimationFrame;
    let rafCb = null;
    globalThis.requestAnimationFrame = (cb) => { rafCb = cb; return 1; };
    globalThis.cancelAnimationFrame = () => {};
    try {
      pb.startLoop();
      assert.equal(started, true);
      if (rafCb) rafCb(16);
      await new Promise((r) => setTimeout(r, 0));
      assert.ok(uploads.flushed >= 1);
      assert.equal(state.t, 1.25);
      pb.stopLoop();
      assert.equal(stopped, true);
    } finally {
      globalThis.requestAnimationFrame = origRaf;
      globalThis.cancelAnimationFrame = origCancel;
    }
  });
});
