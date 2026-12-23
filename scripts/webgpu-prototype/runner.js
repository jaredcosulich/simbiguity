// WebGPU compute path-tracer runner (plain ES module, zero npm dependencies).
//
// Exports both:
//   - `createWebGpuPathTracer(device, wgslCode, sceneArrayBuffer, meta)`:
//     pure browser/WebGPU runtime usable directly in desktop browsers (e.g.
//     `browser-bench.html`) with optional `timestamp-query` GPU timing.
//   - `runPrototypeComparison({ demo, preset, width, height, samples, cpuSamples, ... })`:
//     Node driver that exports `TraceScene` via `xtask`, executes `pathtrace.wgsl`
//     in headless Chromium WebGPU, reads back RGBA8 pixels, and computes exact
//     FLIP against CPU `PhotoRenderer` via `xtask webgpu-prototype compare-flip`.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { runInWebGPUBrowser } from "./webgpu-harness.js";
import {
  PARAMS_BYTE_LENGTH,
  SCENE_BIN_MAGIC,
  SCENE_BIN_VERSION,
  buildParamsUniformBuffer,
  combineLutSections,
  formatAdapterInfo,
  parseSceneBinHeader,
} from "./scene-layout.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
export const WGSL_PATH = path.join(__dirname, "pathtrace.wgsl");
export const SCENE_LAYOUT_PATH = path.join(__dirname, "scene-layout.js");

export {
  PARAMS_BYTE_LENGTH,
  SCENE_BIN_MAGIC,
  SCENE_BIN_VERSION,
  buildParamsUniformBuffer,
  combineLutSections,
  formatAdapterInfo,
  parseSceneBinHeader,
};

/**
 * Resolves the `xtask` binary path, preferring the compiled release binary when
 * present so repeated calls avoid cargo overhead.
 */
export function resolveXtaskCommand(repoRoot, fileExists = fs.existsSync) {
  const releaseBin = path.join(repoRoot, "target/release/xtask");
  if (fileExists(releaseBin)) {
    return { cmd: releaseBin, prefixArgs: [] };
  }
  return { cmd: "cargo", prefixArgs: ["run", "--release", "-q", "-p", "xtask", "--"] };
}

/**
 * Browser-side self-contained WebGPU compute path-tracer executor.
 * Serialized into headless Chromium via `runInWebGPUBrowser` and also reused
 * verbatim by `browser-bench.html`.
 */
export async function executeWebGpuPathTracerInPage(cfg) {
  if (!navigator.gpu) {
    return { ok: false, error: "navigator.gpu is unavailable (requires WebGPU + secure context)" };
  }
  const tInit0 = performance.now();
  let adapter = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
  if (!adapter) {
    adapter = await navigator.gpu.requestAdapter({ forceFallbackAdapter: true });
  }
  if (!adapter) {
    return { ok: false, error: "navigator.gpu.requestAdapter() returned null" };
  }

  const hasTimestamp = adapter.features.has("timestamp-query");
  const requiredFeatures = hasTimestamp ? ["timestamp-query"] : [];
  const device = await adapter.requestDevice({ requiredFeatures });
  const gpuErrors = [];
  device.addEventListener("uncapturederror", (ev) => {
    gpuErrors.push(ev.error?.message || String(ev.error));
  });
  device.pushErrorScope("validation");

  const layout = await import(cfg.layoutUrl || "/scene-layout.js");
  const info = layout.formatAdapterInfo(adapter);

  const [wgslRes, sceneRes, metaRes] = await Promise.all([
    fetch(cfg.wgslUrl || "/pathtrace.wgsl"),
    fetch(cfg.sceneUrl || "/scene.bin"),
    fetch(cfg.metaUrl || "/meta.json"),
  ]);
  const wgslCode = await wgslRes.text();
  const sceneBuf = await sceneRes.arrayBuffer();
  const meta = await metaRes.json();

  let header;
  try {
    header = layout.parseSceneBinHeader(sceneBuf);
  } catch (err) {
    return { ok: false, error: err.message };
  }

  const width = cfg.width || meta.width;
  const height = cfg.height || meta.height;
  const samples = cfg.samples || 32;
  const seed = cfg.seed || 0;
  const pixelCount = width * height;

  const module = device.createShaderModule({ code: wgslCode });
  const compInfo = await module.getCompilationInfo();
  const compErrors = compInfo.messages.filter((m) => m.type === "error");
  if (compErrors.length > 0) {
    return {
      ok: false,
      error: compErrors.map((e) => `WGSL ${e.lineNum}:${e.linePos}: ${e.message}`).join("\n"),
    };
  }

  const pipeline = await device.createComputePipelineAsync({
    layout: "auto",
    compute: { module, entryPoint: "main" },
  });

  function uploadStorage(byteStart, byteEnd) {
    const len = Math.max(16, byteEnd - byteStart);
    const aligned = (len + 3) & ~3;
    const buf = device.createBuffer({
      size: aligned,
      usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST,
    });
    device.queue.writeBuffer(buf, 0, new Uint8Array(sceneBuf, byteStart, byteEnd - byteStart));
    return buf;
  }

  const bvhBuffer = uploadStorage(header.bvhOff, header.triOff);
  const triBuffer = uploadStorage(header.triOff, header.matOff);
  const matBuffer = uploadStorage(header.matOff, header.lightOff);
  const lightBuffer = uploadStorage(header.lightOff, header.areaOff);
  const areaBuffer = uploadStorage(header.areaOff, header.fresnelOff);

  const luts = layout.combineLutSections(sceneBuf, header);
  const lutsBuffer = device.createBuffer({
    size: (luts.bytes.byteLength + 3) & ~3,
    usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST,
  });
  device.queue.writeBuffer(lutsBuffer, 0, luts.bytes);

  const accumBuffer = device.createBuffer({
    size: pixelCount * 16,
    usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST,
  });
  const outBuffer = device.createBuffer({
    size: pixelCount * 4,
    usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_SRC,
  });
  const readBuffer = device.createBuffer({
    size: pixelCount * 4,
    usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
  });

  const paramsBuffer = device.createBuffer({
    size: layout.PARAMS_BYTE_LENGTH,
    usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST,
  });
  const { raw: paramsRaw, u32: paramsU32 } = layout.buildParamsUniformBuffer({
    width,
    height,
    passIndex: 0,
    seed,
    header,
    meta,
    lutOffsets: luts,
  });

  const bindGroup = device.createBindGroup({
    layout: pipeline.getBindGroupLayout(0),
    entries: [
      { binding: 0, resource: { buffer: paramsBuffer } },
      { binding: 1, resource: { buffer: bvhBuffer } },
      { binding: 2, resource: { buffer: triBuffer } },
      { binding: 3, resource: { buffer: matBuffer } },
      { binding: 4, resource: { buffer: lightBuffer } },
      { binding: 5, resource: { buffer: areaBuffer } },
      { binding: 6, resource: { buffer: lutsBuffer } },
      { binding: 7, resource: { buffer: accumBuffer } },
      { binding: 8, resource: { buffer: outBuffer } },
    ],
  });

  let querySet = null;
  let queryResolve = null;
  let queryRead = null;
  if (hasTimestamp) {
    querySet = device.createQuerySet({ type: "timestamp", count: 2 });
    queryResolve = device.createBuffer({
      size: 16,
      usage: GPUBufferUsage.QUERY_RESOLVE | GPUBufferUsage.COPY_SRC,
    });
    queryRead = device.createBuffer({
      size: 16,
      usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST,
    });
  }

  const wgX = Math.ceil(width / 8);
  const wgY = Math.ceil(height / 8);
  const setupMs = performance.now() - tInit0;

  let gpuTimestampTotalMs = 0;
  let gpuTimestampPasses = 0;
  const tRender0 = performance.now();

  for (let pass = 0; pass < samples; pass++) {
    paramsU32[2] = pass;
    device.queue.writeBuffer(paramsBuffer, 0, paramsRaw);
    const enc = device.createCommandEncoder();
    const passDesc = hasTimestamp
      ? { timestampWrites: { querySet, beginningOfPassWriteIndex: 0, endOfPassWriteIndex: 1 } }
      : undefined;
    const cpass = enc.beginComputePass(passDesc);
    cpass.setPipeline(pipeline);
    cpass.setBindGroup(0, bindGroup);
    cpass.dispatchWorkgroups(wgX, wgY, 1);
    cpass.end();

    if (hasTimestamp && (pass === 0 || pass === samples - 1 || samples <= 8)) {
      enc.resolveQuerySet(querySet, 0, 2, queryResolve, 0);
      enc.copyBufferToBuffer(queryResolve, 0, queryRead, 0, 16);
      device.queue.submit([enc.finish()]);
      await queryRead.mapAsync(GPUMapMode.READ);
      const ts = new BigInt64Array(queryRead.getMappedRange());
      const dtNs = Number(ts[1] - ts[0]);
      queryRead.unmap();
      if (dtNs > 0) {
        gpuTimestampTotalMs += dtNs / 1e6;
        gpuTimestampPasses += 1;
      }
    } else {
      device.queue.submit([enc.finish()]);
    }
  }

  const readEnc = device.createCommandEncoder();
  readEnc.copyBufferToBuffer(outBuffer, 0, readBuffer, 0, pixelCount * 4);
  device.queue.submit([readEnc.finish()]);
  await device.queue.onSubmittedWorkDone();
  const renderWallMs = performance.now() - tRender0;
  const valErr = await device.popErrorScope();
  if (valErr || gpuErrors.length > 0) {
    return {
      ok: false,
      error: [valErr?.message, ...gpuErrors].filter(Boolean).join("\n"),
    };
  }

  await readBuffer.mapAsync(GPUMapMode.READ);
  const rgbaBytes = new Uint8Array(readBuffer.getMappedRange().slice(0));
  readBuffer.unmap();

  // Base64-encode compactly so return-by-value over Playwright/CDP stays small.
  let bin = "";
  const chunk = 8192;
  for (let i = 0; i < rgbaBytes.length; i += chunk) {
    bin += String.fromCharCode(...rgbaBytes.subarray(i, i + chunk));
  }
  const rgbaBase64 = btoa(bin);

  return {
    ok: true,
    adapter: info,
    features: [...adapter.features].sort(),
    hasTimestamp,
    setupMs,
    renderWallMs,
    gpuPassAvgMs: gpuTimestampPasses > 0 ? gpuTimestampTotalMs / gpuTimestampPasses : null,
    width,
    height,
    samples,
    rgbaBase64,
  };
}

/**
 * Runs `xtask webgpu-prototype export-scene` and returns the parsed `meta.json`
 * alongside the raw `scene.bin` bytes.
 */
export function exportSceneFixture({ repoRoot, demo, preset, width, height, outDir }) {
  const { cmd, prefixArgs } = resolveXtaskCommand(repoRoot);
  const metaRaw = execFileSync(
    cmd,
    [
      ...prefixArgs,
      "webgpu-prototype",
      "export-scene",
      "--demo",
      demo,
      "--preset",
      preset,
      "--width",
      String(width),
      "--height",
      String(height),
      "--out",
      outDir,
    ],
    { cwd: repoRoot, encoding: "utf8", maxBuffer: 16 * 1024 * 1024 },
  );
  const meta = JSON.parse(metaRaw);
  const sceneBuf = fs.readFileSync(path.join(outDir, "scene.bin"));
  return { meta, sceneBuf };
}

/**
 * Runs `xtask webgpu-prototype compare-flip` to score a GPU RGBA8 frame against
 * CPU `PhotoRenderer` via `simbiguity_reference::flip`.
 */
export function compareGpuFrameWithCpu({
  repoRoot,
  demo,
  preset,
  width,
  height,
  cpuSamples,
  cpuSeed,
  gpuRgbaPath,
  outDir = null,
  spectral = null,
}) {
  const { cmd, prefixArgs } = resolveXtaskCommand(repoRoot);
  const compareArgs = [
    ...prefixArgs,
    "webgpu-prototype",
    "compare-flip",
    "--demo",
    demo,
    "--preset",
    preset,
    "--width",
    String(width),
    "--height",
    String(height),
    "--samples",
    String(cpuSamples),
    "--seed",
    String(cpuSeed),
    "--gpu",
    gpuRgbaPath,
  ];
  if (spectral) {
    compareArgs.push("--spectral", spectral);
  }
  if (outDir) {
    compareArgs.push("--out-dir", outDir);
  }
  const cmpRaw = execFileSync(cmd, compareArgs, {
    cwd: repoRoot,
    encoding: "utf8",
    maxBuffer: 16 * 1024 * 1024,
  });
  return JSON.parse(cmpRaw);
}

/**
 * Full end-to-end prototype run: exports `TraceScene` from Rust, executes the
 * WGSL compute path tracer in headless Chromium WebGPU, writes RGBA8 pixels,
 * and computes exact FLIP against CPU `PhotoRenderer` via `xtask`.
 */
export async function runPrototypeComparison({
  repoRoot = process.cwd(),
  demo = "flagship-room",
  preset = "noon",
  width = 128,
  height = 80,
  samples = 64,
  cpuSamples = 64,
  seed = 0,
  cpuSeed = 0,
  outDir = null,
  timeoutMs = 180_000,
} = {}) {
  const workDir = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-wgpu-run-"));
  try {
    const { meta, sceneBuf } = exportSceneFixture({
      repoRoot,
      demo,
      preset,
      width,
      height,
      outDir: workDir,
    });
    const wgslSrc = fs.readFileSync(WGSL_PATH, "utf8");
    const layoutSrc = fs.readFileSync(SCENE_LAYOUT_PATH, "utf8");

    const browserRes = await runInWebGPUBrowser(
      executeWebGpuPathTracerInPage,
      { width, height, samples, seed },
      {
        repoRoot,
        timeoutMs,
        routes: {
          "/scene-layout.js": { contentType: "application/javascript; charset=utf-8", body: layoutSrc },
          "/pathtrace.wgsl": { contentType: "text/plain; charset=utf-8", body: wgslSrc },
          "/scene.bin": { contentType: "application/octet-stream", body: sceneBuf },
          "/meta.json": { contentType: "application/json; charset=utf-8", body: JSON.stringify(meta) },
        },
      },
    );
    if (!browserRes.available) {
      return { available: false, reason: browserRes.reason };
    }
    const gpu = browserRes.value;
    if (!gpu?.ok) {
      throw new Error(`WebGPU prototype failed: ${gpu?.error || "unknown error"}`);
    }

    const gpuRgbaPath = path.join(workDir, "gpu.rgba");
    fs.writeFileSync(gpuRgbaPath, Buffer.from(gpu.rgbaBase64, "base64"));

    const comparison = compareGpuFrameWithCpu({
      repoRoot,
      demo,
      preset,
      width,
      height,
      cpuSamples,
      cpuSeed,
      gpuRgbaPath,
      outDir,
    });

    return {
      available: true,
      backend: browserRes.backend,
      meta,
      adapter: gpu.adapter,
      features: gpu.features,
      hasTimestamp: gpu.hasTimestamp,
      setupMs: gpu.setupMs,
      renderWallMs: gpu.renderWallMs,
      gpuPassAvgMs: gpu.gpuPassAvgMs,
      samples,
      comparison,
    };
  } finally {
    fs.rmSync(workDir, { recursive: true, force: true });
  }
}
