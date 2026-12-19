// wgpu-texture-pack.js — pure CPU pixel packing, IEEE-754 float16 conversion,
// sRGB-aware mipmap chain generation, and default vertex-attribute builders
// for WebGPUExecutor. Runs in Node with zero GPU dependencies.

const F32_BUF = new Float32Array(1);
const U32_VIEW = new Uint32Array(F32_BUF.buffer);

/** Converts one IEEE-754 binary32 float into an IEEE-754 binary16 bit pattern (uint16). */
export function float32ToHalf(val) {
  F32_BUF[0] = val;
  const bits = U32_VIEW[0];
  const sign = (bits >>> 16) & 0x8000;
  const exp = (bits >>> 23) & 0xff;
  const mant = bits & 0x7fffff;

  if (exp === 0xff) {
    // NaN or Inf
    return sign | 0x7c00 | (mant ? 0x0200 | (mant >>> 13) : 0);
  }
  const unbiased = exp - 127;
  if (unbiased > 15) {
    // Overflow to +/- Inf (matches GPU RGBA16F clamping behaviour)
    return sign | 0x7c00;
  }
  if (unbiased < -14) {
    // Subnormal or underflow to signed zero
    if (unbiased < -24) return sign;
    const full = mant | 0x800000;
    const shift = -14 - unbiased + 13;
    const halfMant = full >>> shift;
    const roundBit = 1 << (shift - 1);
    const rem = full & ((1 << shift) - 1);
    const roundUp = rem > roundBit || (rem === roundBit && (halfMant & 1) !== 0);
    return sign | (halfMant + (roundUp ? 1 : 0));
  }
  const halfExp = (unbiased + 15) << 10;
  const halfMant = mant >>> 13;
  const rem = mant & 0x1fff;
  const roundUp = rem > 0x1000 || (rem === 0x1000 && (halfMant & 1) !== 0);
  return sign | ((halfExp | halfMant) + (roundUp ? 1 : 0));
}

/** Converts a `Float32Array` of RGBA floats into packed IEEE-754 float16 `Uint16Array`. */
export function packRgba16f(f32) {
  const out = new Uint16Array(f32.length);
  for (let i = 0; i < f32.length; i++) {
    out[i] = float32ToHalf(f32[i]);
  }
  return out;
}

/** Number of mip levels for a `width x height` 2D texture. */
export function mipCountFor(width, height) {
  const maxDim = Math.max(1, width | 0, height | 0);
  return Math.floor(Math.log2(maxDim)) + 1;
}

const SRGB_TO_LIN = new Float32Array(256);
for (let i = 0; i < 256; i++) {
  const c = i / 255;
  SRGB_TO_LIN[i] = c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
}

function linearToSrgbByte(x) {
  const clamped = x <= 0 ? 0 : x >= 1 ? 1 : x;
  const s = clamped <= 0.0031308
    ? clamped * 12.92
    : 1.055 * Math.pow(clamped, 1 / 2.4) - 0.055;
  return Math.min(255, Math.max(0, Math.round(s * 255)));
}

/**
 * Generates the full RGBA8 mipmap chain for a `width x height` base texture.
 * When `srgb` is true, RGB channels are averaged in linear light before re-encoding.
 * @returns {Array<{ width: number, height: number, data: Uint8Array }>}
 */
export function generateMipChain(width, height, pixels, srgb) {
  const base = pixels instanceof Uint8Array
    ? pixels
    : new Uint8Array(pixels.buffer, pixels.byteOffset, pixels.byteLength);
  const levels = [{ width, height, data: base }];
  let prevW = width;
  let prevH = height;
  let prev = base;

  while (prevW > 1 || prevH > 1) {
    const nextW = Math.max(1, prevW >> 1);
    const nextH = Math.max(1, prevH >> 1);
    const next = new Uint8Array(nextW * nextH * 4);
    for (let y = 0; y < nextH; y++) {
      const y0 = Math.min(prevH - 1, y * 2);
      const y1 = Math.min(prevH - 1, y * 2 + 1);
      for (let x = 0; x < nextW; x++) {
        const x0 = Math.min(prevW - 1, x * 2);
        const x1 = Math.min(prevW - 1, x * 2 + 1);
        const i00 = (y0 * prevW + x0) * 4;
        const i10 = (y0 * prevW + x1) * 4;
        const i01 = (y1 * prevW + x0) * 4;
        const i11 = (y1 * prevW + x1) * 4;
        const dst = (y * nextW + x) * 4;
        if (srgb) {
          for (let c = 0; c < 3; c++) {
            const avg = 0.25 * (
              SRGB_TO_LIN[prev[i00 + c]] +
              SRGB_TO_LIN[prev[i10 + c]] +
              SRGB_TO_LIN[prev[i01 + c]] +
              SRGB_TO_LIN[prev[i11 + c]]
            );
            next[dst + c] = linearToSrgbByte(avg);
          }
        } else {
          for (let c = 0; c < 3; c++) {
            next[dst + c] = (prev[i00 + c] + prev[i10 + c] + prev[i01 + c] + prev[i11 + c] + 2) >> 2;
          }
        }
        next[dst + 3] = (prev[i00 + 3] + prev[i10 + 3] + prev[i01 + 3] + prev[i11 + 3] + 2) >> 2;
      }
    }
    levels.push({ width: nextW, height: nextH, data: next });
    prevW = nextW;
    prevH = nextH;
    prev = next;
  }
  return levels;
}

/**
 * Builds default per-vertex surface attributes (`uv = (0, 0)`, `tangent = (1, 0, 0, 1)`)
 * matching `gl-ops.js::setSurfaceDefaults` when a mesh omits surface data.
 */
export function buildDefaultSurface(vertexCount) {
  const n = Math.max(1, vertexCount | 0);
  const out = new Float32Array(n * 6);
  for (let i = 0; i < n; i++) {
    const off = i * 6;
    out[off + 2] = 1;
    out[off + 5] = 1;
  }
  return out;
}

/**
 * Builds default per-vertex lightmap UV attributes (`(-1, -1)`) matching
 * `gl-ops.js::setSurfaceDefaults` when a mesh omits lightmap UVs.
 */
export function buildDefaultLightmapUvs(vertexCount) {
  const n = Math.max(1, vertexCount | 0);
  const out = new Float32Array(n * 2);
  out.fill(-1);
  return out;
}

/** Rounds a byte length up to a multiple of 4 (minimum 4) for WebGPU buffer creation. */
export function alignBufferBytes(byteLength) {
  return Math.max(4, (byteLength + 3) & ~3);
}
