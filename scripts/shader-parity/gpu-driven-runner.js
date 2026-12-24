// gpu-driven-runner.js — headless Chromium Dawn verification driver for
// GPU-driven static geometry: FLIP parity (`gpuDriven=1` vs `gpuDriven=0`),
// 60-frame flagship walk GPU frustum-cull agreement against CPU
// `planes_intersect_aabb`, GPU cull compute timestamps, advisory Hi-Z
// occludable fraction, and steady main-thread executor time ratio.

import path from "node:path";

import { runInWebGPUBrowser } from "../webgpu-prototype/webgpu-harness.js";

/**
 * Runs the flagship period room on real headless Chromium Dawn WebGPU with
 * `gpuDriven=false` and `gpuDriven=true` (plus a 60-frame walk readback),
 * returning RGBA frames, cull-drop counts, Hi-Z occlusion potential, cull
 * compute timestamps, and steady main-thread executor durations.
 */
export async function verifyFlagshipGpuDrivenInBrowser({
  repoRoot,
  width = 160,
  height = 100,
  walkFrames = 60,
  timeoutMs = 240_000,
} = {}) {
  const res = await runInWebGPUBrowser(
    async ({ width: w, height: h, walkFrames: frames }) => {
      if (!navigator.gpu) return { ok: false, reason: "navigator.gpu unavailable" };
      const adapter =
        (await navigator.gpu.requestAdapter({ powerPreference: "high-performance" })) ||
        (await navigator.gpu.requestAdapter({ forceFallbackAdapter: true }));
      if (!adapter) return { ok: false, reason: "no WebGPU adapter" };
      const hasTs = adapter.features?.has?.("timestamp-query") ?? false;
      const device = await adapter.requestDevice(
        hasTs ? { requiredFeatures: ["timestamp-query"] } : {},
      );
      const adapterDesc = [
        adapter.info?.vendor,
        adapter.info?.architecture,
        adapter.info?.device,
        adapter.info?.description,
      ]
        .filter(Boolean)
        .join(" ");
      const isSoftware =
        Boolean(adapter.info?.isFallbackAdapter) ||
        /swiftshader|llvmpipe|software|microsoft basic/i.test(adapterDesc);

      const validationErrors = [];
      device.addEventListener("uncapturederror", (ev) => {
        validationErrors.push(ev.error?.message || String(ev.error));
      });

      const { loadRender } = await import("/js/engines/render.js");
      const { WebGPUExecutor } = await import("/js/webgpu-executor.js");

      const canvas = document.createElement("canvas");
      canvas.width = w;
      canvas.height = h;
      document.body.appendChild(canvas);

      const exec = await WebGPUExecutor.create(canvas, adapter, device, {
        shaderBaseUrl: `${location.origin}/js/webgpu-executor.js`,
        prewarm: false,
        verifyShaders: true,
      });
      exec.enableReadback(true);
      exec.setRtGiEnabled(false);

      const { Flagship } = await loadRender("/pkg/simbiguity_render_wasm.wasm");
      const viewOff = new Flagship(0, 0, 1);
      const viewOn = new Flagship(0, 0, 1);
      viewOn.setGpuDriven(true);

      for (const m of viewOff.meshes()) {
        exec.uploadMesh(m.id, m.vertices, m.indices, m.surface, m.lightmapUvs, m.skin ?? null, m.wear ?? null);
      }
      for (const t of viewOff.textures()) {
        exec.uploadTexture(t.id, t.width, t.height, t.pixels, t.srgb);
      }

      // 1. Default view FLIP parity: gpuDriven=false vs gpuDriven=true.
      const offWords1 = viewOff.frame(w, h);
      exec.execute(offWords1);
      const offWords2 = viewOff.frame(w, h);
      exec.execute(offWords2);
      await device.queue.onSubmittedWorkDone();
      const rgbaOff = await exec.readCanvasRgba();

      const onWords1 = viewOn.frame(w, h);
      exec.execute(onWords1);
      const onWords2 = viewOn.frame(w, h);
      exec.execute(onWords2);
      await device.queue.onSubmittedWorkDone();
      const rgbaOn = await exec.readCanvasRgba();

      // Steady main-thread executor ms (12 repeated executions per burst, matching
      // the legacy harness, taking the median across 3 paired trials and draining
      // the GPU queue between bursts so SwiftShader IPC backpressure from
      // `offWords2` cannot stall `onWords2`).
      const benchIters = 12;
      const measureBurst = async (words) => {
        exec.execute(words);
        await device.queue.onSubmittedWorkDone();
        const t0 = performance.now();
        for (let k = 0; k < benchIters; k++) exec.execute(words);
        const ms = (performance.now() - t0) / benchIters;
        await device.queue.onSubmittedWorkDone();
        return ms;
      };
      const offSamples = [];
      const onSamples = [];
      for (let trial = 0; trial < 3; trial++) {
        if ((trial & 1) === 0) {
          offSamples.push(await measureBurst(offWords2));
          onSamples.push(await measureBurst(onWords2));
        } else {
          onSamples.push(await measureBurst(onWords2));
          offSamples.push(await measureBurst(offWords2));
        }
      }
      offSamples.sort((a, b) => a - b);
      onSamples.sort((a, b) => a - b);
      const offSteadyMs = offSamples[1];
      const onSteadyMs = onSamples[1];

      // 2. Scripted 60-frame walk: compare GPU cull indirect args vs CPU planes_intersect_aabb.
      let totalCpuVisibleDropped = 0;
      let maxDraws = 0;
      let minGpuKept = Infinity;
      let hizSample = null;
      let cullGpuMsSample = null;
      for (let f = 0; f < frames; f++) {
        const angle = (f / frames) * Math.PI * 2;
        viewOn.step(0.5 * Math.cos(angle), 0.3 * Math.sin(angle), 1 / 60);
        viewOn.look(0.06, 0.0);
        const words = viewOn.frame(w, h);
        exec.execute(words);
        await device.queue.onSubmittedWorkDone();
        const audit = await exec.evaluateSegmentCullAndHiz(0, {
          depthTargetId: 0,
          includeHiz: f === Math.floor(frames / 2),
        });
        if (audit) {
          totalCpuVisibleDropped += audit.cpuVisibleDropped;
          if (audit.totalDraws > maxDraws) maxDraws = audit.totalDraws;
          if (audit.gpuKept < minGpuKept) minGpuKept = audit.gpuKept;
          if (audit.hizOccludableFraction !== null) hizSample = audit.hizOccludableFraction;
          if (audit.cullGpuMs !== null) cullGpuMsSample = audit.cullGpuMs;
        }
      }

      const stats = exec.getSegmentStats();
      exec.destroy();
      canvas.remove();

      return {
        ok: true,
        adapterDesc,
        isSoftware,
        validationErrors,
        width: w,
        height: h,
        rgbaOff: Array.from(rgbaOff.rgba),
        rgbaOn: Array.from(rgbaOn.rgba),
        offSteadyMs,
        onSteadyMs,
        totalCpuVisibleDropped,
        maxDraws,
        minGpuKept: Number.isFinite(minGpuKept) ? minGpuKept : 0,
        hizOccludableFraction: hizSample,
        cullGpuMs: cullGpuMsSample,
        stats,
      };
    },
    { width, height, walkFrames },
    {
      repoRoot,
      staticDirs: { "/": path.join(repoRoot, "site") },
      cors: true,
      timeoutMs,
    },
  );
  if (!res.available) return { available: false, reason: res.reason };
  if (!res.value?.ok) return { available: false, reason: res.value?.reason ?? "WebGPU unavailable" };
  return { available: true, ...res.value };
}
