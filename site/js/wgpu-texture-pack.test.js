import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  alignBufferBytes,
  buildDefaultLightmapUvs,
  buildDefaultSurface,
  float32ToHalf,
  generateMipChain,
  mipCountFor,
  packRgba16f,
} from "./wgpu-texture-pack.js";

describe("float32ToHalf and packRgba16f", () => {
  // Verifies IEEE-754 binary16 encoding for zero, one, negative numbers, small values, and infinity.
  it("encodes exact IEEE-754 float16 bit patterns for key edge values", () => {
    assert.equal(float32ToHalf(0.0), 0x0000);
    assert.equal(float32ToHalf(-0.0), 0x8000);
    assert.equal(float32ToHalf(1.0), 0x3c00);
    assert.equal(float32ToHalf(-2.0), 0xc000);
    assert.equal(float32ToHalf(0.5), 0x3800);
    assert.equal(float32ToHalf(65504.0), 0x7bff);
    assert.equal(float32ToHalf(100000.0), 0x7c00);
    assert.equal(float32ToHalf(Infinity), 0x7c00);
    assert.equal(float32ToHalf(-Infinity), 0xfc00);
    assert.ok((float32ToHalf(NaN) & 0x7c00) === 0x7c00 && (float32ToHalf(NaN) & 0x03ff) !== 0);
  });

  // Verifies packRgba16f converts a Float32Array into matching Uint16Array half-float lanes.
  it("packs Float32Array texels into Uint16Array half-float array", () => {
    const packed = packRgba16f(new Float32Array([0, 1, 0.5, -2]));
    assert.ok(packed instanceof Uint16Array);
    assert.deepEqual(Array.from(packed), [0x0000, 0x3c00, 0x3800, 0xc000]);
  });
});

describe("generateMipChain and mipCountFor", () => {
  // Verifies mipCountFor computes exact mip counts for square and rectangular dimensions.
  it("computes mip counts for square and non-square sizes", () => {
    assert.equal(mipCountFor(1, 1), 1);
    assert.equal(mipCountFor(4, 4), 3);
    assert.equal(mipCountFor(8, 2), 4);
  });

  // Verifies linear and sRGB mip chain generation produces expected downsampled levels.
  it("builds linear and sRGB mip chains down to 1x1", () => {
    const linearPixels = new Uint8Array([
      0, 100, 200, 255, 255, 100, 200, 255,
      0, 100, 200, 255, 255, 100, 200, 255,
    ]);
    const linMips = generateMipChain(2, 2, linearPixels, false);
    assert.equal(linMips.length, 2);
    assert.equal(linMips[1].width, 1);
    assert.equal(linMips[1].height, 1);
    assert.equal(linMips[1].data[0], 128);
    assert.equal(linMips[1].data[1], 100);

    // sRGB average of 0 and 255 is sqrt-like (~188), brighter than linear 128.
    const srgbMips = generateMipChain(2, 2, linearPixels, true);
    assert.ok(srgbMips[1].data[0] > 180 && srgbMips[1].data[0] < 195);
    assert.equal(srgbMips[1].data[3], 255);
  });
});

describe("default vertex attributes and buffer alignment", () => {
  // Verifies buildDefaultSurface, buildDefaultLightmapUvs, and alignBufferBytes produce exact layouts.
  it("builds default surface tangent and lightmap UV buffers with 4-byte alignment", () => {
    const surf = buildDefaultSurface(2);
    assert.deepEqual(Array.from(surf), [0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1]);
    const lm = buildDefaultLightmapUvs(2);
    assert.deepEqual(Array.from(lm), [-1, -1, -1, -1]);
    assert.equal(alignBufferBytes(0), 4);
    assert.equal(alignBufferBytes(5), 8);
    assert.equal(alignBufferBytes(16), 16);
  });
});
