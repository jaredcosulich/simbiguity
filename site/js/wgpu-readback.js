// wgpu-readback.js — Async WebGPU texture readback helpers for pre-tonemap
// linear HDR (`rgba16float` -> RGB `Float32Array`), tone-mapped canvas RGBA8,
// scene depth (`depth32float`), and GPU frustum-cull / Hi-Z occlusion audit.

import {
  BOUNDS_ENTRY_FLOATS,
  INDIRECT_ARGS_U32S,
  cpuPlanesIntersectAabb,
  readSegmentIndirectArgs,
} from "./wgpu-cull.js";

function f16ToF32(h) {
  const s = (h & 0x8000) >> 15;
  const e = (h & 0x7c00) >> 10;
  const f = h & 0x03ff;
  if (e === 0) return (s ? -1 : 1) * Math.pow(2, -14) * (f / 1024);
  if (e === 0x1f) return f ? NaN : (s ? -Infinity : Infinity);
  return (s ? -1 : 1) * Math.pow(2, e - 15) * (1 + f / 1024);
}

function align256(n) {
  return (n + 255) & ~255;
}

/** Ensures a persistent offscreen canvas snapshot texture matches `width × height`. */
export function ensureCanvasSnapTexture(exec, width, height) {
  if (
    exec.canvasSnapTex &&
    exec.canvasSnapW === width &&
    exec.canvasSnapH === height
  ) {
    return exec.canvasSnapTex;
  }
  exec.canvasSnapTex?.destroy?.();
  const T = globalThis.GPUTextureUsage;
  exec.canvasSnapTex = exec.device.createTexture({
    label: "simbiguity-canvas-readback-snap",
    size: [width, height, 1],
    format: exec.format,
    usage: T.COPY_DST | T.COPY_SRC,
  });
  exec.canvasSnapW = width;
  exec.canvasSnapH = height;
  return exec.canvasSnapTex;
}

/** Reads the last pre-tonemap HDR offscreen target as top-down linear RGB floats. */
export async function readWgpuPreTonemapHdr(exec, targetId = exec.lastPreTonemapTargetId) {
  if (targetId === null || targetId === undefined) return null;
  const t = exec.targets.get(targetId);
  const tex = t?.textures?.[0];
  if (!tex || !t.width || !t.height) return null;

  const width = t.width;
  const height = t.height;
  const bytesPerRow = align256(width * 8);
  const bufSize = bytesPerRow * height;
  const U = globalThis.GPUBufferUsage;
  const readBuf = exec.device.createBuffer({
    label: "simbiguity-hdr-readback",
    size: bufSize,
    usage: U.COPY_DST | U.MAP_READ,
  });
  try {
    const enc = exec.device.createCommandEncoder();
    enc.copyTextureToBuffer(
      { texture: tex },
      { buffer: readBuf, bytesPerRow, rowsPerImage: height },
      [width, height, 1],
    );
    exec.device.queue.submit([enc.finish()]);
    await readBuf.mapAsync(globalThis.GPUMapMode.READ);
    const u16 = new Uint16Array(readBuf.getMappedRange());
    const strideU16 = bytesPerRow / 2;
    const rgb = new Float32Array(width * height * 3);
    let dst = 0;
    for (let y = 0; y < height; y++) {
      const row = y * strideU16;
      for (let x = 0; x < width; x++) {
        const s = row + x * 4;
        rgb[dst++] = f16ToF32(u16[s]);
        rgb[dst++] = f16ToF32(u16[s + 1]);
        rgb[dst++] = f16ToF32(u16[s + 2]);
      }
    }
    readBuf.unmap();
    return { width, height, rgb };
  } finally {
    readBuf.destroy();
  }
}

/** Reads the tone-mapped canvas output as top-down RGBA8 bytes. */
export async function readWgpuCanvasRgba(exec) {
  const tex = exec.canvasSnapTex ?? exec.context.getCurrentTexture();
  const width = Math.max(1, exec.canvasSnapTex ? exec.canvasSnapW : (exec.canvas.width | 0));
  const height = Math.max(1, exec.canvasSnapTex ? exec.canvasSnapH : (exec.canvas.height | 0));
  const bytesPerRow = align256(width * 4);
  const bufSize = bytesPerRow * height;
  const U = globalThis.GPUBufferUsage;
  const readBuf = exec.device.createBuffer({
    label: "simbiguity-canvas-readback",
    size: bufSize,
    usage: U.COPY_DST | U.MAP_READ,
  });
  const isBgra = String(exec.format || "").startsWith("bgra");
  try {
    const enc = exec.device.createCommandEncoder();
    enc.copyTextureToBuffer(
      { texture: tex },
      { buffer: readBuf, bytesPerRow, rowsPerImage: height },
      [width, height, 1],
    );
    exec.device.queue.submit([enc.finish()]);
    await readBuf.mapAsync(globalThis.GPUMapMode.READ);
    const src = new Uint8Array(readBuf.getMappedRange());
    const rgba = new Uint8Array(width * height * 4);
    let dst = 0;
    for (let y = 0; y < height; y++) {
      const row = y * bytesPerRow;
      for (let x = 0; x < width; x++) {
        const s = row + x * 4;
        if (isBgra) {
          rgba[dst++] = src[s + 2];
          rgba[dst++] = src[s + 1];
          rgba[dst++] = src[s];
          rgba[dst++] = src[s + 3];
        } else {
          rgba[dst++] = src[s];
          rgba[dst++] = src[s + 1];
          rgba[dst++] = src[s + 2];
          rgba[dst++] = src[s + 3];
        }
      }
    }
    readBuf.unmap();
    return { width, height, rgba };
  } finally {
    readBuf.destroy();
  }
}

/** Reads a scene render target's `depth32float` texture into a top-down `Float32Array`. */
export async function readWgpuSceneDepth(exec, targetId = 0) {
  const t = exec.targets?.get?.(targetId);
  if (!t || !t.hasDepth || !t.textures?.length) return null;
  const dTex = t.textures[t.textures.length - 1];
  const width = t.width;
  const height = t.height;
  if (!dTex || !width || !height) return null;

  const bytesPerRow = align256(width * 4);
  const bufSize = bytesPerRow * height;
  const U = globalThis.GPUBufferUsage;
  const readBuf = exec.device.createBuffer({
    label: "simbiguity-depth-readback",
    size: bufSize,
    usage: U.COPY_DST | U.MAP_READ,
  });
  try {
    const enc = exec.device.createCommandEncoder();
    enc.copyTextureToBuffer(
      { texture: dTex, aspect: "depth-only" },
      { buffer: readBuf, bytesPerRow, rowsPerImage: height },
      [width, height, 1],
    );
    exec.device.queue.submit([enc.finish()]);
    await readBuf.mapAsync(globalThis.GPUMapMode.READ);
    const src = new Float32Array(readBuf.getMappedRange());
    const stride = bytesPerRow / 4;
    const depth = new Float32Array(width * height);
    for (let y = 0; y < height; y++) {
      depth.set(src.subarray(y * stride, y * stride + width), y * width);
    }
    readBuf.unmap();
    return { width, height, depth };
  } finally {
    readBuf.destroy();
  }
}

/**
 * Estimates whether an AABB is fully occluded behind `depth` (`depth32float`,
 * WebGPU NDC z in `[0, 1]`) under column-major `vp16`. Returns `true` only when
 * all 8 corners lie in front of the near plane and every sampled texel inside
 * the projected screen rectangle has `storedDepth < minCornerDepth - eps`.
 */
export function isAabbOccludedByDepth(vp16, minX, minY, minZ, maxX, maxY, maxZ, depthBuf, width, height, eps = 1e-4) {
  let sx0 = Infinity;
  let sy0 = Infinity;
  let sx1 = -Infinity;
  let sy1 = -Infinity;
  let minDepth = Infinity;
  const xs = [minX, maxX];
  const ys = [minY, maxY];
  const zs = [minZ, maxZ];
  for (let ix = 0; ix < 2; ix++) {
    const x = xs[ix];
    for (let iy = 0; iy < 2; iy++) {
      const y = ys[iy];
      for (let iz = 0; iz < 2; iz++) {
        const z = zs[iz];
        const cx = vp16[0] * x + vp16[4] * y + vp16[8] * z + vp16[12];
        const cy = vp16[1] * x + vp16[5] * y + vp16[9] * z + vp16[13];
        const cz = vp16[2] * x + vp16[6] * y + vp16[10] * z + vp16[14];
        const cw = vp16[3] * x + vp16[7] * y + vp16[11] * z + vp16[15];
        if (cw <= 1e-5) return false;
        const invW = 1 / cw;
        const ndcX = cx * invW;
        const ndcY = cy * invW;
        const wgpuZ = (cz * invW) * 0.5 + 0.5;
        if (wgpuZ <= 0) return false;
        const px = (ndcX * 0.5 + 0.5) * width;
        const py = (0.5 - ndcY * 0.5) * height;
        if (px < sx0) sx0 = px;
        if (px > sx1) sx1 = px;
        if (py < sy0) sy0 = py;
        if (py > sy1) sy1 = py;
        if (wgpuZ < minDepth) minDepth = wgpuZ;
      }
    }
  }
  const ix0 = Math.max(0, Math.floor(sx0));
  const ix1 = Math.min(width - 1, Math.ceil(sx1));
  const iy0 = Math.max(0, Math.floor(sy0));
  const iy1 = Math.min(height - 1, Math.ceil(sy1));
  if (ix0 > ix1 || iy0 > iy1) return false;
  const stepX = Math.max(1, Math.floor((ix1 - ix0 + 1) / 8));
  const stepY = Math.max(1, Math.floor((iy1 - iy0 + 1) / 8));
  for (let y = iy0; y <= iy1; y += stepY) {
    const row = y * width;
    for (let x = ix0; x <= ix1; x += stepX) {
      if (depthBuf[row + x] >= minDepth - eps) return false;
    }
  }
  return true;
}

/**
 * Reads back GPU indirect-draw args for `segmentId`, verifies conservative
 * agreement against CPU `planes_intersect_aabb`, and measures the advisory
 * Hi-Z occludable fraction against the scene target's depth buffer.
 */
export async function evaluateSegmentCullAndHiz(exec, segmentId = 0, { depthTargetId = 0, includeHiz = true } = {}) {
  const rb = await readSegmentIndirectArgs(exec, segmentId);
  if (!rb || !rb.bounds || !rb.planes) return null;
  let cpuVisibleDropped = 0;
  let cpuKept = 0;
  let gpuKept = 0;
  let hizOccluded = 0;

  let depthInfo = null;
  const vp16 = exec.uniformBank?.[4]?.subarray?.(0, 16) ?? null;
  if (includeHiz && vp16) {
    try {
      depthInfo = await readWgpuSceneDepth(exec, depthTargetId);
    } catch {
      depthInfo = null;
    }
  }

  for (let i = 0; i < rb.drawCount; i++) {
    const bOff = i * BOUNDS_ENTRY_FLOATS;
    const minX = rb.bounds[bOff];
    const minY = rb.bounds[bOff + 1];
    const minZ = rb.bounds[bOff + 2];
    const maxX = rb.bounds[bOff + 4];
    const maxY = rb.bounds[bOff + 5];
    const maxZ = rb.bounds[bOff + 6];
    const cpuKeep = cpuPlanesIntersectAabb(rb.planes, minX, minY, minZ, maxX, maxY, maxZ);
    const gpuKeep = rb.args[i * INDIRECT_ARGS_U32S + 1] > 0;
    if (cpuKeep) cpuKept += 1;
    if (gpuKeep) gpuKept += 1;
    if (cpuKeep && !gpuKeep) cpuVisibleDropped += 1;
    if (gpuKeep && depthInfo && vp16) {
      if (isAabbOccludedByDepth(vp16, minX, minY, minZ, maxX, maxY, maxZ, depthInfo.depth, depthInfo.width, depthInfo.height)) {
        hizOccluded += 1;
      }
    }
  }

  return {
    segmentId,
    totalDraws: rb.drawCount,
    cpuKept,
    gpuKept,
    cpuVisibleDropped,
    hizOccluded,
    hizOccludableFraction: depthInfo && gpuKept > 0 ? hizOccluded / gpuKept : null,
    cullGpuMs: exec.lastCullGpuMs ?? null,
    segmentStats: exec.getSegmentStats?.() ?? null,
  };
}
