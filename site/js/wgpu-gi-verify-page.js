// wgpu-gi-verify-page.js — Browser-side WebGPU ReSTIR GI verification helpers
// loaded from the local test server by `scripts/realism/restir-gi-verify.js`.

import { UNIFORMS } from "./command-decode.js";
import { loadHouse } from "./engines/house.js";
import { loadRender } from "./engines/render.js";
import { WebGPUExecutor } from "./webgpu-executor.js";
import { WebGpuPhotoExecutor } from "./webgpu-photo.js";
import { invertMat4 } from "./wgpu-restir-gi-layout.js";
import { SLOT_LAYOUT } from "./wgpu-uniforms.js";

function bytesToBase64(bytes) {
  let out = "";
  for (let i = 0; i < bytes.length; i += 8192) {
    out += String.fromCharCode(...bytes.subarray(i, i + 8192));
  }
  return btoa(out);
}

function floatsToBase64(floats) {
  return bytesToBase64(new Uint8Array(floats.buffer, floats.byteOffset, floats.byteLength));
}

function f16ToF32(h) {
  const s = (h & 0x8000) >> 15;
  const e = (h & 0x7c00) >> 10;
  const f = h & 0x03ff;
  if (e === 0) return (s ? -1 : 1) * Math.pow(2, -14) * (f / 1024);
  if (e === 0x1f) return f ? NaN : s ? -Infinity : Infinity;
  return (s ? -1 : 1) * Math.pow(2, e - 15) * (1 + f / 1024);
}

function srgbByteToLinear(u) {
  const c = u / 255;
  return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
}

function linearToSrgbByte(c) {
  const v = Math.max(0, Math.min(1, c));
  return Math.round((v <= 0.0031308 ? v * 12.92 : 1.055 * Math.pow(v, 1 / 2.4) - 0.055) * 255);
}

function mulMat4Vec4(m, x, y, z, w) {
  return [
    m[0] * x + m[4] * y + m[8] * z + m[12] * w,
    m[1] * x + m[5] * y + m[9] * z + m[13] * w,
    m[2] * x + m[6] * y + m[10] * z + m[14] * w,
    m[3] * x + m[7] * y + m[11] * z + m[15] * w,
  ];
}

/** Requests a WebGPU adapter and device (enabling `timestamp-query` when exposed). */
async function acquireWebGpuDevice() {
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

/** Reads an `rgba16float` GPU texture back into a tightly packed `Float32Array`. */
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

/** Uploads meshes and textures (optionally flattened to linear means matching `TraceScene`). */
function uploadViewAssets(exec, view, flatTextures) {
  for (const m of view.meshes()) {
    exec.uploadMesh(m.id, m.vertices, m.indices, m.surface ?? null, m.lightmapUvs ?? null, m.skin ?? null, m.wear ?? null);
  }
  if (typeof view.textures !== "function") return;
  for (const t of view.textures()) {
    if (!flatTextures) {
      exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
      continue;
    }
    let sr = 0;
    let sg = 0;
    let sb = 0;
    let sa = 0;
    const n = t.width * t.height;
    for (let i = 0; i < n; i++) {
      sr += t.srgb ? srgbByteToLinear(t.pixels[i * 4]) : t.pixels[i * 4];
      sg += t.srgb ? srgbByteToLinear(t.pixels[i * 4 + 1]) : t.pixels[i * 4 + 1];
      sb += t.srgb ? srgbByteToLinear(t.pixels[i * 4 + 2]) : t.pixels[i * 4 + 2];
      sa += t.pixels[i * 4 + 3];
    }
    const flat = new Uint8Array([
      t.srgb ? linearToSrgbByte(sr / n) : Math.round(sr / n),
      t.srgb ? linearToSrgbByte(sg / n) : Math.round(sg / n),
      t.srgb ? linearToSrgbByte(sb / n) : Math.round(sb / n),
      Math.round(sa / n),
    ]);
    exec.uploadTexture(t.id, 1, 1, flat, t.srgb);
  }
}

/** Extracts camera, exposure, and sky metadata from the live PBR uniform bank. */
function extractPhotoMeta(exec) {
  const pbrBank = exec.uniformBank[4];
  const slice = (name, len) => {
    const off = SLOT_LAYOUT[UNIFORMS.indexOf(name)].floatOffset;
    return pbrBank.subarray(off, off + len);
  };
  const invVp = invertMat4(slice("u_viewProj", 16));
  const eye = Array.from(slice("u_eye", 3));
  const expScale = pbrBank[SLOT_LAYOUT[UNIFORMS.indexOf("u_exposure")].floatOffset];
  const amb = pbrBank[SLOT_LAYOUT[UNIFORMS.indexOf("u_ambient")].floatOffset];
  const nP = mulMat4Vec4(invVp, 0, 0, -1, 1);
  const fP = mulMat4Vec4(invVp, 0, 0, 1, 1);
  const dx = fP[0] / fP[3] - nP[0] / nP[3];
  const dy = fP[1] / fP[3] - nP[1] / nP[3];
  const dz = fP[2] / fP[3] - nP[2] / nP[3];
  const dl = Math.hypot(dx, dy, dz) || 1;
  return {
    expScale,
    meta: {
      eye,
      exposureScale: expScale,
      fallbackDir: [dx / dl, dy / dl, dz / dl],
      ev100: Math.log2(1 / Math.max(expScale * 1.2, 1e-12)),
      sky: [amb / Math.PI, amb / Math.PI, amb / Math.PI],
      invVp: Array.from(invVp),
    },
  };
}

async function runSingleGiJob(ctx, job) {
  const { scene, width: w, height: h, giFrames, refSamples, flatTextures, seed = 0 } = job;
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  document.body.appendChild(canvas);
  const exec = await WebGPUExecutor.create(canvas, ctx.adapter, ctx.device);

  let view;
  if (scene === "house") {
    view = new ctx.houseMod.House();
  } else if (scene === "flagship-room") {
    view = new ctx.renderMod.Flagship({ preset: "noon", mode: "room" });
    view.setRenderScale(1.0);
  } else {
    view = new ctx.renderMod.Indirect({ shot: scene, effects: { probes: true, ao: true, reflections: true } });
  }
  uploadViewAssets(exec, view, flatTextures);

  const sceneBytes = view.packTraceScene();
  const giOpts = {};
  if (job.giScale != null) giOpts.giScale = job.giScale;
  if (job.amortise !== undefined) giOpts.amortise = job.amortise;
  await exec.uploadTraceScene(sceneBytes, giOpts);
  const words = view.frame(w, h);
  exec.execute(words);
  await ctx.device.queue.onSubmittedWorkDone();
  const aDiff1 = await readRgba16fTexture(ctx.device, exec.giEngine.denoisedDiffuseTexture, w, h);
  const aSpec1 = await readRgba16fTexture(ctx.device, exec.giEngine.denoisedSpecTexture, w, h);

  for (let i = 1; i < giFrames; i++) exec.execute(words);
  await ctx.device.queue.onSubmittedWorkDone();
  await new Promise((r) => setTimeout(r, 20));
  const giGpuMs = exec.lastGiGpuMs();
  const giStageMs = exec.lastGiStageMs();
  const sceneHeader = exec.giEngine._state.sceneHeader;
  const giPipes = exec.giEngine._state.pipelines;
  const pack_trace_scene = sceneHeader
    ? {
        triCount: sceneHeader.triCount,
        bvhNodeCount: sceneHeader.bvhNodeCount,
        matCount: sceneHeader.matCount,
        lightCount: sceneHeader.lightCount,
      }
    : null;
  const giPipelines = {
    probe_trace: Boolean(giPipes?.probeTrace),
    restir_initial: Boolean(giPipes?.restirInitial),
    restir_temporal: Boolean(giPipes?.restirTemporal),
    restir_spatial: Boolean(giPipes?.restirSpatial),
    denoise_temporal: Boolean(giPipes?.denoiseTemporal),
    denoise_atrous: Boolean(giPipes?.denoiseAtrous),
  };

  let pbrTarget = null;
  for (const [, t] of exec.targets) {
    if (t.textures?.length >= 4 && t.width === w) {
      pbrTarget = t;
      break;
    }
  }
  const pbrCol = await readRgba16fTexture(ctx.device, pbrTarget.textures[0], w, h);
  const pbrSurf = await readRgba16fTexture(ctx.device, pbrTarget.textures[2], w, h);
  const pbrDiff = await readRgba16fTexture(ctx.device, pbrTarget.textures[3], w, h);
  const aDiffN = await readRgba16fTexture(ctx.device, exec.giEngine.denoisedDiffuseTexture, w, h);
  const aSpecN = await readRgba16fTexture(ctx.device, exec.giEngine.denoisedSpecTexture, w, h);
  const giW = exec.giEngine.giW;
  const giH = exec.giEngine.giH;
  const giScale = exec.giEngine.giScale;
  const { expScale, meta } = extractPhotoMeta(exec);

  const refKey = `${scene}:${w}x${h}:${refSamples}:${seed}`;
  let cachedRef = ctx.refCache?.get(refKey);
  if (!cachedRef) {
    // Live ReSTIR GI (`restir_gi.wgsl`) transports bounce light in linear sRGB;
    // compare it against RGB `pathtrace.wgsl` (`spectralMode = 0`) while leaving
    // production `packTraceScene()` in Hero spectral mode (`spectralMode = 1`).
    const refSceneBytes = new Uint8Array(sceneBytes);
    new DataView(refSceneBytes.buffer, refSceneBytes.byteOffset, 96).setUint32(80, 0, true);
    const refFull = await ctx.photoFull.renderReference({
      sceneBytes: refSceneBytes,
      meta,
      width: w,
      height: h,
      samples: refSamples,
      seed,
    });
    const refDir = await ctx.photoDirect.renderReference({
      sceneBytes: refSceneBytes,
      meta,
      width: w,
      height: h,
      samples: 64,
      seed,
    });
    cachedRef = { refFull, refDir };
    ctx.refCache?.set(refKey, cachedRef);
  }
  const { refFull, refDir } = cachedRef;
  exec.destroy();
  view.free();
  canvas.remove();

  return {
    key: job.key ?? scene,
    scene,
    width: w,
    height: h,
    giW,
    giH,
    giScale,
    giFrames,
    refSamples,
    expScale,
    giGpuMs,
    giStageMs,
    pack_trace_scene,
    giPipelines,
    refRgba: bytesToBase64(refFull.rgba),
    refDirRgb: floatsToBase64(refDir.rgb),
    pbrCol: floatsToBase64(pbrCol),
    pbrSurf: floatsToBase64(pbrSurf),
    pbrDiff: floatsToBase64(pbrDiff),
    aDiff1: floatsToBase64(aDiff1),
    aSpec1: floatsToBase64(aSpec1),
    aDiffN: floatsToBase64(aDiffN),
    aSpecN: floatsToBase64(aSpecN),
  };
}

/** Runs a batch of WebGPU ReSTIR GI vs `pathtrace.wgsl` jobs in one browser context. */
export async function runGiBatchInBrowser(cfg) {
  const gpu = await acquireWebGpuDevice();
  if (gpu.error) return { ok: false, error: gpu.error };

  const ptSrc = await (await fetch(`${cfg.origin}/js/shaders/pathtrace.wgsl`)).text();
  const ptCenterSrc = ptSrc
    .replace("let ndc_x = 2.0 * (f32(gid.x) + jx) / f32(w) - 1.0;", "let ndc_x = 2.0 * (f32(gid.x) + 0.5) / f32(w) - 1.0;")
    .replace("let ndc_y = 1.0 - 2.0 * (f32(gid.y) + jy) / f32(h);", "let ndc_y = 1.0 - 2.0 * (f32(gid.y) + 0.5) / f32(h);");
  // Direct-only reference: let rays pass through transmissive dielectrics (e.g.
  // hollow glass bottle / water tumbler) so glass pixels aren't blacked out,
  // then terminate right after direct lighting on the first opaque surface
  // (zero indirect diffuse/glossy GI bounce).
  const ptDirectSrc = ptCenterSrc
    .replace(
      "add_capped(&total, weight, analytic + area, cap);",
      "add_capped(&total, weight, analytic + area, cap); break;",
    )
    .replace("let mis_w = balance_heuristic(p_light, p_bsdf);", "let mis_w = 1.0;");

  const renderMod = await loadRender(`${cfg.origin}/pkg/simbiguity_render_wasm.wasm`);
  const needsHouse = cfg.jobs.some((j) => j.scene === "house");
  const houseMod = needsHouse ? await loadHouse(`${cfg.origin}/pkg/simbiguity_house_wasm.wasm`) : null;
  const photoFull = await WebGpuPhotoExecutor.create({ shaderCode: ptCenterSrc, allowFallback: true });
  const photoDirect = await WebGpuPhotoExecutor.create({ shaderCode: ptDirectSrc, allowFallback: true });

  const ctx = { adapter: gpu.adapter, device: gpu.device, renderMod, houseMod, photoFull, photoDirect, refCache: new Map() };
  const results = [];
  for (const job of cfg.jobs) results.push(await runSingleGiJob(ctx, job));

  photoDirect.destroy();
  photoFull.destroy();
  return {
    ok: gpu.gpuErrors.length === 0,
    gpuErrors: gpu.gpuErrors,
    hasTimestampQuery: gpu.hasTs,
    adapter: gpu.adapterMeta,
    results,
  };
}

/** Captures all four physical ReSTIR GI scenarios plus WGRF lamp refit telemetry. */
export async function runFourScenariosInBrowser(cfg) {
  const gpu = await acquireWebGpuDevice();
  if (gpu.error) return { ok: false, error: gpu.error };

  const canvas = document.createElement("canvas");
  canvas.width = cfg.width;
  canvas.height = cfg.height;
  document.body.appendChild(canvas);
  const exec = await WebGPUExecutor.create(canvas, gpu.adapter, gpu.device);
  exec.enableReadback(true);
  const mod = await loadRender(`${cfg.origin}/pkg/simbiguity_render_wasm.wasm`);

  const renderFrames = async (view, nFrames) => {
    const words = view.frame(cfg.width, cfg.height);
    for (let i = 0; i < nFrames; i++) exec.execute(words);
    await gpu.device.queue.onSubmittedWorkDone();
    return (await exec.readCanvasRgba()).rgba;
  };

  const sofa = new mod.Indirect({ shot: "sofa", effects: { probes: true, ao: true, reflections: true } });
  for (const m of sofa.meshes()) exec.uploadMesh(m.id, m.vertices, m.indices);
  const fullBytes = sofa.packTraceScene();
  const fullRes = await exec.uploadTraceScene(fullBytes);
  const sofaRt = await renderFrames(sofa, cfg.giFrames);

  sofa.setLampX(-1.35);
  const refitLeftBytes = sofa.refitTraceScene();
  const refitLeft = await exec.uploadTraceScene(refitLeftBytes);
  const sofaLampLeft = await renderFrames(sofa, 5);

  sofa.setLampX(1.35);
  const refitRightBytes = sofa.refitTraceScene();
  const refitRight = await exec.uploadTraceScene(refitRightBytes);
  const sofaLampRight = await renderFrames(sofa, 5);

  await new Promise((r) => setTimeout(r, 20));
  const refitCount = exec.giEngine?.refitCount ?? 0;
  const giGpuMs = exec.lastGiGpuMs();
  const giStageMs = exec.lastGiStageMs();

  sofa.setLampX(0);
  sofa.setEffects({ probes: false, ao: true, reflections: false });
  exec.setRtGiEnabled(false);
  const sofaDirectOnly = await renderFrames(sofa, 2);

  sofa.free();
  exec.destroy();
  canvas.remove();
  return {
    ok: gpu.gpuErrors.length === 0,
    gpuErrors: gpu.gpuErrors,
    fullKind: fullRes.kind,
    refitLeftKind: refitLeft.kind,
    refitRightKind: refitRight.kind,
    fullByteLength: fullBytes.byteLength,
    refitByteLength: refitRightBytes.byteLength,
    refitCount,
    giGpuMs,
    giStageMs,
    sofaRtBase64: bytesToBase64(sofaRt),
    sofaLampLeftBase64: bytesToBase64(sofaLampLeft),
    sofaLampRightBase64: bytesToBase64(sofaLampRight),
    sofaDirectOnlyBase64: bytesToBase64(sofaDirectOnly),
  };
}
