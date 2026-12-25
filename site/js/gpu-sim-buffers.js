// gpu-sim-buffers.js — Shared shader manifest, buffer alignment, dispatch sizing,
// double-buffered storage textures/buffers, and fixed-step accumulator for
// WebGPU compute grid simulations.

export const GPU_SIM_SHADERS = Object.freeze({
  ocean: "ocean_fft.wgsl",
  shallowWater: "shallow_water.wgsl",
  reactionDiffusion: "reaction_diffusion.wgsl",
  wildfire: "wildfire.wgsl",
  caustics: "caustics.wgsl",
  smoke3d: "smoke3d.wgsl",
});

/** Aligns a byte count up to a 4-byte boundary (minimum 4 bytes) for WebGPU buffers. */
export function align4(bytes) {
  return Math.max(4, Math.ceil(bytes / 4) * 4);
}

/** Computes 2D workgroup dispatch counts covering `(width, height)` for tile `(wx, wy)`. */
export function dispatchCount2d(width, height, wx = 16, wy = 16) {
  return [Math.max(1, Math.ceil(width / wx)), Math.max(1, Math.ceil(height / wy))];
}

/** Resolves `GPUTextureUsage` constants with numeric fallbacks for Node unit tests. */
export function gpuTextureUsage() {
  return globalThis.GPUTextureUsage ?? {
    COPY_SRC: 1,
    COPY_DST: 2,
    TEXTURE_BINDING: 4,
    STORAGE_BINDING: 8,
    RENDER_ATTACHMENT: 16,
  };
}

/** Resolves `GPUBufferUsage` constants with numeric fallbacks for Node unit tests. */
export function gpuBufferUsage() {
  return globalThis.GPUBufferUsage ?? {
    MAP_READ: 1,
    COPY_SRC: 4,
    COPY_DST: 8,
    UNIFORM: 0x40,
    STORAGE: 0x80,
    QUERY_RESOLVE: 0x200,
  };
}

/** Resolves `GPUMapMode.READ` with a numeric fallback for Node unit tests. */
export function gpuMapReadMode() {
  return globalThis.GPUMapMode?.READ ?? 1;
}

/**
 * Double-buffered 2D storage texture (`ping` / `pong`) supporting both
 * `TEXTURE_BINDING` (read via `textureLoad` / sampling) and `STORAGE_BINDING`
 * (write via `textureStore`) with zero CPU copies between steps.
 */
export class DoubleBufferedTexture {
  constructor(device, { width, height, format = "rgba32float", extraUsage = 0, label = "sim-pingpong" }) {
    const U = gpuTextureUsage();
    const usage = U.TEXTURE_BINDING | U.STORAGE_BINDING | U.COPY_DST | U.COPY_SRC | extraUsage;
    this.device = device;
    this.width = width;
    this.height = height;
    this.format = format;
    this.index = 0;
    this.textures = [
      device.createTexture({ label: `${label}-a`, size: [width, height, 1], format, usage }),
      device.createTexture({ label: `${label}-b`, size: [width, height, 1], format, usage }),
    ];
    this.views = [this.textures[0].createView(), this.textures[1].createView()];
  }

  get currentTexture() { return this.textures[this.index]; }
  get nextTexture() { return this.textures[1 - this.index]; }
  get currentView() { return this.views[this.index]; }
  get nextView() { return this.views[1 - this.index]; }

  /** Uploads initial typed-array texels directly into the active (`current`) texture. */
  upload(data, bytesPerTexel) {
    const bytes = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    this.device.queue.writeTexture(
      { texture: this.currentTexture },
      bytes,
      { bytesPerRow: this.width * bytesPerTexel, rowsPerImage: this.height },
      [this.width, this.height, 1],
    );
  }

  swap() {
    this.index = 1 - this.index;
  }

  destroy() {
    this.textures[0]?.destroy?.();
    this.textures[1]?.destroy?.();
  }
}

/** Double-buffered GPU storage buffer (`ping` / `pong`). */
export class DoubleBufferedBuffer {
  constructor(device, { byteLength, extraUsage = 0, label = "sim-buf" }) {
    const U = gpuBufferUsage();
    const size = align4(byteLength);
    const usage = U.STORAGE | U.COPY_DST | U.COPY_SRC | extraUsage;
    this.device = device;
    this.byteLength = size;
    this.index = 0;
    this.buffers = [
      device.createBuffer({ label: `${label}-a`, size, usage }),
      device.createBuffer({ label: `${label}-b`, size, usage }),
    ];
  }

  get current() { return this.buffers[this.index]; }
  get next() { return this.buffers[1 - this.index]; }

  upload(typedArray) {
    const bytes = new Uint8Array(typedArray.buffer, typedArray.byteOffset, typedArray.byteLength);
    this.device.queue.writeBuffer(this.current, 0, bytes);
  }

  swap() {
    this.index = 1 - this.index;
  }

  destroy() {
    this.buffers[0]?.destroy?.();
    this.buffers[1]?.destroy?.();
  }
}

/**
 * Fixed-step accumulator driving deterministic fixed-dt GPU compute substeps
 * per display frame with a configurable substep ceiling.
 */
export class FixedStepDispatcher {
  constructor({ fixedDt = 1 / 60, maxSubsteps = 8 } = {}) {
    this.fixedDt = fixedDt;
    this.maxSubsteps = maxSubsteps;
    this.accumulator = 0;
    this.totalTime = 0;
    this.totalSteps = 0;
  }

  reset(time = 0) {
    this.accumulator = 0;
    this.totalTime = time;
    this.totalSteps = 0;
  }

  /** Consumes `frameDt` seconds and invokes `stepFn(fixedDt, stepIndex)` for each whole substep. */
  advance(frameDt, stepFn) {
    if (!Number.isFinite(frameDt) || frameDt <= 0) return 0;
    this.accumulator = Math.min(this.accumulator + frameDt, this.fixedDt * this.maxSubsteps);
    let ran = 0;
    while (this.accumulator >= this.fixedDt - 1e-12 && ran < this.maxSubsteps) {
      this.accumulator = Math.max(0, this.accumulator - this.fixedDt);
      this.totalTime += this.fixedDt;
      this.totalSteps += 1;
      stepFn(this.fixedDt, this.totalSteps);
      ran += 1;
    }
    return ran;
  }
}
