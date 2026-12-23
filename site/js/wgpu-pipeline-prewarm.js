// wgpu-pipeline-prewarm.js — Asynchronous WebGPU GPURenderPipeline prewarming
// so first-frame shader/pipeline compilation overlaps WASM & room loading.

import {
  WGSL_PROGRAMS,
  buildPipelineDescriptor,
  buildPipelineKey,
} from "./wgpu-pipelines.js";

/** Parses a `buildPipelineKey` string back into a descriptor tuple, or `null` if malformed. */
export function parsePipelineKey(key) {
  if (typeof key !== "string") return null;
  const parts = key.split(":");
  if (parts.length !== 8) return null;
  const programId = Number(parts[0]);
  const colorFormat = parts[1];
  const colorCount = Number(parts[2]);
  const hasDepth = parts[3] === "1";
  const blendMode = Number(parts[4]);
  const depthTest = parts[5] === "1";
  const depthWrite = parts[6] === "1";
  const cullMode = Number(parts[7]);
  if (
    !Number.isInteger(programId) ||
    programId < 0 ||
    programId >= WGSL_PROGRAMS.length ||
    !colorFormat ||
    !Number.isInteger(colorCount) ||
    colorCount < 1 ||
    !Number.isInteger(blendMode) ||
    !Number.isInteger(cullMode)
  ) {
    return null;
  }
  return { programId, colorFormat, colorCount, hasDepth, blendMode, depthTest, depthWrite, cullMode };
}

/**
 * Returns the canonical list of WebGPU render pipeline keys needed by the
 * first frame of PBR/HDR interior and showcase demos (including the Flagship
 * Period Room), parameterized on the canvas `screenFormat`.
 */
export function defaultPrewarmPipelineKeys(screenFormat = "bgra8unorm") {
  const fmt = screenFormat || "bgra8unorm";
  return [
    buildPipelineKey(8, "r32float", 1, true, 0, true, true, 2),      // Shadow depth (array/cube)
    buildPipelineKey(8, "rgba16float", 2, true, 0, true, true, 1),   // Transmission back-face depth
    buildPipelineKey(4, "rgba16float", 4, true, 0, true, true, 0),   // PBR GI scene opaque
    buildPipelineKey(4, "rgba16float", 4, true, 0, true, true, 2),   // PBR GI scene double-sided
    buildPipelineKey(4, "rgba16float", 2, true, 0, true, true, 0),   // PBR HDR scene opaque
    buildPipelineKey(16, "rgba16float", 4, true, 0, true, true, 0),  // Transmission (glass)
    buildPipelineKey(17, "rgba16float", 1, false, 0, false, false, 0), // Subsurface scattering
    buildPipelineKey(14, "rgba16float", 1, false, 0, false, false, 0), // GTAO
    buildPipelineKey(15, "rgba16float", 1, false, 0, false, false, 0), // SSR
    buildPipelineKey(33, "rgba16float", 1, false, 0, false, false, 0), // Air froxel inject
    buildPipelineKey(34, "rgba16float", 1, false, 0, false, false, 0), // Air froxel integrate
    buildPipelineKey(10, "rgba16float", 1, false, 0, false, false, 0), // Air lookup
    buildPipelineKey(11, "rgba16float", 1, false, 0, false, false, 0), // Air apply
    buildPipelineKey(5, "rgba16float", 1, false, 0, false, false, 0),  // Bloom downsample
    buildPipelineKey(6, "rgba16float", 1, false, 0, false, false, 0),  // Bloom upsample
    buildPipelineKey(32, "rgba16float", 1, false, 0, false, false, 0), // Lens glare
    buildPipelineKey(26, "rgba16float", 1, false, 0, false, false, 0), // Depth of field
    buildPipelineKey(9, "rgba16float", 1, false, 0, false, false, 0),  // TAA
    buildPipelineKey(27, "rgba16float", 1, false, 0, false, false, 0), // Motion blur
    buildPipelineKey(7, fmt, 1, true, 0, false, false, 0),             // Final tonemap composite
  ];
}

function normalizePipelineSpec(entry) {
  if (typeof entry === "string") return parsePipelineKey(entry);
  if (!entry || typeof entry !== "object") return null;
  const programId = Number(entry.programId);
  const colorCount = Number(entry.colorCount ?? 1);
  if (!Number.isInteger(programId) || programId < 0 || programId >= WGSL_PROGRAMS.length) return null;
  if (!entry.colorFormat || !Number.isInteger(colorCount) || colorCount < 1) return null;
  return {
    programId,
    colorFormat: entry.colorFormat,
    colorCount,
    hasDepth: Boolean(entry.hasDepth),
    blendMode: Number(entry.blendMode ?? 0),
    depthTest: Boolean(entry.depthTest),
    depthWrite: Boolean(entry.depthWrite),
    cullMode: Number(entry.cullMode ?? 0),
  };
}

/**
 * Compiles render pipeline variants asynchronously via `createRenderPipelineAsync`,
 * storing pending promises in `exec.pipelines` until each pipeline resolves.
 * `getOrCreatePipeline` reuses ready pipelines and falls back to synchronous
 * creation if a draw arrives before prewarm resolves.
 */
export function prewarmPipelines(exec, keys = defaultPrewarmPipelineKeys(exec?.format)) {
  if (!exec?.device || typeof exec.device.createRenderPipelineAsync !== "function") {
    return Promise.resolve({ warmed: 0, failed: 0, total: 0 });
  }
  const list = Array.isArray(keys) ? keys : [];
  let warmed = 0;
  let failed = 0;
  const pending = [];

  for (const entry of list) {
    const spec = normalizePipelineSpec(entry);
    if (!spec) continue;
    const key = buildPipelineKey(
      spec.programId,
      spec.colorFormat,
      spec.colorCount,
      spec.hasDepth,
      spec.blendMode,
      spec.depthTest,
      spec.depthWrite,
      spec.cullMode,
    );
    const existing = exec.pipelines.get(key);
    if (existing) {
      if (typeof existing.then === "function") {
        pending.push(
          existing.then((p) => {
            if (p) warmed += 1;
            else failed += 1;
          }),
        );
      } else {
        warmed += 1;
      }
      continue;
    }

    let rawPromise;
    try {
      const desc = buildPipelineDescriptor(exec, spec, key);
      rawPromise = exec.device.createRenderPipelineAsync(desc);
    } catch {
      failed += 1;
      continue;
    }

    const promise = Promise.resolve(rawPromise).then(
      (pipeline) => {
        if (exec._destroying) return null;
        if (exec.pipelines.get(key) === promise) {
          exec.pipelines.set(key, pipeline);
          exec.asyncPipelineCreateCount = (exec.asyncPipelineCreateCount ?? 0) + 1;
        }
        warmed += 1;
        return pipeline;
      },
      () => {
        if (exec.pipelines.get(key) === promise) {
          exec.pipelines.delete(key);
        }
        failed += 1;
        return null;
      },
    );
    exec.pipelines.set(key, promise);
    pending.push(promise);
  }

  return Promise.all(pending).then(() => ({ warmed, failed, total: list.length }));
}

/** Tracks an async prewarm batch on `exec`, updating `prewarmPromise` and `prewarmSettled`. */
export function startExecutorPrewarm(exec, keys = undefined) {
  exec.prewarmSettled = false;
  const batch = prewarmPipelines(exec, keys);
  const tracked = exec.prewarmPromise
    ? Promise.all([exec.prewarmPromise, batch]).then(([, res]) => res)
    : batch;
  const settled = tracked.finally(() => {
    if (exec.prewarmPromise === settled) exec.prewarmSettled = true;
  });
  exec.prewarmPromise = settled;
  return batch;
}
