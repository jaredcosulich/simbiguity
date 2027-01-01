import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { MAGIC, VERSION } from "./command-decode.js";
import {
  recordExecutor,
  replayRecording,
  wantsExecutorRecording,
} from "./executor-recorder.js";

class PrivateFieldFakeExecutor {
  #tag;
  constructor(tag) {
    this.#tag = tag;
    this.backend = "webgl2";
    this.gl = { canvas: { width: 320, height: 200 } };
    this.calls = [];
  }

  getTag() {
    return this.#tag;
  }

  supportedCompressedFormats() {
    return { bc3: true, etc2: true, astc: true };
  }

  uploadMesh(id, vertices, indices, surface = null, lightmapUvs = null, skin = null) {
    this.calls.push([
      "uploadMesh",
      id,
      [...vertices],
      [...indices],
      surface ? [...surface] : null,
      lightmapUvs ? [...lightmapUvs] : null,
      skin ? [...skin] : null,
    ]);
  }

  uploadTexture(id, width, height, pixels, srgb) {
    this.calls.push(["uploadTexture", id, width, height, [...pixels], Boolean(srgb)]);
  }

  uploadHalfFloatTexture(id, width, height, halfPixels) {
    this.calls.push(["uploadHalfFloatTexture", id, width, height, [...halfPixels]]);
  }

  uploadMipChainTexture(id, mips, srgb) {
    this.calls.push([
      "uploadMipChainTexture",
      id,
      mips.map((m) => ({ width: m.width, height: m.height, data: [...m.data] })),
      Boolean(srgb),
    ]);
  }

  uploadCompressedTexture(id, mips, formatTag, srgb) {
    this.calls.push([
      "uploadCompressedTexture",
      id,
      mips.map((m) => ({ width: m.width, height: m.height, data: [...m.data] })),
      formatTag,
      Boolean(srgb),
    ]);
  }

  uploadVolume(id, width, height, depth, data, repeat = false) {
    this.calls.push(["uploadVolume", id, width, height, depth, [...data], Boolean(repeat)]);
  }

  execute(words) {
    this.calls.push(["execute", [...words]]);
  }

  executePaced(words) {
    this.calls.push(["executePaced", [...words]]);
    return Promise.resolve();
  }
}

describe("wantsExecutorRecording", () => {
  // Recognizes truthy record query flags and rejects missing or disabled values.
  it("parses record query parameters accurately", () => {
    assert.equal(wantsExecutorRecording(""), false);
    assert.equal(wantsExecutorRecording("?embed&webgpu=0"), false);
    assert.equal(wantsExecutorRecording("?record"), true);
    assert.equal(wantsExecutorRecording("?record=1"), true);
    assert.equal(wantsExecutorRecording("?embed&record=true"), true);
    assert.equal(wantsExecutorRecording("?record=0"), false);
    assert.equal(wantsExecutorRecording("?record=false"), false);
    assert.equal(wantsExecutorRecording("?record=off"), false);
  });
});

describe("recordExecutor and replayRecording", () => {
  // Verifies recorder_replay_reproduces_calls reproduces uploads with last-write-wins and final draw words identically.
  it("recorder_replay_reproduces_calls", async () => {
    const src = new PrivateFieldFakeExecutor("private-ok");
    const proxy = recordExecutor(src);

    assert.equal(proxy.getTag(), "private-ok");
    assert.deepEqual(proxy.supportedCompressedFormats(), { bc3: false, etc2: false, astc: false });

    const verts0 = new Float32Array([1, 2, 3]);
    const idx0 = new Uint32Array([0, 1, 2]);
    proxy.uploadMesh(0, verts0, idx0);
    // Overwrite mesh 0 and mutate original buffer afterward to verify snapshot cloning.
    const verts1 = new Float32Array([4, 5, 6]);
    const surf1 = new Float32Array([0.5, 0.25]);
    const lm1 = new Float32Array([0.25, 0.75]);
    const skin1 = new Float32Array([1, 0, 0, 0, 1, 0, 0, 0]);
    proxy.uploadMesh(0, verts1, idx0, surf1, lm1, skin1);
    verts1[0] = 999;
    skin1[0] = 99;

    const pix = new Uint8Array([10, 20, 30, 255]);
    proxy.uploadTexture(1, 1, 1, pix, true);
    pix[0] = 0;

    proxy.uploadHalfFloatTexture(2, 1, 1, new Uint16Array([15360, 0, 0, 15360]));
    proxy.uploadMipChainTexture(3, [{ width: 2, height: 2, data: new Uint8Array([1, 2, 3, 4]) }], false);
    proxy.uploadCompressedTexture(4, [{ width: 4, height: 4, data: new Uint8Array([9, 8]) }], "bc3", true);
    proxy.uploadVolume(5, 2, 2, 2, new Uint8Array([7, 7, 7, 7]), true);

    const frame0 = new Uint32Array([1, 2, 3]);
    const frame1 = new Uint32Array([10, 20, 30, 40]);
    proxy.execute(frame0);
    await proxy.executePaced(frame1);
    frame1[0] = 0;

    const rec = proxy.getRecording();
    assert.equal(rec.frameCount, 2);
    assert.equal(rec.canvasWidth, 320);
    assert.equal(rec.canvasHeight, 200);
    assert.equal(rec.meshes.length, 1);
    assert.equal(rec.textures.length, 4);
    assert.equal(rec.volumes.length, 1);

    const dst = new PrivateFieldFakeExecutor("replay-target");
    replayRecording(rec, dst);

    const expected = [
      ["uploadMesh", 0, [4, 5, 6], [0, 1, 2], [0.5, 0.25], [0.25, 0.75], [1, 0, 0, 0, 1, 0, 0, 0]],
      ["uploadTexture", 1, 1, 1, [10, 20, 30, 255], true],
      ["uploadHalfFloatTexture", 2, 1, 1, [15360, 0, 0, 15360]],
      ["uploadMipChainTexture", 3, [{ width: 2, height: 2, data: [1, 2, 3, 4] }], false],
      ["uploadCompressedTexture", 4, [{ width: 4, height: 4, data: [9, 8] }], "bc3", true],
      ["uploadVolume", 5, 2, 2, 2, [7, 7, 7, 7], true],
      ["execute", [1, 2, 3]],
      ["execute", [10, 20, 30, 40]],
    ];
    let diffCount = 0;
    for (let i = 0; i < Math.max(expected.length, dst.calls.length); i++) {
      if (JSON.stringify(expected[i]) !== JSON.stringify(dst.calls[i])) diffCount += 1;
    }
    assert.equal(diffCount, 0);
  });

  // Ignores empty execute buffers and safely no-ops replayRecording on null inputs.
  it("handles empty frames and null replay inputs safely", () => {
    const src = new PrivateFieldFakeExecutor("empty");
    const proxy = recordExecutor(src);
    proxy.execute(new Uint32Array(0));
    const rec = proxy.getRecording();
    assert.equal(rec.words, null);
    assert.equal(rec.frameCount, 0);

    const dst = new PrivateFieldFakeExecutor("noop");
    replayRecording(null, dst);
    replayRecording(rec, null);
    replayRecording(rec, dst);
    assert.deepEqual(dst.calls, []);
  });

  // Preserves late frames that create render targets (opcode 15) beyond MAX_RECORDED_FRAMES so replay never drops target allocation.
  it("preserves late persistent setup frames beyond the six-frame cap", () => {
    const src = new PrivateFieldFakeExecutor("late-target");
    const proxy = recordExecutor(src);
    const drawFrame = (tag) => new Uint32Array([MAGIC, VERSION, (1 << 8) | 18, tag]);
    const createTargetFrame = new Uint32Array([MAGIC, VERSION, (4 << 8) | 15, 20, 64, 64, 1]);

    for (let i = 0; i < 6; i++) proxy.execute(drawFrame(i));
    proxy.execute(createTargetFrame);
    proxy.execute(drawFrame(99));
    proxy.execute(drawFrame(100));

    const rec = proxy.getRecording();
    assert.equal(rec.frameCount, 9);
    const hasCreateTarget20 = rec.frames.some(
      (f) => f.length >= 4 && (f[2] & 0xff) === 15 && f[3] === 20,
    );
    assert.equal(hasCreateTarget20, true, "late CreateTarget(20) frame must be preserved");
    const last = rec.frames[rec.frames.length - 1];
    assert.equal(last[3], 100, "final frame must remain the latest settled frame");
  });

  // Verifies paused probe uploads/frames are excluded from recordings and late CreateTarget frames are never overwritten.
  it("excludes paused probe traffic and preserves late CreateTarget frames", () => {
    const src = new PrivateFieldFakeExecutor("probe-and-targets");
    const proxy = recordExecutor(src);

    // Paused calls forward to the underlying executor without entering the recording.
    proxy.setRecordingPaused(true);
    proxy.uploadMesh(0x7fff0001, new Float32Array([0, 0, 0]), new Uint32Array([0]));
    proxy.execute(new Uint32Array([MAGIC, VERSION, (4 << 8) | 15, 0x7fff0001, 512, 512, 0]));
    proxy.setRecordingPaused(false);
    assert.equal(proxy.getRecording().frameCount, 0);
    assert.equal(proxy.getRecording().meshes.length, 0);
    assert.equal(src.calls.length, 2);

    // Fill the initial 5 slots with plain frames, then create render target 20 (shadow::ARRAY_TARGET)
    // on frame 6 and follow with frame 7 that reuses target 20 without recreating it.
    const plain = new Uint32Array([MAGIC, VERSION, (1 << 8) | 16, 0xffffffff]);
    const createTarget20 = new Uint32Array([MAGIC, VERSION, (4 << 8) | 15, 20, 2048, 2048, 2]);
    const bindTarget20 = new Uint32Array([MAGIC, VERSION, (2 << 8) | 20, 0, 20]);
    for (let i = 0; i < 5; i++) proxy.execute(plain);
    proxy.execute(createTarget20);
    proxy.execute(bindTarget20);

    const rec = proxy.getRecording();
    assert.equal(rec.frames.length, 7);
    assert.deepEqual([...rec.frames[5]], [...createTarget20]);
    assert.deepEqual([...rec.frames[6]], [...bindTarget20]);
  });
});
