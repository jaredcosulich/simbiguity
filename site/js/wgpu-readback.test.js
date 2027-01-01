import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  LUM_REDUCE_TARGET_ID,
  ensureCanvasSnapTexture,
  readWgpuCanvasRgba,
  readWgpuLuminanceReduction,
  readWgpuPreTonemapHdr,
} from "./wgpu-readback.js";

function installGpuBits() {
  globalThis.GPUBufferUsage = { MAP_READ: 0x0001, COPY_DST: 0x0008 };
  globalThis.GPUTextureUsage = { COPY_SRC: 0x01, COPY_DST: 0x02 };
  globalThis.GPUMapMode = { READ: 1 };
}

function makeReadbackDevice(mappedBytes) {
  installGpuBits();
  let destroyedTextures = 0;
  let destroyedBuffers = 0;
  const device = {
    queue: { submit() {} },
    createTexture(desc) {
      return {
        desc,
        destroy() { destroyedTextures += 1; },
      };
    },
    createBuffer(desc) {
      const raw = new Uint8Array(desc.size);
      raw.set(mappedBytes.subarray(0, Math.min(mappedBytes.byteLength, raw.byteLength)));
      return {
        desc,
        async mapAsync() {},
        getMappedRange() { return raw.buffer; },
        unmap() {},
        destroy() { destroyedBuffers += 1; },
      };
    },
    createCommandEncoder() {
      return {
        copyTextureToBuffer() {},
        finish() { return {}; },
      };
    },
  };
  return {
    device,
    counts: () => ({ destroyedTextures, destroyedBuffers }),
  };
}

describe("ensureCanvasSnapTexture", () => {
  // Verifies snapshot texture is cached for identical dimensions and recreated on resize.
  it("reuses matching snapshot textures and reallocates when canvas resizes", () => {
    const { device, counts } = makeReadbackDevice(new Uint8Array(256));
    const exec = { device, format: "bgra8unorm", canvasSnapTex: null, canvasSnapW: 0, canvasSnapH: 0 };
    const t1 = ensureCanvasSnapTexture(exec, 32, 16);
    const t2 = ensureCanvasSnapTexture(exec, 32, 16);
    assert.equal(t1, t2);
    assert.equal(counts().destroyedTextures, 0);

    const t3 = ensureCanvasSnapTexture(exec, 64, 32);
    assert.notEqual(t3, t1);
    assert.equal(counts().destroyedTextures, 1);
    assert.equal(exec.canvasSnapW, 64);
    assert.equal(exec.canvasSnapH, 32);
  });
});

describe("readWgpuPreTonemapHdr and readWgpuCanvasRgba", () => {
  // Verifies pre-tonemap HDR readback decodes IEEE-754 float16 texels (1.0, 0.5, 0.0, subnormal) into linear RGB floats.
  it("decodes rgba16float pre-tonemap HDR targets into linear RGB Float32Array", async () => {
    const row = new Uint16Array(128);
    // Pixel (0,0): R=1.0 (0x3c00), G=0.5 (0x3800), B=0.0 (0x0000), A=1.0
    row[0] = 0x3c00;
    row[1] = 0x3800;
    row[2] = 0x0000;
    row[3] = 0x3c00;
    // Pixel (1,0): R=-2.0 (0xc000), G=2^-14/1024 subnormal (0x0001), B=2.0 (0x4000)
    row[4] = 0xc000;
    row[5] = 0x0001;
    row[6] = 0x4000;
    row[7] = 0x3c00;
    const { device, counts } = makeReadbackDevice(new Uint8Array(row.buffer));
    const exec = {
      device,
      lastPreTonemapTargetId: 5,
      targets: new Map([[5, { width: 2, height: 1, textures: [{}] }]]),
    };
    const hdr = await readWgpuPreTonemapHdr(exec);
    assert.equal(hdr.width, 2);
    assert.equal(hdr.height, 1);
    assert.ok(Math.abs(hdr.rgb[0] - 1.0) < 1e-6);
    assert.ok(Math.abs(hdr.rgb[1] - 0.5) < 1e-6);
    assert.equal(hdr.rgb[2], 0.0);
    assert.ok(Math.abs(hdr.rgb[3] + 2.0) < 1e-6);
    assert.ok(hdr.rgb[4] > 0 && hdr.rgb[4] < 1e-6);
    assert.ok(Math.abs(hdr.rgb[5] - 2.0) < 1e-6);
    assert.equal(counts().destroyedBuffers, 1);

    exec.lastPreTonemapTargetId = null;
    assert.equal(await readWgpuPreTonemapHdr(exec), null);
    const explicit = await readWgpuPreTonemapHdr(exec, 5);
    assert.equal(explicit.width, 2);
    assert.ok(Math.abs(explicit.rgb[0] - 1.0) < 1e-6);
  });

  // Verifies canvas RGBA readback swizzles bgra8unorm into RGBA8 and passes rgba8unorm through unchanged.
  it("swizzles bgra8unorm canvas readbacks into RGBA8 and preserves rgba8unorm", async () => {
    const raw = new Uint8Array(256);
    raw.set([10, 20, 30, 255, 40, 50, 60, 200], 0);
    const bgraEnv = makeReadbackDevice(raw);
    const bgraOut = await readWgpuCanvasRgba({
      device: bgraEnv.device,
      format: "bgra8unorm",
      canvasSnapTex: {},
      canvasSnapW: 2,
      canvasSnapH: 1,
    });
    assert.deepEqual([...bgraOut.rgba], [30, 20, 10, 255, 60, 50, 40, 200]);

    const rgbaEnv = makeReadbackDevice(raw);
    const rgbaOut = await readWgpuCanvasRgba({
      device: rgbaEnv.device,
      format: "rgba8unorm",
      canvas: { width: 2, height: 1 },
      context: { getCurrentTexture: () => ({}) },
    });
    assert.deepEqual([...rgbaOut.rgba], [10, 20, 30, 255, 40, 50, 60, 200]);
  });

  // Verifies readWgpuLuminanceReduction schedules one non-blocking async readback at a time and caches the latest RGB frame.
  it("schedules non-blocking luminance reduction readbacks and caches latest frame", async () => {
    const row = new Uint16Array(128);
    row[0] = 0x3c00; // R = 1.0
    row[1] = 0x3800; // G = 0.5
    row[2] = 0x4000; // B = 2.0
    row[3] = 0x3c00;
    const { device, counts } = makeReadbackDevice(new Uint8Array(row.buffer));
    const exec = {
      device,
      targets: new Map(),
    };
    assert.equal(readWgpuLuminanceReduction(exec), null);
    assert.equal(counts().destroyedBuffers, 0);

    exec.targets.set(LUM_REDUCE_TARGET_ID, { width: 1, height: 1, textures: [{}] });
    assert.equal(readWgpuLuminanceReduction(exec), null);
    assert.equal(exec._lumReadPending, true);
    // Calling again while pending must not schedule an overlapping readback.
    assert.equal(readWgpuLuminanceReduction(exec), null);

    await new Promise((r) => setTimeout(r, 0));
    assert.equal(exec._lumReadPending, false);
    const cached = readWgpuLuminanceReduction(exec);
    assert.equal(cached.targetId, LUM_REDUCE_TARGET_ID);
    assert.equal(cached.width, 1);
    assert.equal(cached.height, 1);
    assert.ok(Math.abs(cached.rgb[0] - 1.0) < 1e-6);
    assert.ok(Math.abs(cached.rgb[1] - 0.5) < 1e-6);
    assert.ok(Math.abs(cached.rgb[2] - 2.0) < 1e-6);
    await new Promise((r) => setTimeout(r, 0));
  });
});
