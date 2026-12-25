// wgpu-gi-verify-walk.js — Browser-side WebGPU Dawn verification for
// `gi_firefly_clamp_bounds_outlier`, walking vs still per-pass GI timings,
// and walking-frame speckle fraction on the Flagship Period Room.

import { loadRender } from "./engines/render.js";
import { WebGPUExecutor } from "./webgpu-executor.js";
import { FIREFLY_CLAMP_MULT, GI_PARAMS_BYTES, RESERVOIR_STRIDE_BYTES } from "./wgpu-restir-gi-layout.js";

function bytesToBase64(bytes) {
  let out = "";
  for (let i = 0; i < bytes.length; i += 8192) {
    out += String.fromCharCode(...bytes.subarray(i, i + 8192));
  }
  return btoa(out);
}

function f16ToF32(h) {
  const s = (h & 0x8000) >> 15;
  const e = (h & 0x7c00) >> 10;
  const f = h & 0x03ff;
  if (e === 0) return (s ? -1 : 1) * Math.pow(2, -14) * (f / 1024);
  if (e === 0x1f) return f ? NaN : s ? -Infinity : Infinity;
  return (s ? -1 : 1) * Math.pow(2, e - 15) * (1 + f / 1024);
}

function f32ToF16(val) {
  const buf = new ArrayBuffer(4);
  const f32 = new Float32Array(buf);
  const u32 = new Uint32Array(buf);
  f32[0] = val;
  const x = u32[0];
  const sign = (x >> 16) & 0x8000;
  const exp = ((x >> 23) & 0xff) - 127;
  const mant = x & 0x7fffff;
  if (exp > 15) return sign | 0x7c00;
  if (exp < -14) return sign;
  return sign | ((exp + 15) << 10) | (mant >> 13);
}

function packOctUpNormal() {
  // WGSL unpack_oct_normal for (0, 1, 0): oct=(0, 0) -> u16(32768, 32768) -> 0x80008000.
  const buf = new ArrayBuffer(4);
  new Uint32Array(buf)[0] = 0x80008000;
  return new Float32Array(buf)[0];
}

async function readRgba16fTexture(device, tex, w, h) {
  const bpr = (w * 8 + 255) & ~255;
  const buf = device.createBuffer({ size: bpr * h, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
  const enc = device.createCommandEncoder();
  enc.copyTextureToBuffer({ texture: tex }, { buffer: buf, bytesPerRow: bpr, rowsPerImage: h }, [w, h, 1]);
  device.queue.submit([enc.finish()]);
  await buf.mapAsync(GPUMapMode.READ);
  const u16 = new Uint16Array(buf.getMappedRange());
  const out = new Float32Array(w * h * 4);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      for (let c = 0; c < 4; c++) {
        out[(y * w + x) * 4 + c] = f16ToF32(u16[y * (bpr / 2) + x * 4 + c]);
      }
    }
  }
  buf.unmap();
  buf.destroy();
  return out;
}

function writeRgba16fTexture(device, tex, w, h, f32Rgba) {
  const bpr = (w * 8 + 255) & ~255;
  const u16 = new Uint16Array((bpr / 2) * h);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      for (let c = 0; c < 4; c++) {
        u16[y * (bpr / 2) + x * 4 + c] = f32ToF16(f32Rgba[(y * w + x) * 4 + c]);
      }
    }
  }
  device.queue.writeTexture({ texture: tex }, u16, { bytesPerRow: bpr, rowsPerImage: h }, [w, h, 1]);
}

async function acquireGpu() {
  if (!navigator.gpu) return { error: "navigator.gpu unavailable" };
  const adapter =
    (await navigator.gpu.requestAdapter({ powerPreference: "high-performance" })) ||
    (await navigator.gpu.requestAdapter({ forceFallbackAdapter: true }));
  if (!adapter) return { error: "WebGPU adapter unavailable" };
  const hasTs = adapter.features.has("timestamp-query");
  const device = await adapter.requestDevice(hasTs ? { requiredFeatures: ["timestamp-query"] } : undefined);
  const gpuErrors = [];
  device.addEventListener("uncapturederror", (ev) => gpuErrors.push(ev.error?.message || String(ev.error)));
  const info = adapter.info || {};
  const label = `${info.vendor || ""} ${info.architecture || ""} ${info.device || ""} ${info.description || ""}`;
  return {
    adapter,
    device,
    hasTs,
    gpuErrors,
    adapterMeta: {
      vendor: info.vendor || "",
      architecture: info.architecture || "",
      device: info.device || "",
      isFallbackAdapter: Boolean(info.isFallbackAdapter) || /swiftshader|llvmpipe|software|cpu/i.test(label),
    },
  };
}

/** Dispatches real `restir_spatial` WGSL with a 1000× outlier reservoir and verifies luminance clamping. */
async function runGpuFireflyClampCheck(device, giEngine) {
  const w = 8;
  const h = 8;
  const state = giEngine._state;
  const resBuf = device.createBuffer({
    size: w * h * RESERVOIR_STRIDE_BYTES,
    usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST,
  });
  const resF32 = new Float32Array(w * h * 16);
  const packedN = packOctUpNormal();
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const i = (y * w + x) * 16;
      const isOutlier = x === 4 && y === 4;
      const rad = isOutlier ? 1000.0 : 1.0;
      resF32[i + 0] = x * 0.02;
      resF32[i + 1] = 0.5;
      resF32[i + 2] = y * 0.02;
      resF32[i + 3] = packedN;
      // Sky sample (sample_n_w.xyz = 0) so spatial reuse tests pure firefly clamping without BVH occlusion.
      resF32[i + 4] = 0.0;
      resF32[i + 5] = 1.0;
      resF32[i + 6] = 0.0;
      resF32[i + 7] = 4.0;
      resF32[i + 8] = 0.0;
      resF32[i + 9] = 0.0;
      resF32[i + 10] = 0.0;
      resF32[i + 11] = Math.PI;
      resF32[i + 12] = rad;
      resF32[i + 13] = rad;
      resF32[i + 14] = rad;
      resF32[i + 15] = rad;
    }
  }
  device.queue.writeBuffer(resBuf, 0, resF32);

  const mkTex = (label) =>
    device.createTexture({
      label,
      size: [w, h, 1],
      format: "rgba16float",
      usage: GPUTextureUsage.STORAGE_BINDING | GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST | GPUTextureUsage.COPY_SRC,
    });
  const gbufTex = mkTex("ff-gbuf");
  const momTex = mkTex("ff-mom");
  const outTex = mkTex("ff-out");
  const gbufData = new Float32Array(w * h * 4);
  const momData = new Float32Array(w * h * 4);
  for (let i = 0; i < w * h; i++) {
    gbufData[i * 4 + 1] = 1.0;
    gbufData[i * 4 + 3] = 2.0;
    momData[i * 4 + 0] = 1.0;
    momData[i * 4 + 1] = 1.0;
    momData[i * 4 + 2] = 16.0;
    momData[i * 4 + 3] = 2.0;
  }
  writeRgba16fTexture(device, gbufTex, w, h, gbufData);
  writeRgba16fTexture(device, momTex, w, h, momData);

  const uboRaw = new ArrayBuffer(GI_PARAMS_BYTES);
  const u32 = new Uint32Array(uboRaw);
  const f32 = new Float32Array(uboRaw);
  u32[0] = w;
  u32[1] = h;
  u32[2] = 5;
  u32[3] = 2048; // walking_mode: enforces strict FIREFLY_CLAMP_MULT (4x) reservoir bound
  f32[15] = 100.0;
  f32[19] = 1e6;
  f32[38] = 4.0;
  device.queue.writeBuffer(state.giUniformBuf, 0, uboRaw);

  const g1 = device.createBindGroup({
    layout: state.layouts.g1Spatial,
    entries: [
      { binding: 8, resource: { buffer: resBuf } },
      { binding: 11, resource: gbufTex.createView() },
      { binding: 12, resource: momTex.createView() },
      { binding: 13, resource: outTex.createView() },
    ],
  });
  const enc = device.createCommandEncoder();
  const pass = enc.beginComputePass({ label: "test-firefly-spatial" });
  pass.setPipeline(state.pipelines.restirSpatial);
  pass.setBindGroup(0, state.g0SceneBg);
  pass.setBindGroup(1, g1);
  pass.dispatchWorkgroups(1, 1, 1);
  pass.end();
  device.queue.submit([enc.finish()]);
  await device.queue.onSubmittedWorkDone();

  const outF32 = await readRgba16fTexture(device, outTex, w, h);
  const bound = FIREFLY_CLAMP_MULT * 1.0;
  let maxLuma = 0;
  let violations = 0;
  for (let i = 0; i < w * h; i++) {
    const y = 0.2126 * outF32[i * 4] + 0.7152 * outF32[i * 4 + 1] + 0.0722 * outF32[i * 4 + 2];
    if (y > maxLuma) maxLuma = y;
    if (y > bound + 0.02 || !Number.isFinite(y)) violations += 1;
  }
  resBuf.destroy();
  gbufTex.destroy();
  momTex.destroy();
  outTex.destroy();
  return { maxLuma, bound, violations };
}

/**
 * Runs GPU firefly clamp verification plus Flagship Period Room walking-rung
 * and full-quality still per-pass timestamp and speckle measurements in Dawn.
 */
export async function runFireflyClampAndWalkCheckInBrowser(cfg) {
  const gpu = await acquireGpu();
  if (gpu.error) return { ok: false, error: gpu.error };

  const w = cfg.width ?? 320;
  const h = cfg.height ?? 200;
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  canvas.style.width = `${w}px`;
  canvas.style.height = `${h}px`;
  document.body.appendChild(canvas);

  const exec = await WebGPUExecutor.create(canvas, gpu.adapter, gpu.device);
  exec.enableReadback(true);
  const renderMod = await loadRender(`${cfg.origin}/pkg/simbiguity_render_wasm.wasm`);
  const view = new renderMod.Flagship({ preset: "noon", mode: "room" });
  view.setRenderScale(1.0);
  for (const m of view.meshes()) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface ?? null, m.lightmapUvs ?? null, m.skin ?? null, m.wear ?? null);
  }
  for (const t of view.textures()) exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
  const sceneBytes = view.packTraceScene();
  await exec.uploadTraceScene(sceneBytes, { giScale: 0.5 });

  // 1. Direct GPU firefly clamp check on real `restir_spatial` pipeline.
  const firefly = await runGpuFireflyClampCheck(gpu.device, exec.giEngine);
  exec.giEngine.resetHistory();

  // 2. Full-quality still measurement (DPR 1, giScale 0.5, giSamples 1.0).
  exec.setGiQuality({ giScale: 1.0, giSamples: 1.0 });
  const stillWords = view.frame(w, h);
  for (let i = 0; i < 3; i++) exec.execute(stillWords);
  await gpu.device.queue.onSubmittedWorkDone();
  await new Promise((r) => setTimeout(r, 25));
  const stillGiGpuMs = exec.lastGiGpuMs();
  const stillPerPassMs = exec.lastGiPerPassMs();

  // 3. Walking-rung measurement (DPR 2 CSS-scaled, giScale 0.5, giSamples 0.5).
  canvas.style.width = `${Math.max(1, Math.round(w / 2))}px`;
  canvas.style.height = `${Math.max(1, Math.round(h / 2))}px`;
  exec.setGiQuality({ giScale: 1.0, giSamples: 0.5 });
  const walkSamples = [];
  let walkPerPassMs = null;
  for (let i = 0; i < 6; i++) {
    view.step(1, 0, 0.033);
    view.look(0.02, 0);
    exec.execute(view.frame(w, h));
    await gpu.device.queue.onSubmittedWorkDone();
    await new Promise((r) => setTimeout(r, 15));
    const ms = exec.lastGiGpuMs();
    if (typeof ms === "number" && ms > 0) walkSamples.push(ms);
    if (exec.lastGiPerPassMs()) walkPerPassMs = exec.lastGiPerPassMs();
  }
  const walkRgba = (await exec.readCanvasRgba()).rgba;
  const walkGiGpuMs =
    walkSamples.length > 0
      ? walkSamples.reduce((a, b) => a + b, 0) / walkSamples.length
      : exec.lastGiGpuMs();

  exec.destroy();
  view.free();
  canvas.remove();
  return {
    ok: gpu.gpuErrors.length === 0,
    gpuErrors: gpu.gpuErrors,
    hasTimestampQuery: gpu.hasTs,
    adapter: gpu.adapterMeta,
    firefly,
    walk: {
      width: w,
      height: h,
      giGpuMs: walkGiGpuMs,
      perPassMs: walkPerPassMs,
      rgbaBase64: bytesToBase64(walkRgba),
    },
    still: {
      giGpuMs: stillGiGpuMs,
      perPassMs: stillPerPassMs,
    },
  };
}
