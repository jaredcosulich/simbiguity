// wgpu-readback.js — Async WebGPU texture readback helpers for pre-tonemap
// linear HDR (`rgba16float` -> RGB `Float32Array`), tone-mapped canvas RGBA8,
// scene depth (`depth32float`), and GPU frustum-cull / Hi-Z occlusion audit.

import {
  evaluateSegmentCullAndHiz,
  isAabbOccludedByDepth,
  readWgpuSceneDepth,
} from "./wgpu-readback-hiz.js";

export {
  evaluateSegmentCullAndHiz,
  isAabbOccludedByDepth,
  readWgpuSceneDepth,
};

/** Render target id of Rust's `16 × 16` GPU luminance-reduction target (`LUM_REDUCE_TARGET`). */
export const LUM_REDUCE_TARGET_ID = 48;

/**
 * Non-blocking readback of the `16 × 16` GPU luminance-reduction target
 * (`LUM_REDUCE_TARGET`, id 48): returns the most recently completed RGB
 * reduction frame (or `null` before the first completes) and schedules one
 * async copy when idle so live frames never stall.
 */
export function readWgpuLuminanceReduction(exec) {
  if (!exec?._lumReadPending && exec?.targets?.has?.(LUM_REDUCE_TARGET_ID)) {
    exec._lumReadPending = true;
    void readWgpuPreTonemapHdr(exec, LUM_REDUCE_TARGET_ID)
      .then((frame) => {
        if (frame) {
          exec._lastLumReduction = { ...frame, targetId: LUM_REDUCE_TARGET_ID };
        }
      })
      .catch(() => {})
      .finally(() => {
        exec._lumReadPending = false;
      });
  }
  return exec?._lastLumReduction ?? null;
}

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
