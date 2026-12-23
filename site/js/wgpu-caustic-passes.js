// wgpu-caustic-passes.js — Uniform packing, pipeline creation, target
// allocation, compute pass encoding, and readback helpers for
// `WebGpuCausticEngine`.

import { align4 } from "./webgpu-photo-layout.js";

/** Byte length of `CausticParams` uniform buffer (2 vec4<u32> + mat4x4<f32> = 96 bytes). */
export const CAUSTIC_PARAMS_BYTES = 96;

/** Decodes an IEEE-754 binary16 half-float `u16` into a JS number. */
export function f16ToF32(h) {
  const s = (h >>> 15) & 1;
  const e = (h >>> 10) & 0x1f;
  const m = h & 0x3ff;
  let val;
  if (e === 0) {
    val = m === 0 ? 0 : (m / 1024) * Math.pow(2, -14);
  } else if (e === 31) {
    val = m === 0 ? Infinity : NaN;
  } else {
    val = (1 + m / 1024) * Math.pow(2, e - 15);
  }
  return s ? -val : val;
}

/** Packs `CausticParams` (96 bytes) for `clear_caustics`, `trace_photons`, and `resolve_ratio`. */
export function packCausticParams({
  resolution,
  passIndex = 0,
  totalPasses = 1,
  seed = 0,
  triCount = 0,
  bvhNodeCount = 0,
  jitter = false,
  frameMat,
}) {
  const raw = new ArrayBuffer(CAUSTIC_PARAMS_BYTES);
  const u32 = new Uint32Array(raw);
  const f32 = new Float32Array(raw);
  u32[0] = resolution >>> 0;
  u32[1] = passIndex >>> 0;
  u32[2] = Math.max(1, totalPasses >>> 0);
  u32[3] = seed >>> 0;
  u32[4] = triCount >>> 0;
  u32[5] = bvhNodeCount >>> 0;
  u32[6] = jitter ? 1 : 0;
  u32[7] = 0;
  for (let i = 0; i < 16; i++) {
    f32[8 + i] = frameMat ? frameMat[i] : 0;
  }
  return raw;
}

/** Creates the bind-group layout and 3 compute pipelines for `caustic_photons.wgsl`. */
export function createCausticLayoutAndPipelines(device, module) {
  const S = globalThis.GPUShaderStage.COMPUTE;
  const bindGroupLayout = device.createBindGroupLayout({
    entries: [
      { binding: 0, visibility: S, buffer: { type: "uniform" } },
      { binding: 1, visibility: S, buffer: { type: "read-only-storage" } },
      { binding: 2, visibility: S, buffer: { type: "read-only-storage" } },
      { binding: 3, visibility: S, buffer: { type: "read-only-storage" } },
      { binding: 4, visibility: S, buffer: { type: "storage" } },
      { binding: 5, visibility: S, storageTexture: { access: "write-only", format: "rgba16float", viewDimension: "2d" } },
    ],
  });
  const layout = device.createPipelineLayout({ bindGroupLayouts: [bindGroupLayout] });
  const clearPipe = device.createComputePipeline({ layout, compute: { module, entryPoint: "clear_caustics" } });
  const tracePipe = device.createComputePipeline({ layout, compute: { module, entryPoint: "trace_photons" } });
  const resolvePipe = device.createComputePipeline({ layout, compute: { module, entryPoint: "resolve_ratio" } });
  return { bindGroupLayout, clearPipe, tracePipe, resolvePipe };
}

/** Uploads a 4-byte-aligned read-only storage buffer slice onto `device`. */
export function uploadCausticSlice(device, slice) {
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
  return buf;
}

/** Allocates `accumBuf` and `rgba16float` `ratioTex`/`ratioView` for `res × res`. */
export function createCausticTargets(device, res) {
  const U = globalThis.GPUBufferUsage;
  const T = globalThis.GPUTextureUsage;
  const accumBuf = device.createBuffer({
    size: res * res * 3 * 4,
    usage: U.STORAGE | U.COPY_DST | U.COPY_SRC,
  });
  const ratioTex = device.createTexture({
    size: [res, res, 1],
    format: "rgba16float",
    usage: T.STORAGE_BINDING | T.TEXTURE_BINDING | T.COPY_SRC,
  });
  return { accumBuf, ratioTex, ratioView: ratioTex.createView() };
}

/** Allocates opportunistic timestamp-query resources for caustic rebuild timing. */
export function createCausticTimestampResources(device) {
  const hasTimestampQuery = Boolean(device.features?.has?.("timestamp-query"));
  if (!hasTimestampQuery || typeof device.createQuerySet !== "function") {
    return { hasTimestampQuery, querySet: null, resolveBuf: null, readBuf: null };
  }
  const U = globalThis.GPUBufferUsage;
  return {
    hasTimestampQuery,
    querySet: device.createQuerySet({ type: "timestamp", count: 2 }),
    resolveBuf: device.createBuffer({ size: 16, usage: U.QUERY_RESOLVE | U.COPY_SRC }),
    readBuf: device.createBuffer({ size: 16, usage: U.COPY_DST | U.MAP_READ }),
  };
}

/** Encodes `clear_caustics` (optional), `trace_photons`, and `resolve_ratio` compute passes. */
export function encodeCausticPasses(encoder, pipes, bg, res, clear, ts) {
  const recordTs = Boolean(ts?.querySet && !ts.pending && !ts.queued);
  const wg2d = Math.ceil(res / 8);

  if (clear) {
    const clearPass = encoder.beginComputePass(
      recordTs
        ? { timestampWrites: { querySet: ts.querySet, beginningOfPassWriteIndex: 0 } }
        : undefined,
    );
    clearPass.setPipeline(pipes.clearPipe);
    clearPass.setBindGroup(0, bg);
    clearPass.dispatchWorkgroups(Math.ceil((res * res * 3) / 256), 1, 1);
    clearPass.end();
  }

  const tracePass = encoder.beginComputePass(
    recordTs && !clear
      ? { timestampWrites: { querySet: ts.querySet, beginningOfPassWriteIndex: 0 } }
      : undefined,
  );
  tracePass.setPipeline(pipes.tracePipe);
  tracePass.setBindGroup(0, bg);
  tracePass.dispatchWorkgroups(wg2d, wg2d, 1);
  tracePass.end();

  const resolvePass = encoder.beginComputePass(
    recordTs
      ? { timestampWrites: { querySet: ts.querySet, endOfPassWriteIndex: 1 } }
      : undefined,
  );
  resolvePass.setPipeline(pipes.resolvePipe);
  resolvePass.setBindGroup(0, bg);
  resolvePass.dispatchWorkgroups(wg2d, wg2d, 1);
  resolvePass.end();

  if (recordTs) {
    encoder.resolveQuerySet(ts.querySet, 0, 2, ts.resolveBuf, 0);
    encoder.copyBufferToBuffer(ts.resolveBuf, 0, ts.readBuf, 0, 16);
    return true;
  }
  return false;
}

/** Copies an `rgba16float` caustic ratio texture back to CPU as `Float32Array` (`res * res * 4`). */
export async function readbackCausticRatioRgba(device, ratioTex, res) {
  if (!ratioTex || res <= 0) return null;
  const bytesPerRow = Math.ceil((res * 8) / 256) * 256;
  const readBuf = device.createBuffer({
    size: bytesPerRow * res,
    usage: globalThis.GPUBufferUsage.COPY_DST | globalThis.GPUBufferUsage.MAP_READ,
  });
  const encoder = device.createCommandEncoder();
  encoder.copyTextureToBuffer(
    { texture: ratioTex },
    { buffer: readBuf, bytesPerRow, rowsPerImage: res },
    [res, res, 1],
  );
  device.queue.submit([encoder.finish()]);
  await readBuf.mapAsync(globalThis.GPUMapMode.READ);
  const raw = new Uint16Array(readBuf.getMappedRange());
  const out = new Float32Array(res * res * 4);
  const rowU16 = bytesPerRow / 2;
  for (let y = 0; y < res; y++) {
    const srcRow = y * rowU16;
    const dstRow = y * res * 4;
    for (let x = 0; x < res; x++) {
      const s = srcRow + x * 4;
      const d = dstRow + x * 4;
      out[d + 0] = f16ToF32(raw[s + 0]);
      out[d + 1] = f16ToF32(raw[s + 1]);
      out[d + 2] = f16ToF32(raw[s + 2]);
      out[d + 3] = f16ToF32(raw[s + 3]);
    }
  }
  readBuf.unmap();
  readBuf.destroy();
  return out;
}

/** Creates the compute bind group for `caustic_photons.wgsl`. */
export function createCausticBindGroup(device, layout, paramsBuf, sceneBufs, accumBuf, ratioView) {
  return device.createBindGroup({
    layout,
    entries: [
      { binding: 0, resource: { buffer: paramsBuf } },
      { binding: 1, resource: { buffer: sceneBufs.bvh } },
      { binding: 2, resource: { buffer: sceneBufs.tri } },
      { binding: 3, resource: { buffer: sceneBufs.mat } },
      { binding: 4, resource: { buffer: accumBuf } },
      { binding: 5, resource: ratioView },
    ],
  });
}

/** Kicks off async GPU timestamp readback on a caustic engine. */
export function startCausticTimestampReadback(engine) {
  if (!engine._tsQueued || engine._tsPending || !engine._tsReadBuf) return;
  engine._tsQueued = false;
  engine._tsPending = true;
  engine._tsReadBuf.mapAsync(globalThis.GPUMapMode.READ)
    .then(() => {
      const ts = new BigUint64Array(engine._tsReadBuf.getMappedRange());
      const dtNs = ts[1] >= ts[0] ? Number(ts[1] - ts[0]) : 0;
      engine._tsReadBuf.unmap();
      if (dtNs > 0) engine.lastRebuildGpuMs = dtNs / 1e6;
    })
    .catch(() => {})
    .finally(() => { engine._tsPending = false; });
}

/** Safely destroys all GPU buffers, textures, and query sets held by a caustic engine. */
export function destroyCausticEngineResources(engine) {
  for (const res of [
    engine._paramsBuf,
    engine._accumBuf,
    engine._ratioTex,
    engine._tsQuerySet,
    engine._tsResolveBuf,
    engine._tsReadBuf,
    ...engine._ownedSceneBufs,
  ]) {
    try { res?.destroy?.(); } catch { /* ignore */ }
  }
  engine._ownedSceneBufs = [];
  engine._bindGroup = null;
  engine._ratioView = null;
}
