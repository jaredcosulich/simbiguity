// gl-readback.js — Pre-tonemap linear HDR target, GPU luminance-reduction
// target, and tone-mapped default framebuffer readback helpers for
// WebGL2Executor (top-down row-major order).

/** Render target id of Rust's `16 × 16` GPU luminance-reduction target (`LUM_REDUCE_TARGET`). */
export const LUM_REDUCE_TARGET_ID = 48;

/**
 * Reads back the `16 × 16` linear HDR luminance-reduction target
 * (`LUM_REDUCE_TARGET`, id 48) on `exec` into a top-down RGB `Float32Array`
 * suitable for Rust `LuminanceHistogram::from_exposed_rgb_flat`, or `null`
 * when unavailable. Reuses scratch buffers on `exec` to avoid per-frame GC.
 */
export function readLuminanceReductionFrame(exec) {
  const target = exec.targets?.get?.(LUM_REDUCE_TARGET_ID);
  if (!target || !target.fbo || !exec.supportsHdr) return null;
  const gl = exec.gl;
  const w = target.width;
  const h = target.height;
  if (w <= 0 || h <= 0) return null;
  const count = w * h;
  if (!exec._lumRaw || exec._lumRaw.length !== count * 4) {
    exec._lumRaw = new Float32Array(count * 4);
  }
  if (!exec._lumRgb || exec._lumRgb.length !== count * 3) {
    exec._lumRgb = new Float32Array(count * 3);
  }
  const raw = exec._lumRaw;
  const rgb = exec._lumRgb;
  const prev = exec.bound ? exec.bound.fbo : null;
  gl.bindFramebuffer(gl.FRAMEBUFFER, target.fbo);
  try {
    gl.readPixels(0, 0, w, h, gl.RGBA, gl.FLOAT, raw);
  } finally {
    gl.bindFramebuffer(gl.FRAMEBUFFER, prev);
  }
  for (let y = 0; y < h; y++) {
    const srcRow = (h - 1 - y) * w * 4;
    const dstRow = y * w * 3;
    for (let x = 0; x < w; x++) {
      rgb[dstRow + x * 3] = raw[srcRow + x * 4];
      rgb[dstRow + x * 3 + 1] = raw[srcRow + x * 4 + 1];
      rgb[dstRow + x * 3 + 2] = raw[srcRow + x * 4 + 2];
    }
  }
  return { width: w, height: h, targetId: LUM_REDUCE_TARGET_ID, rgb };
}

/**
 * Reads back the linear HDR frame from the last pre-tonemap offscreen target
 * on `exec` (top-down row-major RGB `Float32Array`), or `null` when unavailable.
 */
export function readPreTonemapHdrFrame(exec) {
  const id = exec.lastPreTonemapTargetId ?? 0;
  const target = exec.targets.get(id);
  if (!target || !target.fbo || !exec.supportsHdr) return null;
  const gl = exec.gl;
  const w = target.width;
  const h = target.height;
  const raw = new Float32Array(w * h * 4);
  const prev = exec.bound ? exec.bound.fbo : null;
  gl.bindFramebuffer(gl.FRAMEBUFFER, target.fbo);
  try {
    gl.readPixels(0, 0, w, h, gl.RGBA, gl.FLOAT, raw);
  } finally {
    gl.bindFramebuffer(gl.FRAMEBUFFER, prev);
  }
  const rgb = new Float32Array(w * h * 3);
  for (let y = 0; y < h; y++) {
    const srcRow = (h - 1 - y) * w * 4;
    const dstRow = y * w * 3;
    for (let x = 0; x < w; x++) {
      rgb[dstRow + x * 3] = raw[srcRow + x * 4];
      rgb[dstRow + x * 3 + 1] = raw[srcRow + x * 4 + 1];
      rgb[dstRow + x * 3 + 2] = raw[srcRow + x * 4 + 2];
    }
  }
  return { width: w, height: h, targetId: id, rgb };
}

/**
 * Reads back the tone-mapped RGBA8 pixels from `exec.gl`'s default canvas
 * framebuffer in top-down row-major order.
 */
export function readCanvasRgbaFrame(exec) {
  const gl = exec.gl;
  const w = gl.drawingBufferWidth || gl.canvas?.width || 0;
  const h = gl.drawingBufferHeight || gl.canvas?.height || 0;
  if (w <= 0 || h <= 0) return { width: 0, height: 0, rgba: new Uint8Array(0) };
  const raw = new Uint8Array(w * h * 4);
  const prev = exec.bound ? exec.bound.fbo : null;
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  try {
    gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, raw);
  } finally {
    gl.bindFramebuffer(gl.FRAMEBUFFER, prev);
  }
  const rgba = new Uint8Array(w * h * 4);
  const rowBytes = w * 4;
  for (let y = 0; y < h; y++) {
    const srcOff = (h - 1 - y) * rowBytes;
    rgba.set(raw.subarray(srcOff, srcOff + rowBytes), y * rowBytes);
  }
  return { width: w, height: h, rgba };
}
