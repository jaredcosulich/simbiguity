// gpu-sim-readback.js — Diagnostic GPU buffer/texture readback helpers used
// strictly by CPU–GPU parity verification tests (never live frames).

import { align4, gpuBufferUsage, gpuMapReadMode } from "./gpu-sim-buffers.js";

/** Reads `floatCount` floats back from a GPU storage buffer. */
export async function readFloat32Buffer(device, srcBuffer, floatCount) {
  const byteLength = align4(floatCount * 4);
  const U = gpuBufferUsage();
  const staging = device.createBuffer({
    size: byteLength,
    usage: U.COPY_DST | U.MAP_READ,
  });
  try {
    const enc = device.createCommandEncoder();
    enc.copyBufferToBuffer(srcBuffer, 0, staging, 0, byteLength);
    device.queue.submit([enc.finish()]);
    await staging.mapAsync(gpuMapReadMode());
    const out = new Float32Array(staging.getMappedRange().slice(0, floatCount * 4));
    staging.unmap();
    return out;
  } finally {
    staging.destroy();
  }
}

/** Reads an `rgba32float` GPU texture back as a flat `Float32Array` (width * height * 4). */
export async function readRgba32fTexture(device, texture, width, height) {
  const bytesPerRow = Math.ceil((width * 16) / 256) * 256;
  const U = gpuBufferUsage();
  const staging = device.createBuffer({
    size: bytesPerRow * height,
    usage: U.COPY_DST | U.MAP_READ,
  });
  try {
    const enc = device.createCommandEncoder();
    enc.copyTextureToBuffer(
      { texture },
      { buffer: staging, bytesPerRow, rowsPerImage: height },
      [width, height, 1],
    );
    device.queue.submit([enc.finish()]);
    await staging.mapAsync(gpuMapReadMode());
    const mapped = new Uint8Array(staging.getMappedRange());
    const out = new Float32Array(width * height * 4);
    const rowBytes = width * 16;
    const outBytes = new Uint8Array(out.buffer);
    for (let y = 0; y < height; y++) {
      outBytes.set(mapped.subarray(y * bytesPerRow, y * bytesPerRow + rowBytes), y * rowBytes);
    }
    staging.unmap();
    return out;
  } finally {
    staging.destroy();
  }
}

/** Reads an `rgba8unorm` GPU texture back as a `Uint8Array` (width * height * 4). */
export async function readRgba8Texture(device, texture, width, height) {
  const bytesPerRow = Math.ceil((width * 4) / 256) * 256;
  const U = gpuBufferUsage();
  const staging = device.createBuffer({
    size: bytesPerRow * height,
    usage: U.COPY_DST | U.MAP_READ,
  });
  try {
    const enc = device.createCommandEncoder();
    enc.copyTextureToBuffer(
      { texture },
      { buffer: staging, bytesPerRow, rowsPerImage: height },
      [width, height, 1],
    );
    device.queue.submit([enc.finish()]);
    await staging.mapAsync(gpuMapReadMode());
    const mapped = new Uint8Array(staging.getMappedRange());
    const out = new Uint8Array(width * height * 4);
    const rowBytes = width * 4;
    for (let y = 0; y < height; y++) {
      out.set(mapped.subarray(y * bytesPerRow, y * bytesPerRow + rowBytes), y * rowBytes);
    }
    staging.unmap();
    return out;
  } finally {
    staging.destroy();
  }
}
