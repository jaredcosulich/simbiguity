// webgpu-photo-reference.js — Deterministic full-resolution WebGPU reference
// mode and `SBF3` linear HDR float-image codec shared with `simbiguity-reference`.

/** Target reference width in pixels for full-resolution flagship scoring. */
export const REFERENCE_WIDTH = 1280;
/** Target reference height in pixels for full-resolution flagship scoring. */
export const REFERENCE_HEIGHT = 720;
/** Minimum samples per pixel for high-sample WebGPU path-traced references. */
export const REFERENCE_SAMPLES = 1024;

/** 4-byte ASCII magic header for deterministic little-endian linear HDR float images. */
export const FLOAT_IMAGE_MAGIC = "SBF3";
/** Byte length of the `SBF3` header (5 x 4-byte words). */
export const FLOAT_IMAGE_HEADER_BYTES = 20;

/**
 * Converts a GPU `accum` buffer (`vec4<f32>` per pixel: `rgb_sum`, `sample_count`)
 * into an interleaved top-down linear RGB `Float32Array` (`width * height * 3`).
 */
export function accumToLinearRgb(accumFloats, width, height) {
  const count = Math.max(0, (width | 0) * (height | 0));
  const rgb = new Float32Array(count * 3);
  for (let i = 0; i < count; i++) {
    const base4 = i * 4;
    const base3 = i * 3;
    const w = accumFloats[base4 + 3] || 0;
    const inv = w > 0 ? 1 / w : 0;
    rgb[base3] = (accumFloats[base4] || 0) * inv;
    rgb[base3 + 1] = (accumFloats[base4 + 1] || 0) * inv;
    rgb[base3 + 2] = (accumFloats[base4 + 2] || 0) * inv;
  }
  return rgb;
}

/**
 * Encodes linear HDR RGB floats (`width * height * 3`) into the deterministic
 * little-endian `SBF3` binary format decoded by `simbiguity_reference::FloatImage`.
 */
export function encodeFloatImage({ width, height, exposureScale = 1.0, rgb }) {
  const w = Math.max(0, width | 0);
  const h = Math.max(0, height | 0);
  const expected = w * h * 3;
  if (!rgb || rgb.length < expected) {
    throw new RangeError(`encodeFloatImage expected at least ${expected} floats, got ${rgb?.length ?? 0}`);
  }
  const out = new Uint8Array(FLOAT_IMAGE_HEADER_BYTES + expected * 4);
  const view = new DataView(out.buffer, out.byteOffset, out.byteLength);
  out[0] = FLOAT_IMAGE_MAGIC.charCodeAt(0);
  out[1] = FLOAT_IMAGE_MAGIC.charCodeAt(1);
  out[2] = FLOAT_IMAGE_MAGIC.charCodeAt(2);
  out[3] = FLOAT_IMAGE_MAGIC.charCodeAt(3);
  view.setUint32(4, 1, true);
  view.setUint32(8, w >>> 0, true);
  view.setUint32(12, h >>> 0, true);
  view.setFloat32(16, exposureScale, true);
  for (let i = 0; i < expected; i++) {
    view.setFloat32(FLOAT_IMAGE_HEADER_BYTES + i * 4, rgb[i], true);
  }
  return out;
}

/**
 * Decodes an `SBF3` binary float-image buffer into `{ width, height, exposureScale, rgb }`.
 */
export function decodeFloatImage(bufferOrView) {
  const bytes =
    bufferOrView instanceof Uint8Array
      ? bufferOrView
      : ArrayBuffer.isView(bufferOrView)
        ? new Uint8Array(bufferOrView.buffer, bufferOrView.byteOffset, bufferOrView.byteLength)
        : bufferOrView instanceof ArrayBuffer
          ? new Uint8Array(bufferOrView)
          : null;
  if (!bytes || bytes.byteLength < FLOAT_IMAGE_HEADER_BYTES) {
    throw new Error("SBF3 float image header truncated");
  }
  const magic = String.fromCharCode(bytes[0], bytes[1], bytes[2], bytes[3]);
  if (magic !== FLOAT_IMAGE_MAGIC) {
    throw new Error(`Invalid SBF3 float image magic: ${magic}`);
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const version = view.getUint32(4, true);
  if (version !== 1) {
    throw new Error(`Unsupported SBF3 float image version: ${version}`);
  }
  const width = view.getUint32(8, true);
  const height = view.getUint32(12, true);
  const exposureScale = view.getFloat32(16, true);
  const expectedBytes = FLOAT_IMAGE_HEADER_BYTES + width * height * 12;
  if (bytes.byteLength !== expectedBytes) {
    throw new Error(`SBF3 payload length mismatch: expected ${expectedBytes}, got ${bytes.byteLength}`);
  }
  const rgb = new Float32Array(width * height * 3);
  for (let i = 0; i < rgb.length; i++) {
    rgb[i] = view.getFloat32(FLOAT_IMAGE_HEADER_BYTES + i * 4, true);
  }
  return { width, height, exposureScale, rgb };
}

/**
 * Copies the accumulated linear HDR `vec4<f32>` buffer (`frame.accumBuf`) out
 * of GPU memory via a temporary staging buffer and encodes an `SBF3` payload.
 */
export async function readAccumFloatImage(device, frame, width, height, exposureScale) {
  const U = globalThis.GPUBufferUsage;
  const byteLen = width * height * 16;
  const staging = device.createBuffer({ size: byteLen, usage: U.COPY_DST | U.MAP_READ });
  try {
    const encoder = device.createCommandEncoder();
    encoder.copyBufferToBuffer(frame.accumBuf, 0, staging, 0, byteLen);
    device.queue.submit([encoder.finish()]);
    await staging.mapAsync(globalThis.GPUMapMode.READ);
    const raw = new Float32Array(staging.getMappedRange(0, byteLen).slice(0));
    staging.unmap();
    const rgb = accumToLinearRgb(raw, width, height);
    const floatBytes = encodeFloatImage({ width, height, exposureScale, rgb });
    return { width, height, exposureScale, rgb, floatBytes };
  } finally {
    try { staging.destroy?.(); } catch { /* ignore */ }
  }
}

/**
 * Drives a `WebGpuPhotoExecutor` in deterministic reference mode: uploads a
 * packed `WGPT` scene, resets progressive accumulation with a fixed seed,
 * resolution, and sample count, steps passes in batches, and reads back BOTH
 * the linear HDR float image (`SBF3`) and the tonemapped RGBA8 frame.
 */
export async function renderReferenceFrame(
  executor,
  {
    sceneBytes,
    meta,
    width = REFERENCE_WIDTH,
    height = REFERENCE_HEIGHT,
    samples = REFERENCE_SAMPLES,
    seed = 0,
    batchSize = 16,
    onProgress = null,
  },
) {
  if (!executor) throw new Error("renderReferenceFrame requires a WebGpuPhotoExecutor");
  const w = Math.max(1, width | 0);
  const h = Math.max(1, height | 0);
  const totalSamples = Math.max(1, samples | 0);
  const chunk = Math.max(1, batchSize | 0);
  const fixedSeed = seed >>> 0;

  if (sceneBytes) {
    executor.uploadScene(sceneBytes);
  }
  executor.beginFrame({ width: w, height: h, meta, seed: fixedSeed });

  let completed = 0;
  while (completed < totalSamples) {
    const step = Math.min(chunk, totalSamples - completed);
    await executor.stepPass(step);
    completed += step;
    onProgress?.({ completed, total: totalSamples, fraction: completed / totalSamples });
  }

  const floatImg = await executor.readFloatImage();
  const rgba = await executor.readPixels();
  return {
    width: w,
    height: h,
    samples: totalSamples,
    seed: fixedSeed,
    exposureScale: floatImg.exposureScale,
    rgb: floatImg.rgb,
    floatBytes: floatImg.floatBytes,
    rgba,
    telemetry: executor.telemetry(),
  };
}
