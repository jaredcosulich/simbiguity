// wgpu-cull.js — GPU frustum-culling compute pipeline, per-segment indirect
// draw buffers, timestamp telemetry, and readback helpers for `WebGPUExecutor`.

/** Byte size of the `CullParams` uniform block (6 × vec4 + 4 × u32). */
export const CULL_PARAMS_BYTES = 112;

/** Number of `f32` words per `DrawBoundsEntry` (2 × vec4 = 32 bytes). */
export const BOUNDS_ENTRY_FLOATS = 8;

/** Number of `u32` words per `DrawIndexedIndirectArgs` (20 bytes). */
export const INDIRECT_ARGS_U32S = 5;

/** Maximum cull dispatches timestamped per frame (2 queries each). */
const MAX_CULL_TIMESTAMP_DISPATCHES = 16;

/** Inline fallback copy of `cull.wgsl` when `exec.sources` omits it (e.g. unit tests). */
export const DEFAULT_CULL_WGSL = `
struct CullParams {
  planes: array<vec4<f32>, 6>,
  drawCount: u32,
  _pad0: u32,
  _pad1: u32,
  _pad2: u32,
};
struct DrawBoundsEntry {
  minAndCount: vec4<f32>,
  maxAndFirst: vec4<f32>,
};
struct DrawIndexedIndirectArgs {
  indexCount: u32,
  instanceCount: u32,
  firstIndex: u32,
  baseVertex: i32,
  firstInstance: u32,
};
@group(0) @binding(0) var<uniform> params: CullParams;
@group(0) @binding(1) var<storage, read> bounds: array<DrawBoundsEntry>;
@group(0) @binding(2) var<storage, read_write> indirectArgs: array<DrawIndexedIndirectArgs>;
@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let idx = gid.x;
  if (idx >= params.drawCount) { return; }
  let entry = bounds[idx];
  let bmin = entry.minAndCount.xyz;
  let bmax = entry.maxAndFirst.xyz;
  let indexCount = bitcast<u32>(entry.minAndCount.w);
  let firstIndex = bitcast<u32>(entry.maxAndFirst.w);
  var visible = bmin.x <= bmax.x && bmin.y <= bmax.y && bmin.z <= bmax.z;
  if (visible) {
    let absMax = max(abs(bmin), abs(bmax));
    for (var i = 0u; i < 6u; i = i + 1u) {
      let p = params.planes[i];
      let px = select(bmin.x, bmax.x, p.x >= 0.0);
      let py = select(bmin.y, bmax.y, p.y >= 0.0);
      let pz = select(bmin.z, bmax.z, p.z >= 0.0);
      let l1 = abs(p.x) + abs(p.y) + abs(p.z);
      let eps = 2e-4 * l1 + 1e-5 * (abs(p.w) + dot(abs(p.xyz), absMax));
      if (p.x * px + p.y * py + p.z * pz + p.w < -eps) {
        visible = false;
        break;
      }
    }
  }
  indirectArgs[idx].indexCount = indexCount;
  indirectArgs[idx].instanceCount = select(0u, 1u, visible);
  indirectArgs[idx].firstIndex = firstIndex;
  indirectArgs[idx].baseVertex = 0;
  indirectArgs[idx].firstInstance = 0u;
}
`;

/**
 * Lazily compiles `cull.wgsl` and builds the compute pipeline and optional
 * timestamp query buffers on `exec`. Returns `null` if the mock device does
 * not implement `createComputePipeline`.
 */
export function ensureCullPipeline(exec) {
  if (exec.cullPipeline) return exec.cullPipeline;
  const device = exec.device;
  if (typeof device.createComputePipeline !== "function") return null;

  const C = globalThis.GPUShaderStage?.COMPUTE ?? 4;
  const bgl = device.createBindGroupLayout({
    label: "simbiguity-cull-bgl",
    entries: [
      { binding: 0, visibility: C, buffer: { type: "uniform", minBindingSize: CULL_PARAMS_BYTES } },
      { binding: 1, visibility: C, buffer: { type: "read-only-storage" } },
      { binding: 2, visibility: C, buffer: { type: "storage" } },
    ],
  });
  const layout = device.createPipelineLayout({
    label: "simbiguity-cull-layout",
    bindGroupLayouts: [bgl],
  });
  const code = exec.sources?.["cull.wgsl"] || DEFAULT_CULL_WGSL;
  const module = device.createShaderModule({ label: "cull.wgsl", code });
  const pipeline = device.createComputePipeline({
    label: "simbiguity-cull-pipeline",
    layout,
    compute: { module, entryPoint: "cs_main" },
  });

  exec.cullBindGroupLayout = bgl;
  exec.cullPipeline = pipeline;

  if (
    exec.hasTimestampQuery &&
    !exec.cullTimestampQuerySet &&
    typeof device.createQuerySet === "function"
  ) {
    const U = globalThis.GPUBufferUsage;
    const queryCount = MAX_CULL_TIMESTAMP_DISPATCHES * 2;
    exec.cullTimestampQuerySet = device.createQuerySet({ type: "timestamp", count: queryCount });
    exec.cullTimestampResolveBuf = device.createBuffer({
      label: "simbiguity-cull-ts-resolve",
      size: queryCount * 8,
      usage: U.QUERY_RESOLVE | U.COPY_SRC,
    });
    exec.cullTimestampReadBuf = device.createBuffer({
      label: "simbiguity-cull-ts-read",
      size: queryCount * 8,
      usage: U.COPY_DST | U.MAP_READ,
    });
    exec.cullTimestampPending = false;
  }

  return pipeline;
}

/** Allocates per-segment bounds, indirect-args, and cull-params GPU buffers + bind group. */
export function createSegmentCullResources(exec, drawCount) {
  const U = globalThis.GPUBufferUsage;
  const count = Math.max(1, drawCount | 0);
  const boundsBytes = count * BOUNDS_ENTRY_FLOATS * 4;
  const indirectBytes = count * INDIRECT_ARGS_U32S * 4;
  const indirectUsage = (U.INDIRECT ?? 0x0100) | U.STORAGE | U.COPY_DST | U.COPY_SRC;

  const boundsBuffer = exec.device.createBuffer({
    label: "simbiguity-seg-bounds",
    size: boundsBytes,
    usage: U.STORAGE | U.COPY_DST,
  });
  const indirectArgsBuffer = exec.device.createBuffer({
    label: "simbiguity-seg-indirect",
    size: indirectBytes,
    usage: indirectUsage,
  });
  const cullParamsBuffer = exec.device.createBuffer({
    label: "simbiguity-seg-cull-params",
    size: CULL_PARAMS_BYTES,
    usage: U.UNIFORM | U.COPY_DST,
  });
  const cullParamsBuf = new ArrayBuffer(CULL_PARAMS_BYTES);
  const cullParamsF32 = new Float32Array(cullParamsBuf);
  const cullParamsU32 = new Uint32Array(cullParamsBuf);

  const pipeline = ensureCullPipeline(exec);
  const cullBindGroup =
    pipeline && exec.cullBindGroupLayout
      ? exec.device.createBindGroup({
          label: "simbiguity-seg-cull-bg",
          layout: exec.cullBindGroupLayout,
          entries: [
            { binding: 0, resource: { buffer: cullParamsBuffer, offset: 0, size: CULL_PARAMS_BYTES } },
            { binding: 1, resource: { buffer: boundsBuffer, offset: 0, size: boundsBytes } },
            { binding: 2, resource: { buffer: indirectArgsBuffer, offset: 0, size: indirectBytes } },
          ],
        })
      : null;

  return {
    boundsBuffer,
    boundsCpu: new Float32Array(count * BOUNDS_ENTRY_FLOATS),
    indirectArgsBuffer,
    cullParamsBuffer,
    cullParamsBuf,
    cullParamsF32,
    cullParamsU32,
    cullBindGroup,
    lastCullPlanes: new Float32Array(24),
    hasLastCullPlanes: false,
  };
}

/**
 * Dispatches `cull.wgsl` on `frame.encoder` (must be called while no render
 * pass is open) for segment `seg` against 6 frustum planes at `planesSrc[planesOffset..+24]`.
 */
export function dispatchSegmentCull(exec, frame, seg, planesSrc, planesOffset = 0) {
  if (!seg || seg.drawCount <= 0 || !seg.cullParamsBuffer) return false;
  for (let k = 0; k < 24; k++) {
    const v = planesSrc[planesOffset + k];
    seg.cullParamsF32[k] = v;
    seg.lastCullPlanes[k] = v;
  }
  seg.hasLastCullPlanes = true;
  seg.cullParamsU32[24] = seg.drawCount >>> 0;
  seg.cullParamsU32[25] = 0;
  seg.cullParamsU32[26] = 0;
  seg.cullParamsU32[27] = 0;

  exec.device.queue.writeBuffer(seg.cullParamsBuffer, 0, seg.cullParamsBuf);

  const pipeline = ensureCullPipeline(exec);
  if (!pipeline || !seg.cullBindGroup || typeof frame.encoder.beginComputePass !== "function") {
    return false;
  }

  const desc = {};
  if (
    exec.cullTimestampQuerySet &&
    !exec.cullTimestampPending &&
    (frame.cullDispatchCount ?? 0) < MAX_CULL_TIMESTAMP_DISPATCHES
  ) {
    const idx = (frame.cullDispatchCount ?? 0) * 2;
    desc.timestampWrites = {
      querySet: exec.cullTimestampQuerySet,
      beginningOfPassWriteIndex: idx,
      endOfPassWriteIndex: idx + 1,
    };
    frame.cullTimestampCount = idx + 2;
  }
  frame.cullDispatchCount = (frame.cullDispatchCount ?? 0) + 1;

  const cpass = frame.encoder.beginComputePass(desc);
  cpass.setPipeline(pipeline);
  cpass.setBindGroup(0, seg.cullBindGroup);
  cpass.dispatchWorkgroups(Math.ceil(seg.drawCount / 64), 1, 1);
  cpass.end();
  frame.hasOps = true;
  exec.segmentStats.cullDispatches += 1;
  return true;
}

/** Resolves any cull compute timestamps recorded on `frame` before queue submit. */
export function resolveCullTimestamps(exec, frame) {
  const count = frame.cullTimestampCount ?? 0;
  if (count <= 0 || !exec.cullTimestampQuerySet || exec.cullTimestampPending) return;
  frame.encoder.resolveQuerySet(exec.cullTimestampQuerySet, 0, count, exec.cullTimestampResolveBuf, 0);
  frame.encoder.copyBufferToBuffer(exec.cullTimestampResolveBuf, 0, exec.cullTimestampReadBuf, 0, count * 8);
}

/** Starts asynchronous GPU readback of total cull compute pass duration in ms. */
export function startCullTimestampReadback(exec, count) {
  if (count <= 0 || !exec.cullTimestampReadBuf || exec.cullTimestampPending) return;
  exec.cullTimestampPending = true;
  exec.cullTimestampReadBuf
    .mapAsync(globalThis.GPUMapMode.READ)
    .then(() => {
      const ts = new BigUint64Array(exec.cullTimestampReadBuf.getMappedRange(0, count * 8));
      let totalNs = 0;
      for (let i = 0; i < count; i += 2) {
        if (ts[i + 1] >= ts[i]) totalNs += Number(ts[i + 1] - ts[i]);
      }
      exec.cullTimestampReadBuf.unmap();
      exec.lastCullGpuMs = totalNs / 1e6;
    })
    .catch(() => {})
    .finally(() => {
      exec.cullTimestampPending = false;
    });
}

/**
 * CPU twin of Rust `planes_intersect_aabb` (`shadow_cache.rs`): returns `true`
 * when the AABB `[minX..maxZ]` intersects all 6 inward-facing planes in `planes24`.
 */
export function cpuPlanesIntersectAabb(planes24, minX, minY, minZ, maxX, maxY, maxZ, eps = 1e-4) {
  if (minX > maxX || minY > maxY || minZ > maxZ) return false;
  for (let i = 0; i < 6; i++) {
    const base = i * 4;
    const a = planes24[base];
    const b = planes24[base + 1];
    const c = planes24[base + 2];
    const w = planes24[base + 3];
    const px = a >= 0 ? maxX : minX;
    const py = b >= 0 ? maxY : minY;
    const pz = c >= 0 ? maxZ : minZ;
    const margin = eps * (Math.abs(a) + Math.abs(b) + Math.abs(c));
    if (a * px + b * py + c * pz + w < -margin) return false;
  }
  return true;
}

/**
 * Reads back the GPU `DrawIndexedIndirectArgs` (`Uint32Array`, 5 words per draw)
 * for cached segment `segmentId`, along with its CPU-stored bounds and last cull
 * planes, so real-GPU tests can verify GPU culling agrees with `planes_intersect_aabb`.
 */
export async function readSegmentIndirectArgs(exec, segmentId) {
  const seg = exec.segments?.get?.(segmentId);
  if (!seg || !seg.indirectArgsBuffer || seg.drawCount <= 0) return null;
  const U = globalThis.GPUBufferUsage;
  const byteLength = seg.drawCount * INDIRECT_ARGS_U32S * 4;
  const readBuf = exec.device.createBuffer({
    label: "simbiguity-seg-indirect-readback",
    size: byteLength,
    usage: U.COPY_DST | U.MAP_READ,
  });
  const enc = exec.device.createCommandEncoder();
  enc.copyBufferToBuffer(seg.indirectArgsBuffer, 0, readBuf, 0, byteLength);
  exec.device.queue.submit([enc.finish()]);
  await readBuf.mapAsync(globalThis.GPUMapMode.READ);
  const args = new Uint32Array(readBuf.getMappedRange()).slice();
  readBuf.unmap();
  readBuf.destroy();
  return {
    segmentId,
    drawCount: seg.drawCount,
    args,
    bounds: seg.boundsCpu ? seg.boundsCpu.slice() : null,
    planes: seg.hasLastCullPlanes ? seg.lastCullPlanes.slice() : null,
  };
}

/** Destroys cull compute timestamp buffers on executor teardown. */
export function destroyCullResources(exec) {
  for (const b of [
    exec.cullTimestampQuerySet,
    exec.cullTimestampResolveBuf,
    exec.cullTimestampReadBuf,
  ]) {
    b?.destroy?.();
  }
  exec.cullTimestampQuerySet = null;
  exec.cullTimestampResolveBuf = null;
  exec.cullTimestampReadBuf = null;
  exec.cullPipeline = null;
  exec.cullBindGroupLayout = null;
}
