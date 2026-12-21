// wgpu-restir-gi-layout.js — Pure WGRF refit packet decoding, GPU buffer/texture
// helpers, and explicit core-WebGPU-1.0 compute pipeline layouts for `WebGpuGiEngine`.

import { SCENE_BIN_VERSION, align4, toUint8Array } from "./webgpu-photo-layout.js";

/** Magic word for compact BVH + triangle + light refit packets ("WGRF"). */
export const WGPT_REFIT_MAGIC = 0x57475246;
/** Header word-19 flag marking a sparse run-encoded WGRF dirty-node refit packet. */
export const WGRF_FLAG_SPARSE = 1;
/** Byte length of WGSL `GiParams` uniform struct (88 × 4 bytes). */
export const GI_PARAMS_BYTES = 352;
/** Byte length of WGSL `DenoiseParams` uniform struct (48 × 4 bytes). */
export const DENOISE_PARAMS_BYTES = 192;
/** Byte size of one `GiReservoir` entry (4 × vec4<f32>). */
export const RESERVOIR_STRIDE_BYTES = 64;
/** Max pixels for native-res ReSTIR GI (keeps 64 B/px reservoir buffer < 64 MiB). */
export const MAX_NATIVE_GI_PIXELS = 921600;
/** Default linear GI resolution scale (half-res traces 1/4 the pixels, upsampled bilaterally). */
export const DEFAULT_GI_SCALE = 0.5;
/** Max pixels for default half-resolution ReSTIR GI (a quarter of the native cap). */
export const MAX_HALF_RES_GI_PIXELS = 230400;

export const DEFAULT_RESTIR_WGSL_URL = new URL("./shaders/wgsl/restir_gi.wgsl", import.meta.url);
export const DEFAULT_DENOISE_WGSL_URL = new URL("./shaders/wgsl/denoise.wgsl", import.meta.url);
export const DEFAULT_DENOISE_UPSAMPLE_WGSL_URL = new URL("./shaders/wgsl/denoise_upsample.wgsl", import.meta.url);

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
 * capped at `MAX_NATIVE_GI_PIXELS * giScale² = 230,400` px). Accepts either
 * `(fullW, fullH, giScale, maxNativePixels)` or `(fullW, fullH, maxPixels, giScale)`.
 */
export function selectGiResolution(
  fullW,
  fullH,
  giScaleOrMaxPixels = DEFAULT_GI_SCALE,
  maxNativeOrGiScale = MAX_NATIVE_GI_PIXELS,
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
  const scaledW = Math.max(1, Math.round(w * scale));
  const scaledH = Math.max(1, Math.round(h * scale));
  const px = scaledW * scaledH;
  if (px <= maxPixels) return { width: scaledW, height: scaledH };
  const cap = Math.sqrt(maxPixels / px);
  return {
    width: Math.max(1, Math.floor(scaledW * cap)),
    height: Math.max(1, Math.floor(scaledH * cap)),
  };
}

/** Compiles a WGSL shader module and throws on any compilation error message. */
export async function compileValidatedModule(device, label, code) {
  const mod = device.createShaderModule({ label, code });
  if (typeof mod.getCompilationInfo === "function") {
    const info = await mod.getCompilationInfo();
    const errs = info.messages.filter((m) => m.type === "error");
    if (errs.length > 0) {
      throw new Error(
        `WGSL shader ${label} failed to compile: ${errs.map((e) => `L${e.lineNum}:${e.linePos} ${e.message}`).join("; ")}`,
      );
    }
  }
  return mod;
}

/** Allocates an `rgba16float` storage + sampled 2D texture for GI ping-pong targets. */
export function createStorageTex(device, width, height, label) {
  const T = globalThis.GPUTextureUsage;
  const texture = device.createTexture({
    label,
    size: [width, height, 1],
    format: "rgba16float",
    usage: T.STORAGE_BINDING | T.TEXTURE_BINDING | T.COPY_DST | T.COPY_SRC,
  });
  return { texture, view: texture.createView(), width, height };
}

/** Uploads `bytes` into an existing storage buffer in-place, reallocating only if larger. */
export function uploadOrGrowStorageBuffer(device, existing, bytes, label) {
  const U = globalThis.GPUBufferUsage;
  const need = align4(bytes.byteLength);
  let entry = existing;
  let reallocated = false;
  if (!entry || entry.size < need) {
    entry?.buffer?.destroy?.();
    const buffer = device.createBuffer({
      label,
      size: need,
      usage: U.STORAGE | U.COPY_DST,
    });
    entry = { buffer, size: need };
    reallocated = true;
  }
  if (bytes.byteLength > 0) {
    if ((bytes.byteLength & 3) === 0) {
      device.queue.writeBuffer(entry.buffer, 0, bytes);
    } else {
      const padded = new Uint8Array(need);
      padded.set(bytes);
      device.queue.writeBuffer(entry.buffer, 0, padded);
    }
  }
  return { entry, reallocated };
}

/** Builds all explicit bind-group layouts and compute pipelines within core WebGPU 1.0 limits. */
export function createGiLayoutsAndPipelines(device, restirMod, denoiseMod, upsampleMod = denoiseMod) {
  const C = globalThis.GPUShaderStage.COMPUTE;
  const roBuf = (binding) => ({ binding, visibility: C, buffer: { type: "read-only-storage" } });
  const rwBuf = (binding) => ({ binding, visibility: C, buffer: { type: "storage" } });
  const tex2d = (binding, sampleType = "float") => ({
    binding,
    visibility: C,
    texture: { sampleType, viewDimension: "2d" },
  });
  const stTex = (binding) => ({
    binding,
    visibility: C,
    storageTexture: { access: "write-only", format: "rgba16float", viewDimension: "2d" },
  });

  const group0Scene = device.createBindGroupLayout({
    label: "gi-g0-scene",
    entries: [
      { binding: 0, visibility: C, buffer: { type: "uniform" } },
      roBuf(1), roBuf(2), roBuf(3), roBuf(4), roBuf(5), roBuf(6),
    ],
  });
  const group0Uniform = device.createBindGroupLayout({
    label: "gi-g0-uniform",
    entries: [{ binding: 0, visibility: C, buffer: { type: "uniform" } }],
  });

  const g1Probe = device.createBindGroupLayout({
    label: "gi-g1-probe",
    entries: [tex2d(0), { binding: 1, visibility: C, sampler: { type: "filtering" } }, stTex(2)],
  });
  const g1Initial = device.createBindGroupLayout({
    label: "gi-g1-initial",
    entries: [
      tex2d(0),
      { binding: 1, visibility: C, sampler: { type: "filtering" } },
      tex2d(3, "unfilterable-float"),
      tex2d(4),
      rwBuf(5),
      stTex(6),
      stTex(7),
    ],
  });
  const g1Temporal = device.createBindGroupLayout({
    label: "gi-g1-temporal",
    entries: [rwBuf(5), roBuf(8), roBuf(9), tex2d(10), tex2d(11), tex2d(12)],
  });
  // Spatial reads temporal history (res_in_a) and writes only out_raw_diff (7 storage bufs total).
  const g1Spatial = device.createBindGroupLayout({
    label: "gi-g1-spatial",
    entries: [roBuf(8), tex2d(11), stTex(13)],
  });
  const g1DnTemporal = device.createBindGroupLayout({
    label: "dn-g1-temporal",
    entries: [
      tex2d(0), tex2d(1), tex2d(2), tex2d(3), tex2d(4), tex2d(5), tex2d(6), tex2d(7),
      stTex(9), stTex(10), stTex(11),
    ],
  });
  const g1DnAtrous = device.createBindGroupLayout({
    label: "dn-g1-atrous",
    entries: [tex2d(0), tex2d(1), tex2d(4), tex2d(5), tex2d(8), stTex(9), stTex(10)],
  });
  const g1DnUpsample = device.createBindGroupLayout({
    label: "dn-g1-upsample",
    entries: [
      tex2d(0),
      tex2d(1),
      tex2d(2, "unfilterable-float"),
      tex2d(5),
      stTex(9),
      stTex(10),
    ],
  });

  const makePipe = (label, g0, g1, module, entryPoint) =>
    device.createComputePipeline({
      label,
      layout: device.createPipelineLayout({ bindGroupLayouts: [g0, g1] }),
      compute: { module, entryPoint },
    });

  return {
    layouts: {
      group0Scene,
      group0Uniform,
      g1Probe,
      g1Initial,
      g1Temporal,
      g1Spatial,
      g1DnTemporal,
      g1DnAtrous,
      g1DnUpsample,
    },
    pipelines: {
      probeTrace: makePipe("gi-probe-trace", group0Scene, g1Probe, restirMod, "probe_trace"),
      restirInitial: makePipe("gi-restir-initial", group0Scene, g1Initial, restirMod, "restir_initial"),
      restirTemporal: makePipe("gi-restir-temporal", group0Uniform, g1Temporal, restirMod, "restir_temporal"),
      restirSpatial: makePipe("gi-restir-spatial", group0Scene, g1Spatial, restirMod, "restir_spatial"),
      denoiseTemporal: makePipe("dn-temporal", group0Uniform, g1DnTemporal, denoiseMod, "denoise_temporal"),
      denoiseAtrous: makePipe("dn-atrous", group0Uniform, g1DnAtrous, denoiseMod, "denoise_atrous"),
      denoiseUpsample: makePipe("dn-upsample", group0Uniform, g1DnUpsample, upsampleMod, "denoise_upsample"),
    },
  };
}
