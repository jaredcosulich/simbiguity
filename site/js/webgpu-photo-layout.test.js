// Unit tests for site/js/webgpu-photo-layout.js: WGPT header decoding, LUT
// packing, camera meta decoding, Params uniform layout, hardware adapter probe,
// and shared 2D canvas RGBA presentation.

import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  CAMERA_UNIFORM_FLOATS,
  PARAMS_BYTE_LENGTH,
  SCENE_BIN_MAGIC,
  SCENE_BIN_VERSION,
  align4,
  buildParamsUniformBuffer,
  cameraMetaFromArray,
  combineLutSections,
  formatAdapterInfo,
  parseSceneBinHeader,
  presentRgbaToCanvas,
  supportsHardwareWebGpu,
  toUint8Array,
} from "./webgpu-photo-layout.js";

function makeSyntheticSceneBin({ spectralMode = 1, fixedLambdaNm = 589.3 } = {}) {
  const bvhOff = 96;
  const triOff = 128;
  const matOff = 240;
  const lightOff = 368;
  const areaOff = 448;
  const fresnelOff = 512;
  const essOff = 528;
  const iesOff = 544;
  const spectralOff = 560;
  const totalBytes = 576;

  const buf = new ArrayBuffer(totalBytes);
  const hdr = new Uint32Array(buf, 0, 24);
  const fBits = new DataView(new ArrayBuffer(4));
  fBits.setFloat32(0, fixedLambdaNm, true);
  hdr[0] = SCENE_BIN_MAGIC;
  hdr[1] = SCENE_BIN_VERSION;
  hdr[2] = 5;
  hdr[3] = 11;
  hdr[4] = 4;
  hdr[5] = 2;
  hdr[6] = 1;
  hdr[7] = 1;
  hdr[8] = 4;
  hdr[9] = 1;
  hdr[10] = bvhOff;
  hdr[11] = triOff;
  hdr[12] = matOff;
  hdr[13] = lightOff;
  hdr[14] = areaOff;
  hdr[15] = fresnelOff;
  hdr[16] = essOff;
  hdr[17] = iesOff;
  hdr[18] = totalBytes;
  hdr[19] = spectralOff;
  hdr[20] = spectralMode;
  hdr[21] = fBits.getUint32(0, true);
  hdr[22] = 0;
  hdr[23] = 0;

  const f32 = new Float32Array(buf);
  f32[fresnelOff / 4] = 0.25;
  f32[essOff / 4] = 0.5;
  f32[iesOff / 4] = 0.75;
  f32[spectralOff / 4] = 1.25;
  return buf;
}

describe("webgpu-photo-layout helpers", () => {
  // Verifies toUint8Array normalizes Uint8Array, typed array views, ArrayBuffer, and null inputs.
  it("normalizes buffer views and rejects non-buffer inputs in toUint8Array", () => {
    const ab = new ArrayBuffer(8);
    const u8 = new Uint8Array(ab);
    u8[4] = 99;
    assert.strictEqual(toUint8Array(u8), u8);
    const sliceView = new Uint32Array(ab, 4, 1);
    const converted = toUint8Array(sliceView);
    assert.equal(converted.byteLength, 4);
    assert.equal(converted[0], 99);
    assert.equal(toUint8Array(ab).byteLength, 8);
    assert.equal(toUint8Array(null), null);
    assert.equal(toUint8Array("not-a-buffer"), null);
  });

  // Verifies align4 enforces minimum 16-byte WebGPU storage alignment and 4-byte rounding.
  it("rounds buffer sizes up to 4-byte multiples with a 16-byte floor", () => {
    assert.equal(align4(0), 16);
    assert.equal(align4(1), 16);
    assert.equal(align4(16), 16);
    assert.equal(align4(17), 20);
    assert.equal(align4(20), 20);
    assert.equal(align4(23), 24);
  });

  // Verifies parseSceneBinHeader decodes valid WGPT headers and throws on short, bad magic, bad version, or truncated buffers.
  it("decodes valid WGPT headers and rejects malformed scene buffers", () => {
    const valid = makeSyntheticSceneBin();
    const h = parseSceneBinHeader(valid);
    assert.equal(h.bvhNodeCount, 5);
    assert.equal(h.triCount, 11);
    assert.equal(h.matCount, 4);
    assert.equal(h.lightCount, 2);
    assert.equal(h.areaLightCount, 1);
    assert.equal(h.totalBytes, 576);
    assert.equal(h.spectralOff, 560);
    assert.equal(h.spectralMode, 1);
    assert.ok(h.fixedLambdaBits !== 0);

    assert.throws(() => parseSceneBinHeader(null), /too short/);
    assert.throws(() => parseSceneBinHeader(new ArrayBuffer(40)), /too short/);

    const badMagic = valid.slice(0);
    new Uint32Array(badMagic, 0, 1)[0] = 0xdeadbeef;
    assert.throws(() => parseSceneBinHeader(badMagic), /Invalid WGPT scene magic/);

    const badVersion = valid.slice(0);
    new Uint32Array(badVersion, 0, 2)[1] = 7;
    assert.throws(() => parseSceneBinHeader(badVersion), /Unsupported WGPT scene version/);

    assert.throws(() => parseSceneBinHeader(valid.slice(0, 160)), /Truncated WGPT scene/);
  });

  // Verifies combineLutSections merges ess, fresnel, and ies slices into one buffer with exact f32 offsets.
  it("combines ess fresnel and ies LUT slices with exact float offsets", () => {
    const buf = makeSyntheticSceneBin();
    const header = parseSceneBinHeader(buf);
    const luts = combineLutSections(new Uint8Array(buf), header);
    assert.equal(luts.essOffF32, 0);
    assert.equal(luts.fresnelOffF32, 4);
    assert.equal(luts.iesOffF32, 8);
    assert.equal(luts.spectralOffF32, 12);
    const vals = new Float32Array(luts.bytes.buffer, luts.bytes.byteOffset, luts.bytes.byteLength / 4);
    assert.equal(vals[luts.essOffF32], 0.5);
    assert.equal(vals[luts.fresnelOffF32], 0.25);
    assert.equal(vals[luts.iesOffF32], 0.75);
    assert.equal(vals[luts.spectralOffF32], 1.25);
  });

  // Verifies cameraMetaFromArray unpacks 28 floats and rejects missing or short arrays.
  it("decodes 28-float trace camera blocks and throws on short arrays", () => {
    const arr = new Float32Array(CAMERA_UNIFORM_FLOATS);
    arr.set([1, 2, 3, 0.5, 0, 0, -1, 10.5, 0.2, 0.3, 0.4, 0], 0);
    for (let i = 0; i < 16; i++) arr[12 + i] = i + 1;
    const meta = cameraMetaFromArray(arr);
    assert.deepEqual(meta.eye, [1, 2, 3]);
    assert.equal(meta.exposureScale, 0.5);
    assert.deepEqual(meta.fallbackDir, [0, 0, -1]);
    assert.equal(meta.ev100, 10.5);
    assert.deepEqual(meta.sky, [arr[8], arr[9], arr[10]]);
    assert.equal(meta.invVp.length, 16);
    assert.equal(meta.invVp[0], 1);
    assert.equal(meta.invVp[15], 16);

    assert.throws(() => cameraMetaFromArray(null), RangeError);
    assert.throws(() => cameraMetaFromArray(new Float32Array(12)), RangeError);
  });

  // Verifies buildParamsUniformBuffer packs the 160-byte WGSL uniform layout including firefly indirect cap.
  it("packs 160-byte Params uniform buffer with counts exposure cap and invVp", () => {
    const buf = makeSyntheticSceneBin();
    const header = parseSceneBinHeader(buf);
    const luts = combineLutSections(buf, header);
    const meta = {
      eye: [1.5, 2.5, 3.5],
      fallbackDir: [0, 0, -1],
      exposureScale: 0.25,
      ev100: 12.0,
      sky: [0.1, 0.2, 0.3],
      invVp: Array.from({ length: 16 }, (_, i) => i + 1),
    };
    const { raw, u32, f32 } = buildParamsUniformBuffer({
      width: 64,
      height: 40,
      passIndex: 3,
      seed: 99,
      header,
      meta,
      lutOffsets: luts,
    });
    assert.equal(raw.byteLength, PARAMS_BYTE_LENGTH);
    assert.equal(u32[0], 64);
    assert.equal(u32[1], 40);
    assert.equal(u32[2], 3);
    assert.equal(u32[3], 99);
    assert.equal(u32[4], header.triCount);
    assert.equal(u32[5], header.bvhNodeCount);
    assert.equal(u32[8], luts.essOffF32);
    assert.equal(u32[9], luts.fresnelOffF32);
    assert.equal(u32[10], luts.iesOffF32);
    assert.equal(f32[12], 1.5);
    assert.equal(f32[15], 0.25);
    assert.equal(f32[23], 24.0);
    assert.equal(f32[24], 1);
    assert.equal(f32[39], 16);
    assert.equal(u32[40], luts.spectralOffF32);
    assert.equal(u32[41], header.spectralMode);
    assert.equal(u32[42], header.fixedLambdaBits);
    assert.equal(u32[43], 0);
  });

  // Verifies formatAdapterInfo handles null adapters and normalizes missing string fields.
  it("normalizes adapter info safely for null empty and populated adapters", () => {
    assert.equal(formatAdapterInfo(null), null);
    assert.equal(formatAdapterInfo({}), null);
    assert.deepEqual(
      formatAdapterInfo({
        info: { vendor: "apple", description: "Apple M2 Pro", isFallbackAdapter: false },
      }),
      {
        vendor: "apple",
        architecture: "",
        device: "",
        description: "Apple M2 Pro",
        isFallbackAdapter: false,
      },
    );
  });

  // Verifies supportsHardwareWebGpu rejects missing gpu, null adapters, request errors, and fallback adapters unless allowFallback is true.
  it("enforces hardware-only policy in supportsHardwareWebGpu across adapter cases", async () => {
    const missing = await supportsHardwareWebGpu({ gpu: null });
    assert.equal(missing.supported, false);
    assert.match(missing.reason, /navigator\.gpu/);

    const errProbe = await supportsHardwareWebGpu({
      gpu: { async requestAdapter() { throw new Error("blocked"); } },
    });
    assert.equal(errProbe.supported, false);
    assert.match(errProbe.reason, /blocked/);

    const nullAdapter = await supportsHardwareWebGpu({
      gpu: { async requestAdapter() { return null; } },
    });
    assert.equal(nullAdapter.supported, false);

    const swGpu = {
      async requestAdapter() {
        return {
          info: { vendor: "google", architecture: "swiftshader", description: "SwiftShader", isFallbackAdapter: true },
          features: new Set(["timestamp-query"]),
        };
      },
    };
    const rejectedSw = await supportsHardwareWebGpu({ gpu: swGpu });
    assert.equal(rejectedSw.supported, false);
    assert.match(rejectedSw.reason, /Software fallback/);

    const allowedSw = await supportsHardwareWebGpu({ gpu: swGpu, allowFallback: true });
    assert.equal(allowedSw.supported, true);
    assert.equal(allowedSw.hasTimestampQuery, true);

    const hwGpu = {
      async requestAdapter() {
        return {
          info: { vendor: "nvidia", description: "RTX 3060", isFallbackAdapter: false },
          features: new Set(),
        };
      },
    };
    const hw = await supportsHardwareWebGpu({ gpu: hwGpu });
    assert.equal(hw.supported, true);
    assert.equal(hw.hasTimestampQuery, false);
    assert.equal(hw.adapterInfo.description, "RTX 3060");
  });

  // Verifies presentRgbaToCanvas resizes canvas dimensions and writes image data via canvas or 2D context.
  it("presents RGBA pixels to a canvas or 2D context and resizes mismatched canvases", () => {
    const drawn = [];
    const canvas = {
      width: 1,
      height: 1,
      getContext(kind) {
        assert.equal(kind, "2d");
        return {
          canvas,
          putImageData(img, x, y) {
            drawn.push({ img, x, y });
          },
        };
      },
    };
    const pixels = new Uint8ClampedArray(4 * 2 * 4).fill(200);
    const ret = presentRgbaToCanvas(canvas, pixels, 4, 2);
    assert.strictEqual(ret, pixels);
    assert.equal(canvas.width, 4);
    assert.equal(canvas.height, 2);
    assert.equal(drawn.length, 1);
    assert.equal(drawn[0].img.width, 4);
    assert.equal(drawn[0].img.height, 2);
    assert.equal(presentRgbaToCanvas(null, pixels, 4, 2), pixels);
  });
});
