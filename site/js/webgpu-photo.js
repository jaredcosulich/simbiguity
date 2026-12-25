// webgpu-photo.js — Production WebGPU compute Photo Mode executor for simbiguity.
//
// Zero npm packages, zero build tools, core WebGPU 1.0 limits only (<= 8 storage
// buffers per compute stage; `timestamp-query` used opportunistically for
// telemetry only). Automatically rejects missing or software-fallback adapters
// (`isFallbackAdapter === true`) so interactive Photo Mode falls back cleanly to
// the CPU WASM `PhotoRenderer` without ever presenting SwiftShader as GPU speed.

import {
  CAMERA_UNIFORM_FLOATS,
  DEFAULT_PATHTRACE_WGSL_URL,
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
import {
  buildPhotoBindGroupEntries,
  createNeutralCausticBinding,
  createPhotoCausticEngine,
  fitCausticFrameFromWgpt,
  stepPhotoCausticPass,
} from "./webgpu-photo-caustics.js";
export {
  CAMERA_UNIFORM_FLOATS,
  DEFAULT_PATHTRACE_WGSL_URL,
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
};
export { buildCpuTelemetry, createPhotoRendererSession } from "./webgpu-photo-session.js";
import {
  FLOAT_IMAGE_HEADER_BYTES,
  FLOAT_IMAGE_MAGIC,
  REFERENCE_HEIGHT,
  REFERENCE_SAMPLES,
  REFERENCE_WIDTH,
  accumToLinearRgb,
  decodeFloatImage,
  encodeFloatImage,
  readAccumFloatImage,
  renderReferenceFrame,
} from "./webgpu-photo-reference.js";
export {
  FLOAT_IMAGE_HEADER_BYTES,
  FLOAT_IMAGE_MAGIC,
  REFERENCE_HEIGHT,
  REFERENCE_SAMPLES,
  REFERENCE_WIDTH,
  accumToLinearRgb,
  decodeFloatImage,
  encodeFloatImage,
  renderReferenceFrame,
};

/** Resolves `pathtrace.wgsl` source text from inline code or a fetch URL. */
export async function loadPathtraceWgsl(shaderCode, shaderUrl, fetchImpl) {
  if (shaderCode) return shaderCode;
  const res = await fetchImpl(shaderUrl);
  if (!res.ok) {
    throw new Error(`Failed to fetch pathtrace.wgsl (${res.status})`);
  }
  return res.text();
}

/** Compiles `pathtrace.wgsl` and creates the auto-layout compute pipeline. */
export async function compileComputePipeline(device, wgsl) {
  const module = device.createShaderModule({ code: wgsl });
  if (typeof module.getCompilationInfo === "function") {
    const info = await module.getCompilationInfo();
    const errs = info.messages.filter((m) => m.type === "error");
    if (errs.length > 0) {
      throw new Error(`WGSL compilation error: ${errs.map((e) => e.message).join("; ")}`);
    }
  }
  return device.createComputePipeline({
    layout: "auto",
    compute: { module, entryPoint: "main" },
  });
}

/** Uploads a byte slice to a 4-byte-aligned GPU storage buffer (min 16 B). */
function uploadStorageSlice(device, slice, outList) {
  const size = align4(slice.byteLength);
  const usage = globalThis.GPUBufferUsage.STORAGE | globalThis.GPUBufferUsage.COPY_DST;
  const buf = device.createBuffer({ size, usage });
  if (slice.byteLength === size) {
    device.queue.writeBuffer(buf, 0, slice);
  } else {
    const padded = new Uint8Array(size);
    padded.set(slice, 0);
    device.queue.writeBuffer(buf, 0, padded);
  }
  outList.push(buf);
  return buf;
}

/** Allocates uniform/accum/out/readback buffers, optional timestamp query set, and bind group. */
function createFrameResources(
  device,
  pipeline,
  sceneBufs,
  width,
  height,
  hasTimestampQuery,
  causticView,
  causticSampler,
) {
  const U = globalThis.GPUBufferUsage;
  const pixels = width * height;
  const paramsBuf = device.createBuffer({ size: PARAMS_BYTE_LENGTH, usage: U.UNIFORM | U.COPY_DST });
  const accumBuf = device.createBuffer({ size: pixels * 16, usage: U.STORAGE | U.COPY_SRC });
  const outBuf = device.createBuffer({ size: pixels * 4, usage: U.STORAGE | U.COPY_SRC });
  const readBuf = device.createBuffer({ size: pixels * 4, usage: U.COPY_DST | U.MAP_READ });
  const buffers = [paramsBuf, accumBuf, outBuf, readBuf];

  let querySet = null;
  let queryResolveBuf = null;
  let queryReadBuf = null;
  if (hasTimestampQuery && typeof device.createQuerySet === "function") {
    querySet = device.createQuerySet({ type: "timestamp", count: 2 });
    queryResolveBuf = device.createBuffer({ size: 16, usage: U.QUERY_RESOLVE | U.COPY_SRC });
    queryReadBuf = device.createBuffer({ size: 16, usage: U.COPY_DST | U.MAP_READ });
    buffers.push(queryResolveBuf, queryReadBuf);
  }

  const bindGroup = device.createBindGroup({
    layout: pipeline.getBindGroupLayout(0),
    entries: buildPhotoBindGroupEntries(paramsBuf, sceneBufs, accumBuf, outBuf, causticView, causticSampler),
  });
  return {
    buffers, paramsBuf, accumBuf, outBuf, readBuf,
    querySet, queryResolveBuf, queryReadBuf, bindGroup, boundCausticView: causticView,
  };
}

/** Encodes, submits, awaits, and optionally timestamps a single 1-spp compute pass. */
async function dispatchComputePass(device, pipeline, bindGroup, width, height, queryRes, recordTs) {
  const wgX = Math.ceil(width / 8);
  const wgY = Math.ceil(height / 8);
  const useTs = Boolean(recordTs && queryRes?.querySet);
  const t0 = performance.now();
  const encoder = device.createCommandEncoder();
  const passDesc = useTs
    ? {
        timestampWrites: {
          querySet: queryRes.querySet,
          beginningOfPassWriteIndex: 0,
          endOfPassWriteIndex: 1,
        },
      }
    : undefined;
  const pass = encoder.beginComputePass(passDesc);
  pass.setPipeline(pipeline);
  pass.setBindGroup(0, bindGroup);
  pass.dispatchWorkgroups(wgX, wgY, 1);
  pass.end();
  if (useTs) {
    encoder.resolveQuerySet(queryRes.querySet, 0, 2, queryRes.queryResolveBuf, 0);
    encoder.copyBufferToBuffer(queryRes.queryResolveBuf, 0, queryRes.queryReadBuf, 0, 16);
  }
  device.queue.submit([encoder.finish()]);
  await device.queue.onSubmittedWorkDone();
  const wallMs = performance.now() - t0;

  let gpuMs = null;
  if (useTs) {
    try {
      await queryRes.queryReadBuf.mapAsync(globalThis.GPUMapMode.READ);
      const ts = new BigUint64Array(queryRes.queryReadBuf.getMappedRange());
      const deltaNs = ts[1] >= ts[0] ? Number(ts[1] - ts[0]) : 0;
      queryRes.queryReadBuf.unmap();
      gpuMs = deltaNs / 1e6;
    } catch {
      gpuMs = null;
    }
  }
  return { wallMs, gpuMs };
}

/** Copies the GPU RGBA8 output buffer to the staging buffer and returns a fresh slice. */
async function readDevicePixels(device, outBuf, readBuf, byteLen) {
  const encoder = device.createCommandEncoder();
  encoder.copyBufferToBuffer(outBuf, 0, readBuf, 0, byteLen);
  device.queue.submit([encoder.finish()]);
  await readBuf.mapAsync(globalThis.GPUMapMode.READ);
  const out = new Uint8ClampedArray(readBuf.getMappedRange(0, byteLen)).slice();
  readBuf.unmap();
  return out;
}

/** Releases an array of GPU buffers and an optional query set, ignoring double-destroy errors. */
export function destroyGpuResources(buffers, querySet = null) {
  for (const b of buffers) {
    try { b.destroy?.(); } catch { /* ignore */ }
  }
  try { querySet?.destroy?.(); } catch { /* ignore */ }
}

/** Uploads all six storage sections of a `WGPT` scene buffer onto `device`. */
function uploadSceneBuffers(device, sceneBytes) {
  const bytes = toUint8Array(sceneBytes);
  const header = parseSceneBinHeader(bytes);
  const luts = combineLutSections(bytes, header);
  const buffers = [];
  const sceneBufs = {
    bvh: uploadStorageSlice(device, bytes.subarray(header.bvhOff, header.triOff), buffers),
    tri: uploadStorageSlice(device, bytes.subarray(header.triOff, header.matOff), buffers),
    mat: uploadStorageSlice(device, bytes.subarray(header.matOff, header.lightOff), buffers),
    light: uploadStorageSlice(device, bytes.subarray(header.lightOff, header.areaOff), buffers),
    area: uploadStorageSlice(device, bytes.subarray(header.areaOff, header.fresnelOff), buffers),
    lut: uploadStorageSlice(device, luts.bytes, buffers),
  };
  return { header, luts, buffers, sceneBufs };
}

/** Builds a WebGPU telemetry snapshot from an executor's counters. */
function buildGpuTelemetry(exec) {
  const passes = exec.passesCompleted;
  const elapsedSec = Math.max(exec.wallTimeMsTotal / 1000, 1e-6);
  return {
    backend: "webgpu",
    adapter: exec.adapterInfo,
    width: exec._width,
    height: exec._height,
    passesCompleted: passes,
    hasTimestampQuery: exec.hasTimestampQuery,
    lastPassGpuMs: exec.lastPassGpuMs,
    lastPassWallMs: exec.lastPassWallMs,
    gpuTimeMsTotal: exec.gpuTimeMsTotal,
    wallTimeMsTotal: exec.wallTimeMsTotal,
    samplesPerSec: passes > 0 ? (exec._width * exec._height * passes) / elapsedSec : 0,
    lost: exec.lost,
  };
}

/** Probes WebGPU, compiles `pathtrace.wgsl`, and constructs a `WebGpuPhotoExecutor`. */
async function createPhotoExecutor({
  shaderCode = null,
  shaderUrl = DEFAULT_PATHTRACE_WGSL_URL,
  causticShaderCode = null,
  causticShaderUrl = undefined,
  causticResolution = 2048,
  causticPasses = 16,
  fetchImpl = globalThis.fetch,
  gpu = globalThis.navigator?.gpu,
  allowFallback = false,
  onDeviceLost = null,
} = {}) {
  const probe = await supportsHardwareWebGpu({ gpu, allowFallback });
  if (!probe.supported || !probe.adapter) {
    throw new Error(probe.reason || "Hardware WebGPU unavailable");
  }
  const wgsl = await loadPathtraceWgsl(shaderCode, shaderUrl, fetchImpl);
  const requiredFeatures = probe.hasTimestampQuery ? ["timestamp-query"] : [];
  const device = await probe.adapter.requestDevice({ requiredFeatures });
  const pipeline = await compileComputePipeline(device, wgsl);
  const causticEngine = await createPhotoCausticEngine(device, {
    causticShaderCode, causticShaderUrl, fetchImpl,
  });
  return new WebGpuPhotoExecutor({
    device,
    pipeline,
    causticEngine,
    causticResolution: probe.adapterInfo?.isFallbackAdapter
      ? Math.min(causticResolution, 256)
      : causticResolution,
    causticPasses,
    adapterInfo: probe.adapterInfo,
    hasTimestampQuery: probe.hasTimestampQuery,
    onDeviceLost,
  });
}

function attachDeviceLostHandler(exec, device) {
  if (!device?.lost || typeof device.lost.then !== "function") return;
  device.lost.then((info) => {
    if (exec._destroying || info?.reason === "destroyed") return;
    exec.lost = true;
    exec.lostReason = info?.message || info?.reason || "WebGPU device lost";
    exec._onDeviceLost?.({ reason: info?.reason || "unknown", message: exec.lostReason });
  });
}

function destroyPhotoExecutor(exec) {
  exec._destroying = true;
  if (exec._frame) { destroyGpuResources(exec._frame.buffers, exec._frame.querySet); exec._frame = null; }
  destroyGpuResources(exec._sceneBuffers);
  exec._sceneBuffers = [];
  exec._sceneBufs = null;
  exec._causticEngine?.destroy?.();
  exec._causticEngine = null;
  try { exec._neutralCaustic?.texture?.destroy?.(); } catch { /* ignore */ }
  try { exec.device?.destroy?.(); } catch { /* ignore */ }
}

/**
 * Reusable WebGPU compute Photo Mode executor.
 *
 * Holds a compiled `pathtrace.wgsl` compute pipeline, uploaded `WGPT` scene
 * storage buffers, progressive accumulation buffers, opportunistic
 * `timestamp-query` telemetry, and clean `device.lost` recovery.
 */
export class WebGpuPhotoExecutor {
  constructor({
    device, pipeline, causticEngine = null, causticResolution = 2048,
    causticPasses = 16, adapterInfo, hasTimestampQuery, onDeviceLost,
  }) {
    this.device = device;
    this.pipeline = pipeline;
    this.adapterInfo = adapterInfo;
    this.hasTimestampQuery = Boolean(hasTimestampQuery);
    this.lost = false;
    this.lostReason = null;
    this._destroying = false;
    this._onDeviceLost = onDeviceLost || null;
    this._sceneBuffers = [];
    this._sceneBufs = null;
    this._frame = null;
    this._header = null;
    this._lutOffsets = null;
    this._causticEngine = causticEngine;
    this._causticResolution = Math.max(16, causticResolution | 0);
    this._causticTargetPasses = Math.max(1, causticPasses | 0);
    this._causticFrameMat = null;
    this._causticPassesDone = 0;
    this._neutralCaustic = createNeutralCausticBinding(device);
    this._width = 0;
    this._height = 0;
    this._meta = null;
    this._seed = 0;
    this.passesCompleted = 0;
    this.gpuTimeMsTotal = 0;
    this.wallTimeMsTotal = 0;
    this.lastPassGpuMs = null;
    this.lastPassWallMs = 0;
    attachDeviceLostHandler(this, device);
  }

  /** Probes for WebGPU, compiles `pathtrace.wgsl`, and returns a ready executor. */
  static create(opts = {}) { return createPhotoExecutor(opts); }

  /** Uploads a Rust-packed `WGPT` scene buffer (`Uint8Array` or `ArrayBuffer`). */
  uploadScene(sceneBytes) {
    if (this.lost) throw new Error(this.lostReason || "WebGPU device lost");
    destroyGpuResources(this._sceneBuffers);
    if (this._frame) {
      destroyGpuResources(this._frame.buffers, this._frame.querySet);
      this._frame = null;
    }
    const { header, luts, buffers, sceneBufs } = uploadSceneBuffers(this.device, sceneBytes);
    this._sceneBuffers = buffers;
    this._sceneBufs = sceneBufs;
    this._header = header;
    this._lutOffsets = luts;
    this._causticFrameMat = this._causticEngine
      ? fitCausticFrameFromWgpt(sceneBytes, header, this._causticResolution)
      : null;
    this._causticPassesDone = 0;
    if (this._causticEngine && this._causticFrameMat) {
      this._causticEngine.setSceneBuffers(sceneBufs, {
        triCount: header.triCount, bvhNodeCount: header.bvhNodeCount,
      });
    }
    return header;
  }

  /** Allocates/resizes output & accumulation buffers and resets progressive accumulation. */
  beginFrame({ width, height, meta, seed = 0 }) {
    if (this.lost) throw new Error(this.lostReason || "WebGPU device lost");
    if (!this._header || !this._sceneBufs) throw new Error("uploadScene() must be called before beginFrame()");
    const w = Math.max(1, width | 0);
    const h = Math.max(1, height | 0);
    const needResize = w !== this._width || h !== this._height || !this._frame;
    this._width = w;
    this._height = h;
    this._meta = meta;
    this._seed = seed >>> 0;
    this._causticPassesDone = 0;
    this.passesCompleted = 0;
    this.gpuTimeMsTotal = 0;
    this.wallTimeMsTotal = 0;
    this.lastPassGpuMs = null;
    this.lastPassWallMs = 0;
    if (needResize) {
      if (this._frame) destroyGpuResources(this._frame.buffers, this._frame.querySet);
      this._frame = createFrameResources(
        this.device, this.pipeline, this._sceneBufs, w, h, this.hasTimestampQuery,
        this._neutralCaustic.view, this._neutralCaustic.sampler,
      );
    }
  }

  /** Executes `count` progressive compute path-tracing passes (1 spp each). */
  async stepPass(count = 1) {
    if (this.lost) throw new Error(this.lostReason || "WebGPU device lost");
    if (!this._frame || !this._meta) throw new Error("beginFrame() must be called before stepPass()");
    const n = Math.max(1, count | 0);
    for (let i = 0; i < n; i++) {
      if (this.lost) throw new Error(this.lostReason || "WebGPU device lost");
      stepPhotoCausticPass(this);
      const activeCausticMat =
        this._causticPassesDone > 0 && this._causticFrameMat ? this._causticFrameMat : null;
      const { raw } = buildParamsUniformBuffer({
        width: this._width, height: this._height, passIndex: this.passesCompleted,
        seed: this._seed, header: this._header, meta: this._meta, lutOffsets: this._lutOffsets,
        causticMat: activeCausticMat,
      });
      this.device.queue.writeBuffer(this._frame.paramsBuf, 0, raw);
      const { wallMs, gpuMs } = await dispatchComputePass(
        this.device, this.pipeline, this._frame.bindGroup, this._width, this._height, this._frame, i === n - 1,
      );
      this.lastPassWallMs = wallMs;
      this.wallTimeMsTotal += wallMs;
      if (gpuMs != null) {
        this.lastPassGpuMs = gpuMs;
        this.gpuTimeMsTotal += gpuMs * n;
      }
      this.passesCompleted += 1;
    }
    return this.telemetry();
  }

  /** Copies the accumulated tonemapped RGBA8 frame out of GPU memory. */
  async readPixels() {
    if (this.lost) throw new Error(this.lostReason || "WebGPU device lost");
    return readDevicePixels(this.device, this._frame.outBuf, this._frame.readBuf, this._width * this._height * 4);
  }

  /** Copies the accumulated linear HDR float radiance buffer out of GPU memory. */
  async readFloatImage() {
    if (this.lost) throw new Error(this.lostReason || "WebGPU device lost");
    if (!this._frame || !this._meta) throw new Error("beginFrame() must be called before readFloatImage()");
    return readAccumFloatImage(this.device, this._frame, this._width, this._height, this._meta.exposureScale ?? 1.0);
  }

  /** Runs deterministic fixed-seed reference mode and returns linear float + RGBA8 outputs. */
  async renderReference(opts) { return renderReferenceFrame(this, opts); }

  /** Presents the current accumulated RGBA8 frame onto a 2D canvas or context. */
  async presentToCanvas(canvasOrCtx) {
    return presentRgbaToCanvas(canvasOrCtx, await this.readPixels(), this._width, this._height);
  }

  /** Returns current backend and timing telemetry. */
  telemetry() { return buildGpuTelemetry(this); }

  /** Releases all GPU buffers and destroys the device. */
  destroy() { destroyPhotoExecutor(this); }
}
