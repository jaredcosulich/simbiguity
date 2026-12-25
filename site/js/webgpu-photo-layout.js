// webgpu-photo-layout.js — Pure WGPT binary scene header/LUT decoding, WGSL
// Params uniform packing, hardware WebGPU adapter probing, and 2D canvas
// presentation helpers for Photo Mode.

export { fitCausticFrameFromWgpt } from "./webgpu-photo-caustics.js";

/** Expected magic word in packed `WGPT` scene buffers ("WGPT" little-endian). */
export const SCENE_BIN_MAGIC = 0x57475054;
/** Supported binary format version for `WGPT` scene buffers. */
export const SCENE_BIN_VERSION = 2;
/** Byte length of the `WGPT` v2 scene header (`24 × u32 = 96` bytes). */
export const WGPT_HEADER_BYTES = 96;
/** Byte length of the WGSL `Params` uniform buffer (7 vec4 + 2 mat4x4 = 240 bytes). */
export const PARAMS_BYTE_LENGTH = 240;
/** `f32` count produced by `render_*_trace_camera`. */
export const CAMERA_UNIFORM_FLOATS = 28;

/** Default relative URL of the production WGSL compute shader. */
export const DEFAULT_PATHTRACE_WGSL_URL = new URL("./shaders/pathtrace.wgsl", import.meta.url);

/** Converts an `ArrayBuffer` or `ArrayBufferView` into a `Uint8Array` view. */
export function toUint8Array(buf) {
  if (!buf) return null;
  if (buf instanceof Uint8Array) return buf;
  if (ArrayBuffer.isView(buf)) return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
  if (buf instanceof ArrayBuffer) return new Uint8Array(buf);
  return null;
}

/** Rounds a storage buffer byte length up to a 4-byte multiple (minimum 16 bytes). */
export function align4(n) {
  return Math.max(16, (n + 3) & ~3);
}

/**
 * Parses and validates the 24-word (96-byte) `WGPT` v2 scene header, returning
 * section counts, byte offsets, and spectral transport flags.
 */
export function parseSceneBinHeader(bufferOrView) {
  const bytes = toUint8Array(bufferOrView);
  if (!bytes || bytes.byteLength < WGPT_HEADER_BYTES) {
    throw new Error(`WGPT scene too short: expected >= ${WGPT_HEADER_BYTES} bytes, got ${bytes?.byteLength ?? 0}`);
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, WGPT_HEADER_BYTES);
  const magic = view.getUint32(0, true);
  const version = view.getUint32(4, true);
  if (magic !== SCENE_BIN_MAGIC) {
    throw new Error(`Invalid WGPT scene magic: 0x${magic.toString(16)}`);
  }
  if (version !== SCENE_BIN_VERSION) {
    throw new Error(`Unsupported WGPT scene version: ${version}`);
  }
  const totalBytes = view.getUint32(72, true);
  if (totalBytes > bytes.byteLength) {
    throw new Error(`Truncated WGPT scene: header expects ${totalBytes} bytes, buffer has ${bytes.byteLength}`);
  }
  return {
    bvhNodeCount: view.getUint32(8, true),
    triCount: view.getUint32(12, true),
    matCount: view.getUint32(16, true),
    lightCount: view.getUint32(20, true),
    areaLightCount: view.getUint32(24, true),
    fresnelLutCount: view.getUint32(28, true),
    essLutLen: view.getUint32(32, true),
    iesProfileCount: view.getUint32(36, true),
    bvhOff: view.getUint32(40, true),
    triOff: view.getUint32(44, true),
    matOff: view.getUint32(48, true),
    lightOff: view.getUint32(52, true),
    areaOff: view.getUint32(56, true),
    fresnelOff: view.getUint32(60, true),
    essOff: view.getUint32(64, true),
    iesOff: view.getUint32(68, true),
    totalBytes,
    spectralOff: view.getUint32(76, true),
    spectralMode: view.getUint32(80, true),
    fixedLambdaBits: view.getUint32(84, true),
  };
}

/**
 * Combines the `E_ss`, spectral Fresnel, IES, and spectral LUT sections of a
 * `WGPT` buffer into one contiguous `Uint8Array` (keeping total WGSL storage
 * bindings at 8) and returns their `f32` element offsets.
 */
export function combineLutSections(bufferOrView, header) {
  const bytes = toUint8Array(bufferOrView);
  const essBytes = bytes.subarray(header.essOff, header.iesOff);
  const fresnelBytes = bytes.subarray(header.fresnelOff, header.essOff);
  const hasSpectral = header.spectralOff >= header.iesOff && header.spectralOff <= header.totalBytes;
  const iesEnd = hasSpectral ? header.spectralOff : header.totalBytes;
  const iesBytes = bytes.subarray(header.iesOff, iesEnd);
  const spectralBytes = hasSpectral
    ? bytes.subarray(header.spectralOff, header.totalBytes)
    : new Uint8Array(0);
  const essOffF32 = 0;
  const fresnelOffF32 = essBytes.byteLength / 4;
  const iesOffF32 = fresnelOffF32 + fresnelBytes.byteLength / 4;
  const spectralOffF32 = iesOffF32 + iesBytes.byteLength / 4;
  const total =
    essBytes.byteLength + fresnelBytes.byteLength + iesBytes.byteLength + spectralBytes.byteLength;
  const combined = new Uint8Array(Math.max(16, total));
  combined.set(essBytes, 0);
  combined.set(fresnelBytes, essBytes.byteLength);
  combined.set(iesBytes, essBytes.byteLength + fresnelBytes.byteLength);
  if (spectralBytes.byteLength > 0) {
    combined.set(spectralBytes, essBytes.byteLength + fresnelBytes.byteLength + iesBytes.byteLength);
  }
  return { bytes: combined, essOffF32, fresnelOffF32, iesOffF32, spectralOffF32 };
}

/**
 * Decodes the 28-float buffer returned by `render_*_trace_camera` into the
 * structured `meta` object expected by `buildParamsUniformBuffer`.
 */
export function cameraMetaFromArray(arr) {
  if (!arr || arr.length < CAMERA_UNIFORM_FLOATS) {
    throw new RangeError(`trace camera needs ${CAMERA_UNIFORM_FLOATS} floats, got ${arr?.length ?? 0}`);
  }
  return {
    eye: [arr[0], arr[1], arr[2]],
    exposureScale: arr[3],
    fallbackDir: [arr[4], arr[5], arr[6]],
    ev100: arr[7],
    sky: [arr[8], arr[9], arr[10]],
    invVp: Array.from(arr.slice(12, 28)),
  };
}

/** Packs the 224-byte WGSL `Params` uniform buffer for a progressive pass. */
export function buildParamsUniformBuffer({
  width,
  height,
  passIndex = 0,
  seed = 0,
  header,
  meta,
  lutOffsets,
  causticMat = null,
}) {
  const raw = new ArrayBuffer(PARAMS_BYTE_LENGTH);
  const u32 = new Uint32Array(raw);
  const f32 = new Float32Array(raw);

  const exposureScale = meta.exposureScale;
  const indirectCap = 6.0 / Math.max(exposureScale, 1e-12);
  u32[0] = width >>> 0;
  u32[1] = height >>> 0;
  u32[2] = passIndex >>> 0;
  u32[3] = seed >>> 0;
  u32[4] = header.triCount >>> 0;
  u32[5] = header.bvhNodeCount >>> 0;
  u32[6] = header.lightCount >>> 0;
  u32[7] = header.areaLightCount >>> 0;
  u32[8] = lutOffsets.essOffF32 >>> 0;
  u32[9] = lutOffsets.fresnelOffF32 >>> 0;
  u32[10] = lutOffsets.iesOffF32 >>> 0;
  u32[11] = 0;

  f32[12] = meta.eye[0];
  f32[13] = meta.eye[1];
  f32[14] = meta.eye[2];
  f32[15] = exposureScale;
  f32[16] = meta.fallbackDir[0];
  f32[17] = meta.fallbackDir[1];
  f32[18] = meta.fallbackDir[2];
  f32[19] = meta.ev100;
  f32[20] = meta.sky[0];
  f32[21] = meta.sky[1];
  f32[22] = meta.sky[2];
  f32[23] = indirectCap;
  for (let i = 0; i < 16; i++) {
    f32[24 + i] = meta.invVp[i];
  }
  u32[40] = (lutOffsets.spectralOffF32 ?? 0) >>> 0;
  u32[41] = (header.spectralMode ?? 0) >>> 0;
  u32[42] = (header.fixedLambdaBits ?? 0) >>> 0;
  u32[43] = 0;
  if (causticMat && causticMat.length >= 16) {
    for (let i = 0; i < 16; i++) {
      f32[44 + i] = causticMat[i];
    }
  }
  return { raw, u32, f32 };
}

/** Normalizes a `GPUAdapter`'s `.info` object into a plain JSON-safe summary. */
export function formatAdapterInfo(adapter) {
  if (!adapter?.info) return null;
  return {
    vendor: adapter.info.vendor || "",
    architecture: adapter.info.architecture || "",
    device: adapter.info.device || "",
    description: adapter.info.description || "",
    isFallbackAdapter: Boolean(adapter.info.isFallbackAdapter),
  };
}

/**
 * Probes whether a hardware WebGPU compute adapter is available.
 *
 * Enforces the honest hardware policy: returns `supported: false` when
 * `navigator.gpu` is absent, `requestAdapter()` returns `null`, or the adapter
 * is a software fallback (`isFallbackAdapter === true`) unless `allowFallback`
 * is explicitly set (for headless CI correctness parity tests only).
 */
export async function supportsHardwareWebGpu({
  gpu = globalThis.navigator?.gpu,
  allowFallback = false,
} = {}) {
  if (!gpu || typeof gpu.requestAdapter !== "function") {
    return {
      supported: false,
      reason: "WebGPU unavailable (navigator.gpu not exposed)",
      adapter: null,
      adapterInfo: null,
      hasTimestampQuery: false,
    };
  }
  let adapter = null;
  try {
    adapter = await gpu.requestAdapter({ powerPreference: "high-performance" });
  } catch (err) {
    return {
      supported: false,
      reason: `WebGPU adapter request failed: ${err?.message || String(err)}`,
      adapter: null,
      adapterInfo: null,
      hasTimestampQuery: false,
    };
  }
  if (!adapter) {
    return {
      supported: false,
      reason: "No WebGPU adapter returned by requestAdapter()",
      adapter: null,
      adapterInfo: null,
      hasTimestampQuery: false,
    };
  }
  const adapterInfo = formatAdapterInfo(adapter);
  const isFallback = Boolean(adapterInfo?.isFallbackAdapter || adapter.isFallbackAdapter);
  if (isFallback && !allowFallback) {
    return {
      supported: false,
      reason: `Software fallback WebGPU adapter rejected (${adapterInfo?.description || adapterInfo?.architecture || "fallback"})`,
      adapter: null,
      adapterInfo,
      hasTimestampQuery: false,
    };
  }
  const hasTimestampQuery = Boolean(adapter.features?.has?.("timestamp-query"));
  return {
    supported: true,
    reason: null,
    adapter,
    adapterInfo,
    hasTimestampQuery,
  };
}

/** Presents an RGBA8 `Uint8ClampedArray` onto a 2D canvas or rendering context. */
export function presentRgbaToCanvas(canvasOrCtx, pixels, width, height) {
  const ctx =
    typeof canvasOrCtx?.putImageData === "function"
      ? canvasOrCtx
      : canvasOrCtx?.getContext?.("2d");
  if (ctx && typeof ctx.putImageData === "function") {
    if (ctx.canvas && (ctx.canvas.width !== width || ctx.canvas.height !== height)) {
      ctx.canvas.width = width;
      ctx.canvas.height = height;
    }
    const img =
      typeof globalThis.ImageData === "function"
        ? new globalThis.ImageData(pixels, width, height)
        : { data: pixels, width, height };
    ctx.putImageData(img, 0, 0);
  }
  return pixels;
}
