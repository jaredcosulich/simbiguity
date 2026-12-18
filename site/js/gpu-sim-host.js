// gpu-sim-host.js — Shared WebGPU compute host owning cached shader modules,
// compute pipelines, optional timestamp-query instrumentation, and zero-readback
// renderer texture hand-off.

import {
  DoubleBufferedBuffer,
  DoubleBufferedTexture,
  align4,
  gpuBufferUsage,
  gpuMapReadMode,
  gpuTextureUsage,
} from "./gpu-sim-buffers.js";
import {
  readFloat32Buffer,
  readRgba32fTexture,
  readRgba8Texture,
} from "./gpu-sim-readback.js";

/** Fetches a WGSL compute shader text from `site/js/shaders/wgsl/<name>`. */
export async function fetchComputeWgsl(name, { baseUrl = import.meta.url, fetchImpl = globalThis.fetch } = {}) {
  const res = await fetchImpl(new URL(`./shaders/wgsl/${name}`, baseUrl));
  if (!res.ok) throw new Error(`Failed to fetch WGSL compute shader ${name}: HTTP ${res.status}`);
  return res.text();
}

/** Allocates optional WebGPU timestamp-query resources when supported by `device`. */
function createTimestampResources(device) {
  if (!Boolean(device.features?.has?.("timestamp-query")) || typeof device.createQuerySet !== "function") {
    return { hasTimestampQuery: false, tsQuerySet: null, tsResolveBuf: null, tsReadBuf: null };
  }
  const U = gpuBufferUsage();
  return {
    hasTimestampQuery: true,
    tsQuerySet: device.createQuerySet({ type: "timestamp", count: 2 }),
    tsResolveBuf: device.createBuffer({ size: 16, usage: U.QUERY_RESOLVE | U.COPY_SRC }),
    tsReadBuf: device.createBuffer({ size: 16, usage: U.COPY_DST | U.MAP_READ }),
  };
}

/** Submits `encoder` and schedules asynchronous GPU timestamp readback when timed. */
function submitHostEncoderWithTimestamps(host, encoder, timed) {
  if (timed && host.tsQuerySet && !host.tsPending) {
    encoder.resolveQuerySet(host.tsQuerySet, 0, 2, host.tsResolveBuf, 0);
    encoder.copyBufferToBuffer(host.tsResolveBuf, 0, host.tsReadBuf, 0, 16);
  }
  host.device.queue.submit([encoder.finish()]);
  if (timed && host.tsQuerySet && !host.tsPending) {
    host.tsPending = true;
    host.tsReadBuf
      .mapAsync(gpuMapReadMode())
      .then(() => {
        const ts = new BigUint64Array(host.tsReadBuf.getMappedRange());
        const dtNs = ts[1] >= ts[0] ? Number(ts[1] - ts[0]) : 0;
        host.tsReadBuf.unmap();
        if (dtNs > 0) host.lastGpuStepMs = dtNs / 1e6;
      })
      .catch(() => {})
      .finally(() => { host.tsPending = false; });
  }
}

/**
 * Shared WebGPU compute host owning cached shader modules, compute pipelines,
 * optional timestamp-query instrumentation, renderer texture hand-off, and
 * diagnostic readback delegates (used only by parity tests, never live frames).
 */
export class GpuSimHost {
  constructor(device, { adapter = null, adapterInfo = null, shaderSources = {}, shaderBaseUrl = import.meta.url, fetchImpl = globalThis.fetch } = {}) {
    if (!device) throw new Error("GpuSimHost requires a WebGPU GPUDevice");
    this.device = device;
    this.adapter = adapter;
    this.adapterInfo = adapterInfo ?? adapter?.info ?? null;
    this.shaderSources = { ...shaderSources };
    this.shaderBaseUrl = shaderBaseUrl;
    this.fetchImpl = fetchImpl;
    this.modules = new Map();
    this.pipelines = new Map();
    this.attachedSlots = new Set();
    Object.assign(this, createTimestampResources(device));
    this.tsPending = false;
    this.lastGpuStepMs = null;
  }

  /** Loads and compiles WGSL compute shader `name`, verifying zero compilation errors. */
  async loadModule(name) {
    if (this.modules.has(name)) return this.modules.get(name);
    let code = this.shaderSources[name];
    if (!code) {
      code = await fetchComputeWgsl(name, { baseUrl: this.shaderBaseUrl, fetchImpl: this.fetchImpl });
      this.shaderSources[name] = code;
    }
    const mod = this.device.createShaderModule({ label: `sim-wgsl-${name}`, code });
    if (typeof mod.getCompilationInfo === "function") {
      const info = await mod.getCompilationInfo();
      const errs = info.messages.filter((m) => m.type === "error");
      if (errs.length > 0) {
        throw new Error(
          `WGSL compute shader ${name} failed to compile: ${errs.map((e) => `L${e.lineNum}:${e.linePos} ${e.message}`).join("; ")}`,
        );
      }
    }
    this.modules.set(name, mod);
    return mod;
  }

  /** Creates or returns a cached `GPUComputePipeline` for `(shaderName, entryPoint)`. */
  async getPipeline(shaderName, entryPoint, layout = "auto") {
    const key = `${shaderName}:${entryPoint}:${layout === "auto" ? "auto" : "explicit"}`;
    if (this.pipelines.has(key)) return this.pipelines.get(key);
    const module = await this.loadModule(shaderName);
    const pipeline = this.device.createComputePipeline({
      label: `sim-pipe-${shaderName}-${entryPoint}`,
      layout,
      compute: { module, entryPoint },
    });
    this.pipelines.set(key, pipeline);
    return pipeline;
  }

  /** Creates a uniform buffer aligned to 16 bytes. */
  createUniformBuffer(byteLength, label = "sim-uniforms") {
    const size = Math.max(16, Math.ceil(byteLength / 16) * 16);
    const U = gpuBufferUsage();
    return this.device.createBuffer({ label, size, usage: U.UNIFORM | U.COPY_DST });
  }

  /** Creates a read/write GPU storage buffer. */
  createStorageBuffer(byteLength, label = "sim-storage") {
    const U = gpuBufferUsage();
    return this.device.createBuffer({ label, size: align4(byteLength), usage: U.STORAGE | U.COPY_DST | U.COPY_SRC });
  }

  /** Creates a renderable + compute-writable storage texture (`rgba8unorm` or `rgba16float`) for zero-readback hand-off. */
  createRenderStorageTexture(width, height, label = "sim-render-tex", format = "rgba8unorm") {
    const U = gpuTextureUsage();
    const texture = this.device.createTexture({
      label,
      size: [width, height, 1],
      format,
      usage: U.STORAGE_BINDING | U.TEXTURE_BINDING | U.COPY_SRC | U.COPY_DST,
    });
    return { texture, view: texture.createView(), width, height, format };
  }

  createPingPongTexture(width, height, format = "rgba32float", label = "sim-state") {
    return new DoubleBufferedTexture(this.device, { width, height, format, label });
  }

  createPingPongBuffer(byteLength, label = "sim-buf") {
    return new DoubleBufferedBuffer(this.device, { byteLength, label });
  }

  /** Hands off a GPU-computed texture directly to `WebGPUExecutor` texture slot `texId`. */
  handOffTexture(exec, texId, texEntry, srgb = false) {
    if (!exec || exec.backend !== "webgpu" || typeof exec.attachExternalTexture !== "function") return false;
    exec.attachExternalTexture(texId, texEntry.texture, texEntry.view, texEntry.width, texEntry.height, srgb);
    this.attachedSlots.add({ exec, texId });
    return true;
  }

  /** Detaches every external texture previously attached to `exec`. */
  detachAllFrom(exec) {
    if (!exec || typeof exec.detachExternalTexture !== "function") return;
    for (const slot of this.attachedSlots) {
      if (slot.exec === exec) {
        exec.detachExternalTexture(slot.texId);
        this.attachedSlots.delete(slot);
      }
    }
  }

  /** Begins a timestamp-instrumented compute pass when `timestamp-query` is available. */
  beginTimedComputePass(encoder, enableTiming = true) {
    if (enableTiming && this.tsQuerySet && !this.tsPending) {
      return {
        pass: encoder.beginComputePass({
          timestampWrites: { querySet: this.tsQuerySet, beginningOfPassWriteIndex: 0, endOfPassWriteIndex: 1 },
        }),
        timed: true,
      };
    }
    return { pass: encoder.beginComputePass(), timed: false };
  }

  /** Submits `encoder`, resolving optional GPU timestamps into `lastGpuStepMs`. */
  submitEncoder(encoder, timed = false) {
    submitHostEncoderWithTimestamps(this, encoder, timed);
  }

  readFloat32Buffer(srcBuffer, floatCount) { return readFloat32Buffer(this.device, srcBuffer, floatCount); }
  readRgba32fTexture(texture, width, height) { return readRgba32fTexture(this.device, texture, width, height); }
  readRgba8Texture(texture, width, height) { return readRgba8Texture(this.device, texture, width, height); }

  destroy() {
    for (const slot of this.attachedSlots) slot.exec?.detachExternalTexture?.(slot.texId);
    this.attachedSlots.clear();
    this.tsQuerySet?.destroy?.();
    this.tsResolveBuf?.destroy?.();
    this.tsReadBuf?.destroy?.();
    this.modules.clear();
    this.pipelines.clear();
  }
}
