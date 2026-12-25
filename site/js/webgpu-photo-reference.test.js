// Unit tests for site/js/webgpu-photo-reference.js and WebGpuPhotoExecutor
// reference mode (float HDR readback, SBF3 float-image roundtrip, fixed-seed
// full-resolution reference orchestration).

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  FLOAT_IMAGE_MAGIC,
  REFERENCE_HEIGHT,
  REFERENCE_SAMPLES,
  REFERENCE_WIDTH,
  SCENE_BIN_MAGIC,
  SCENE_BIN_VERSION,
  WebGpuPhotoExecutor,
  accumToLinearRgb,
  decodeFloatImage,
  encodeFloatImage,
  renderReferenceFrame,
} from "./webgpu-photo.js";
import { readAccumFloatImage } from "./webgpu-photo-reference.js";

function installGpuGlobals() {
  const prevUsage = globalThis.GPUBufferUsage;
  const prevMap = globalThis.GPUMapMode;
  globalThis.GPUBufferUsage = {
    MAP_READ: 1,
    COPY_SRC: 4,
    COPY_DST: 8,
    UNIFORM: 64,
    STORAGE: 128,
    QUERY_RESOLVE: 512,
  };
  globalThis.GPUMapMode = { READ: 1 };
  return () => {
    if (prevUsage === undefined) delete globalThis.GPUBufferUsage;
    else globalThis.GPUBufferUsage = prevUsage;
    if (prevMap === undefined) delete globalThis.GPUMapMode;
    else globalThis.GPUMapMode = prevMap;
  };
}

function makeSceneBin() {
  const buf = new ArrayBuffer(576);
  const hdr = new Uint32Array(buf, 0, 24);
  hdr.set([
    SCENE_BIN_MAGIC, SCENE_BIN_VERSION, 1, 1, 1, 1, 0, 0, 4, 0,
    96, 128, 240, 368, 448, 512, 528, 544, 576, 560, 0, 0, 0, 0,
  ]);
  return new Uint8Array(buf);
}

function makeReferenceMockGpu(width, height) {
  const accumData = new Float32Array(width * height * 4);
  for (let i = 0; i < width * height; i++) {
    accumData[i * 4] = 8.0 * (i + 1);
    accumData[i * 4 + 1] = 4.0 * (i + 1);
    accumData[i * 4 + 2] = 2.0 * (i + 1);
    accumData[i * 4 + 3] = 4.0;
  }
  const rgbaData = new Uint8ClampedArray(width * height * 4);
  rgbaData.set([100, 150, 200, 255], 0);
  let passes = 0;

  const device = {
    lost: new Promise(() => {}),
    queue: {
      writeBuffer() {},
      submit() {},
      async onSubmittedWorkDone() {},
    },
    createShaderModule() {
      return { async getCompilationInfo() { return { messages: [] }; } };
    },
    createComputePipeline() {
      return { getBindGroupLayout() { return {}; } };
    },
    createBuffer(desc) {
      return {
        desc,
        async mapAsync() {},
        getMappedRange(off = 0, len) {
          if (desc.size === width * height * 16) {
            return accumData.buffer.slice(off, len ? off + len : undefined);
          }
          return rgbaData.buffer.slice(off, len ? off + len : undefined);
        },
        unmap() {},
        destroy() {},
      };
    },
    createBindGroup(desc) { return desc; },
    createCommandEncoder() {
      return {
        beginComputePass() {
          return {
            setPipeline() {},
            setBindGroup() {},
            dispatchWorkgroups() { passes += 1; },
            end() {},
          };
        },
        copyBufferToBuffer() {},
        finish() { return {}; },
      };
    },
    destroy() {},
  };

  return {
    passes: () => passes,
    gpu: {
      async requestAdapter() {
        return {
          info: { vendor: "test", architecture: "ref", description: "MockGPU", isFallbackAdapter: false },
          features: new Set(),
          async requestDevice() { return device; },
        };
      },
    },
  };
}

describe("WebGPU reference mode and SBF3 float image codec", () => {
  // Reference constants enforce at least 1280x720 resolution and 1024 samples per pixel.
  it("exports full-resolution reference constants meeting target floors", () => {
    assert.ok(REFERENCE_WIDTH >= 1280);
    assert.ok(REFERENCE_HEIGHT >= 720);
    assert.ok(REFERENCE_SAMPLES >= 1024);
    assert.equal(FLOAT_IMAGE_MAGIC, "SBF3");
  });

  // accumToLinearRgb normalises accumulated RGBA float sums by sample count and guards zero weight.
  it("normalises GPU accum float4 buffer into linear RGB pixels", () => {
    const accum = new Float32Array([
      10.0, 20.0, 30.0, 10.0,
      5.0, 6.0, 7.0, 0.0,
    ]);
    const rgb = accumToLinearRgb(accum, 2, 1);
    assert.equal(rgb.length, 6);
    assert.deepEqual(Array.from(rgb), [1, 2, 3, 0, 0, 0]);
  });

  // encodeFloatImage and decodeFloatImage round-trip SBF3 headers and linear HDR values and reject bad inputs.
  it("round-trips SBF3 float images and rejects truncated or corrupt buffers", () => {
    const rgb = new Float32Array([0.25, 1.5, 4.75, 0.0, 0.125, 12.5]);
    const encoded = encodeFloatImage({ width: 2, height: 1, exposureScale: 0.25, rgb });
    const decoded = decodeFloatImage(encoded);
    assert.equal(decoded.width, 2);
    assert.equal(decoded.height, 1);
    assert.equal(decoded.exposureScale, 0.25);
    assert.deepEqual(Array.from(decoded.rgb), Array.from(rgb));

    assert.throws(() => encodeFloatImage({ width: 2, height: 2, rgb: new Float32Array(3) }), /expected at least/);
    assert.throws(() => decodeFloatImage(encoded.subarray(0, 8)), /truncated/);
    const badMagic = encoded.slice();
    badMagic[0] = 65;
    assert.throws(() => decodeFloatImage(badMagic), /magic/);
    const badVer = encoded.slice();
    badVer[4] = 9;
    assert.throws(() => decodeFloatImage(badVer), /version/);
    assert.throws(() => decodeFloatImage(encoded.subarray(0, encoded.length - 4)), /mismatch/);
  });

  // WebGpuPhotoExecutor.renderReference drives fixed-seed passes and returns both float HDR and RGBA8 frames.
  it("runs fixed-seed reference mode and returns linear float HDR and RGBA8 outputs", async () => {
    const restore = installGpuGlobals();
    try {
      const mock = makeReferenceMockGpu(4, 2);
      const exec = await WebGpuPhotoExecutor.create({
        shaderCode: "@compute fn main() {}",
        gpu: mock.gpu,
      });
      const meta = {
        eye: [0, 1, 2],
        exposureScale: 0.5,
        fallbackDir: [0, 0, -1],
        ev100: 8,
        sky: [0.2, 0.3, 0.4],
        invVp: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1],
      };
      let lastCompleted = 0;
      const ref = await exec.renderReference({
        sceneBytes: makeSceneBin(),
        meta,
        width: 4,
        height: 2,
        samples: 6,
        seed: 42,
        batchSize: 4,
        onProgress: (p) => { lastCompleted = p.completed; },
      });
      assert.equal(mock.passes(), ref.samples);
      assert.equal(lastCompleted, ref.samples);
      assert.equal(ref.samples, 6);
      assert.equal(ref.seed, 42);
      assert.equal(ref.exposureScale, 0.5);
      assert.equal(ref.rgb[0], 2.0);
      assert.equal(ref.rgb[1], 1.0);
      assert.equal(ref.rgb[2], 0.5);
      assert.equal(ref.rgba[0], 100);

      const adapter = await mock.gpu.requestAdapter();
      const mockDev = await adapter.requestDevice();
      const directFloat = await readAccumFloatImage(mockDev, { accumBuf: {} }, 4, 2, 0.5);
      assert.equal(directFloat.width, 4);
      assert.equal(directFloat.height, 2);
      assert.equal(directFloat.exposureScale, 0.5);
      assert.equal(directFloat.rgb[0], 2.0);

      const round = decodeFloatImage(ref.floatBytes);
      assert.equal(round.width, 4);
      assert.equal(round.height, 2);
      assert.equal(round.rgb[0], 2.0);

      await assert.rejects(() => renderReferenceFrame(null, {}), /requires a WebGpuPhotoExecutor/);
      exec.destroy();
    } finally {
      restore();
    }
  });
});
