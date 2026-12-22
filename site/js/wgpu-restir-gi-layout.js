// wgpu-restir-gi-layout.js — GPU buffer/texture helpers and explicit
// core-WebGPU-1.0 compute pipeline layouts for `WebGpuGiEngine`.

import { align4 } from "./webgpu-photo-layout.js";
export {
  DEFAULT_GI_SCALE,
  FIREFLY_CLAMP_MULT,
  MAX_HALF_RES_GI_PIXELS,
  MAX_NATIVE_GI_PIXELS,
  WGPT_REFIT_MAGIC,
  WGRF_FLAG_SPARSE,
  clampFireflySample,
  clampGiScale,
  computeBytesHash,
  invertMat4,
  parseRefitHeader,
  selectGiResolution,
} from "./wgpu-restir-gi-math.js";

/** Byte length of WGSL `GiParams` uniform struct (88 × 4 bytes). */
export const GI_PARAMS_BYTES = 352;
/** Byte length of WGSL `DenoiseParams` uniform struct (48 × 4 bytes). */
export const DENOISE_PARAMS_BYTES = 192;
/** Byte size of one `GiReservoir` entry (4 × vec4<f32>). */
export const RESERVOIR_STRIDE_BYTES = 64;

export const DEFAULT_RESTIR_WGSL_URL = new URL("./shaders/wgsl/restir_gi.wgsl", import.meta.url);
export const DEFAULT_DENOISE_WGSL_URL = new URL("./shaders/wgsl/denoise.wgsl", import.meta.url);
export const DEFAULT_DENOISE_UPSAMPLE_WGSL_URL = new URL("./shaders/wgsl/denoise_upsample.wgsl", import.meta.url);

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
  // Spatial reads temporal history (res_in_a) + previous histMoments (binding 12) for firefly clamping.
  const g1Spatial = device.createBindGroupLayout({
    label: "gi-g1-spatial",
    entries: [roBuf(8), tex2d(11), tex2d(12), stTex(13)],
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
