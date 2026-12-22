// wgpu-restir-gi-math.js — Pure WGRF refit packet decoding, 4×4 matrix
// inversion, GI resolution sizing (DPR-aware), and reservoir firefly clamping
// shared by `wgpu-restir-gi-layout.js` and `wgpu-restir-gi.js`.

import { SCENE_BIN_VERSION, toUint8Array } from "./webgpu-photo-layout.js";

/** Magic word for compact BVH + triangle + light refit packets ("WGRF"). */
export const WGPT_REFIT_MAGIC = 0x57475246;
/** Header word-19 flag marking a sparse run-encoded WGRF dirty-node refit packet. */
export const WGRF_FLAG_SPARSE = 1;
/** Max pixels for native-res ReSTIR GI (keeps 64 B/px reservoir buffer < 64 MiB). */
export const MAX_NATIVE_GI_PIXELS = 921600;
/** Default linear GI resolution scale (half-res traces 1/4 the pixels, upsampled bilaterally). */
export const DEFAULT_GI_SCALE = 0.5;
/** Max pixels for default half-resolution ReSTIR GI (a quarter of the native cap). */
export const MAX_HALF_RES_GI_PIXELS = 230400;
/** Firefly clamp multiplier over the reservoir's running luminance mean (matches WGSL `FIREFLY_CLAMP_MULT`). */
export const FIREFLY_CLAMP_MULT = 4.0;

/**
 * Clamps a candidate GI sample's linear RGB radiance so its luminance never
 * exceeds `min(max(runningMeanLuma * mult, floorBound), cap)` while preserving hue.
 * Mirrors WGSL `clamp_firefly_radiance` in `restir_gi.wgsl`.
 */
export function clampFireflySample(
  rgb,
  runningMeanLuma,
  { mult = FIREFLY_CLAMP_MULT, floorBound = 1e-3, cap = Infinity } = {},
) {
  const r = Math.max(0, Number(rgb?.[0]) || 0);
  const g = Math.max(0, Number(rgb?.[1]) || 0);
  const b = Math.max(0, Number(rgb?.[2]) || 0);
  const mean = Math.max(0, Number(runningMeanLuma) || 0);
  const bound = Math.min(Math.max(mean * mult, floorBound), cap);
  const y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  if (y > bound && y > 1e-9) {
    const s = bound / y;
    return [r * s, g * s, b * s];
  }
  return [Math.min(r, cap), Math.min(g, cap), Math.min(b, cap)];
}

/** Exact column-major 4×4 matrix inverse (matches WebGL/WGSL projection matrices). */
export function invertMat4(m) {
  const out = new Float32Array(16);
  const m00 = m[0], m01 = m[1], m02 = m[2], m03 = m[3];
  const m10 = m[4], m11 = m[5], m12 = m[6], m13 = m[7];
  const m20 = m[8], m21 = m[9], m22 = m[10], m23 = m[11];
  const m30 = m[12], m31 = m[13], m32 = m[14], m33 = m[15];
  const b00 = m00 * m11 - m01 * m10, b01 = m00 * m12 - m02 * m10, b02 = m00 * m13 - m03 * m10;
  const b03 = m01 * m12 - m02 * m11, b04 = m01 * m13 - m03 * m11, b05 = m02 * m13 - m03 * m12;
  const b06 = m20 * m31 - m21 * m30, b07 = m20 * m32 - m22 * m30, b08 = m20 * m33 - m23 * m30;
  const b09 = m21 * m32 - m22 * m31, b10 = m21 * m33 - m23 * m31, b11 = m22 * m33 - m23 * m32;
  let det = b00 * b11 - b01 * b10 + b02 * b09 + b03 * b08 - b04 * b07 + b05 * b06;
  if (Math.abs(det) < 1e-18) { out[0] = out[5] = out[10] = out[15] = 1; return out; }
  det = 1 / det;
  out[0] = (m11 * b11 - m12 * b10 + m13 * b09) * det;
  out[1] = (m02 * b10 - m01 * b11 - m03 * b09) * det;
  out[2] = (m31 * b05 - m32 * b04 + m33 * b03) * det;
  out[3] = (m22 * b04 - m21 * b05 - m23 * b03) * det;
  out[4] = (m12 * b08 - m10 * b11 - m13 * b07) * det;
  out[5] = (m00 * b11 - m02 * b08 + m03 * b07) * det;
  out[6] = (m32 * b02 - m30 * b05 - m33 * b01) * det;
  out[7] = (m20 * b05 - m22 * b02 + m23 * b01) * det;
  out[8] = (m10 * b10 - m11 * b08 + m13 * b06) * det;
  out[9] = (m01 * b08 - m00 * b10 - m03 * b06) * det;
  out[10] = (m30 * b04 - m31 * b02 + m33 * b00) * det;
  out[11] = (m21 * b02 - m20 * b04 - m23 * b00) * det;
  out[12] = (m11 * b07 - m10 * b09 - m12 * b06) * det;
  out[13] = (m00 * b09 - m01 * b07 + m02 * b06) * det;
  out[14] = (m31 * b01 - m30 * b03 - m32 * b00) * det;
  out[15] = (m20 * b03 - m21 * b01 + m22 * b00) * det;
  return out;
}

/** Parses and validates an 80-byte `WGRF` incremental refit packet header. */
export function parseRefitHeader(bufferOrView) {
  const bytes = toUint8Array(bufferOrView);
  if (!bytes || bytes.byteLength < 80) {
    throw new Error(`WGRF refit packet too short: got ${bytes?.byteLength ?? 0} bytes`);
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, 80);
  const magic = view.getUint32(0, true);
  const version = view.getUint32(4, true);
  if (magic !== WGPT_REFIT_MAGIC) {
    throw new Error(`Invalid WGRF refit magic: 0x${magic.toString(16)}`);
  }
  if (version !== SCENE_BIN_VERSION) {
    throw new Error(`Unsupported WGRF refit version: ${version}`);
  }
  const totalBytes = view.getUint32(72, true);
  if (totalBytes > bytes.byteLength) {
    throw new Error(`Truncated WGRF refit packet: expects ${totalBytes}, got ${bytes.byteLength}`);
  }
  const flags = view.getUint32(76, true);
  return {
    bvhNodeCount: view.getUint32(8, true),
    triCount: view.getUint32(12, true),
    matCount: view.getUint32(16, true),
    lightCount: view.getUint32(20, true),
    areaLightCount: view.getUint32(24, true),
    bvhRunCount: view.getUint32(28, true),
    triRunCount: view.getUint32(32, true),
    iesProfileCount: view.getUint32(36, true),
    bvhOff: view.getUint32(40, true),
    triOff: view.getUint32(44, true),
    dirtyBvhCount: view.getUint32(48, true),
    lightOff: view.getUint32(52, true),
    areaOff: view.getUint32(56, true),
    dirtyTriCount: view.getUint32(60, true),
    totalBytes,
    flags,
    sparse: (flags & WGRF_FLAG_SPARSE) !== 0,
  };
}

/** Deterministic FNV-1a 32-bit hash over a packed byte slice (for light-change detection). */
export function computeBytesHash(bytes, start, end) {
  let h = 0x811c9dc5;
  const lo = Math.max(0, start | 0);
  const hi = Math.min(bytes.byteLength, end | 0);
  for (let i = lo; i < hi; i++) {
    h ^= bytes[i];
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h >>> 0;
}

/** Clamps a requested linear GI resolution scale into `[0.25, 1.0]`. */
export function clampGiScale(scale) {
  if (typeof scale !== "number" || !Number.isFinite(scale) || scale <= 0) {
    return DEFAULT_GI_SCALE;
  }
  return Math.max(0.25, Math.min(1.0, scale));
}

/**
 * Selects the internal ReSTIR GI / denoiser dispatch resolution for a canvas
 * of `fullW × fullH` at linear `giScale` (default `0.5` = half-resolution,
 * capped at `MAX_NATIVE_GI_PIXELS * giScale² = 230,400` px). When `dpr > 1`
 * and `giScale < 1` (non-native override), scales relative to CSS pixels
 * (`fullW / dpr × fullH / dpr`) so Retina canvases do not trace 4× as many rays.
 * Accepts either `(fullW, fullH, giScale, maxNativePixels, dpr)` or `(fullW, fullH, maxPixels, giScale, dpr)`.
 */
export function selectGiResolution(
  fullW,
  fullH,
  giScaleOrMaxPixels = DEFAULT_GI_SCALE,
  maxNativeOrGiScale = MAX_NATIVE_GI_PIXELS,
  dpr = 1,
) {
  const w = Math.max(1, fullW | 0);
  const h = Math.max(1, fullH | 0);
  let scale;
  let maxPixels;
  if (typeof giScaleOrMaxPixels === "number" && giScaleOrMaxPixels > 1) {
    scale =
      typeof maxNativeOrGiScale === "number" && Number.isFinite(maxNativeOrGiScale) && maxNativeOrGiScale <= 1
        ? clampGiScale(maxNativeOrGiScale)
        : 1.0;
    maxPixels = Math.max(1, Math.floor(giScaleOrMaxPixels));
  } else {
    const scaleArg =
      giScaleOrMaxPixels === undefined && typeof maxNativeOrGiScale === "number" && maxNativeOrGiScale <= 1
        ? maxNativeOrGiScale
        : giScaleOrMaxPixels;
    const capArg =
      typeof maxNativeOrGiScale === "number" && maxNativeOrGiScale > 1
        ? maxNativeOrGiScale
        : MAX_NATIVE_GI_PIXELS;
    scale = clampGiScale(scaleArg);
    maxPixels = Math.max(1, Math.floor(capArg * scale * scale));
  }
  const effDpr =
    typeof dpr === "number" && Number.isFinite(dpr) && dpr > 1 && scale < 0.999
      ? Math.min(4, dpr)
      : 1;
  const baseW = effDpr > 1 ? Math.max(1, Math.round(w / effDpr)) : w;
  const baseH = effDpr > 1 ? Math.max(1, Math.round(h / effDpr)) : h;
  const scaledW = Math.max(1, Math.round(baseW * scale));
  const scaledH = Math.max(1, Math.round(baseH * scale));
  const px = scaledW * scaledH;
  if (px <= maxPixels) return { width: scaledW, height: scaledH };
  const cap = Math.sqrt(maxPixels / px);
  return {
    width: Math.max(1, Math.floor(scaledW * cap)),
    height: Math.max(1, Math.floor(scaledH * cap)),
  };
}
