// gpu-smoke-config.js — Pure configuration resolution, adaptive p95 GPU
// budget tracking, and snapshot command-buffer copying for the Fluids GPU path.

/** Target per-step GPU budget (ms) before triggering adaptive downgrade from 128 to 64. */
export const GPU_STEP_BUDGET_MS = 6.0;

/** Consecutive over-budget frames required before downgrading 128×213×128 -> 64×107×64. */
export const AUTO_FALLBACK_FRAMES = 60;

/** Minimum frames between async `readStats()` readout refreshes on live GPU frames. */
export const STATS_READOUT_INTERVAL = 30;

/** Default desktop GPU horizontal resolution (`128 × 213 × 128`). */
export const DEFAULT_GPU_NX = 128;

/** Fallback GPU horizontal resolution (`64 × 107 × 64`). */
export const FALLBACK_GPU_NX = 64;

/** Resolves GPU smoke configuration from URL overrides and resolution picker options. Pure. */
export function resolveGpuSmokeConfig({ override, opts = {}, gpuAvailable = false } = {}) {
  const mode = override?.mode ?? "auto";
  const wantGpu = Boolean(gpuAvailable && mode !== "cpu");
  const compare = Boolean(override?.compare);
  let nx = DEFAULT_GPU_NX;
  let explicitRes = false;
  if (Number.isFinite(override?.resolution) && override.resolution >= 8 && override.resolution <= 256) {
    nx = override.resolution;
    explicitRes = true;
  } else if (opts?.resolution === "64") {
    nx = FALLBACK_GPU_NX;
    explicitRes = true;
  }
  return { wantGpu, nx, explicitRes, compare };
}

/** Sliding-window p95 tracker driving adaptive fallback from 128 to 64 after 60 over-budget frames. Pure. */
export function createGpuBudgetTracker({
  budgetMs = GPU_STEP_BUDGET_MS,
  consecutiveLimit = AUTO_FALLBACK_FRAMES,
  windowSize = 30,
} = {}) {
  const samples = [];
  let overCount = 0;
  let lastP95 = null;

  function p95() {
    if (samples.length === 0) return null;
    const sorted = [...samples].sort((a, b) => a - b);
    const idx = Math.min(sorted.length - 1, Math.floor(0.95 * (sorted.length - 1)));
    return sorted[idx];
  }

  function record(ms) {
    if (!Number.isFinite(ms) || ms <= 0) return false;
    samples.push(ms);
    if (samples.length > windowSize) samples.shift();
    lastP95 = p95();
    if (samples.length >= Math.min(10, windowSize) && lastP95 > budgetMs) {
      overCount += 1;
    } else {
      overCount = 0;
    }
    return overCount >= consecutiveLimit;
  }

  return {
    record,
    p95: () => lastP95,
    consecutive: () => overCount,
    shouldFallback: () => overCount >= consecutiveLimit,
    reset: () => {
      samples.length = 0;
      overCount = 0;
      lastP95 = null;
    },
  };
}

/** Copies a worker snapshot's command words so transfer-pool recycling cannot detach them. Pure. */
export function copySnapshotCommands(snap) {
  const cmds = snap?.commands ?? snap?.buffers?.commands ?? null;
  if (!cmds) return null;
  if (cmds instanceof Uint32Array) return cmds.slice();
  if (cmds.buffer instanceof ArrayBuffer) {
    return new Uint32Array(
      cmds.buffer,
      cmds.byteOffset ?? 0,
      (cmds.byteLength ?? cmds.buffer.byteLength) >> 2,
    ).slice();
  }
  return null;
}
