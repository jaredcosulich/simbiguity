// scripts/gpu-sim-parity/runner-stages.js — Per-stage timeout orchestration,
// page context setup/teardown, stage definitions, and result assembly for
// `scripts/gpu-sim-parity/runner.js`.

/** Per-stage deadlines (ms), sized to ~2x measured SwiftShader wall times. */
export const DEFAULT_STAGE_TIMEOUTS_MS = Object.freeze({
  setup: 20_000,
  ocean: 20_000,
  "shallow-water": 10_000,
  "reaction-diffusion": 10_000,
  wildfire: 10_000,
  caustics: 10_000,
  smoke: 420_000,
  "ocean-bench": 30_000,
  "smoke-bench": 60_000,
});

/** Default suite timeout (sum of per-stage budgets). */
export const DEFAULT_SUITE_TIMEOUT_MS = Object.values(DEFAULT_STAGE_TIMEOUTS_MS).reduce(
  (sum, ms) => sum + ms,
  0,
);

/** Computes the effective deadline (ms) for a single stage, capped by `maxTimeoutMs`. */
export function stageDeadline(stageTimeouts, name, maxTimeoutMs) {
  const base = stageTimeouts?.[name] ?? DEFAULT_STAGE_TIMEOUTS_MS[name] ?? 60_000;
  return Number.isFinite(maxTimeoutMs) ? Math.min(base, maxTimeoutMs) : base;
}

/**
 * Runs an ordered list of `{ name, timeoutMs, run }` stages in sequence.
 * Each stage races against its own deadline and rejects with
 * `gpu-sim-parity stage <name> exceeded <ms> ms` on expiry.
 */
export async function runStagesWithDeadlines(stages) {
  const results = {};
  const stageTimingsMs = {};
  for (const stage of stages) {
    const { name, timeoutMs, run } = stage;
    const t0 = performance.now();
    let timer = null;
    try {
      const value = await Promise.race([
        Promise.resolve().then(() => run()),
        new Promise((_, reject) => {
          timer = setTimeout(
            () => reject(new Error(`gpu-sim-parity stage ${name} exceeded ${timeoutMs} ms`)),
            timeoutMs,
          );
        }),
      ]);
      stageTimingsMs[name] = Math.round(performance.now() - t0);
      results[name] = value;
    } finally {
      if (timer) clearTimeout(timer);
    }
  }
  return { results, stageTimingsMs };
}

/**
 * Self-contained browser page function that acquires a WebGPU adapter/device,
 * imports `/js/gpu-sim.js` and `/parity/browser-checks.js`, loads `/fixtures/manifest.json`,
 * and stores the shared context on `globalThis.__gpuSimCtx`.
 */
export async function setupGpuSimPageContext() {
  if (!navigator.gpu) return { ok: false, error: "navigator.gpu unavailable" };
  const adapter =
    (await navigator.gpu.requestAdapter({ powerPreference: "high-performance" })) ||
    (await navigator.gpu.requestAdapter({ forceFallbackAdapter: true }));
  if (!adapter) return { ok: false, error: "WebGPU adapter unavailable" };
  const hasTs = Boolean(adapter.features?.has?.("timestamp-query"));
  const device = await adapter.requestDevice(
    hasTs ? { requiredFeatures: ["timestamp-query"] } : undefined,
  );
  const mod = await import("/js/gpu-sim.js");
  const checks = await import("/parity/browser-checks.js");
  const host = new mod.GpuSimHost(device, {
    adapter,
    adapterInfo: adapter.info ?? null,
    shaderBaseUrl: `${location.origin}/js/gpu-sim.js`,
  });
  const manifest = await (await fetch("/fixtures/manifest.json")).json();
  device.pushErrorScope("validation");
  const software = mod.isSoftwareAdapterInfo(adapter.info ?? null);
  globalThis.__gpuSimCtx = { mod, checks, host, device, manifest, software };
  return {
    ok: true,
    adapterInfo: adapter.info
      ? {
          vendor: adapter.info.vendor || "",
          architecture: adapter.info.architecture || "",
          device: adapter.info.device || "",
          description: adapter.info.description || "",
          isFallbackAdapter: Boolean(adapter.info.isFallbackAdapter),
        }
      : null,
    software,
    hasTimestampQuery: hasTs,
    hasSmoke3d: Boolean(manifest.smoke3d),
  };
}

/**
 * Self-contained browser page function that pops the validation error scope
 * and releases `globalThis.__gpuSimCtx`.
 */
export async function teardownGpuSimPageContext() {
  const ctx = globalThis.__gpuSimCtx;
  if (!ctx) return null;
  delete globalThis.__gpuSimCtx;
  const valErr = await ctx.device.popErrorScope();
  ctx.host.destroy();
  ctx.device.destroy();
  return valErr ? valErr.message || String(valErr) : null;
}

/** Builds the ordered list of per-stage browser evaluations for parity checks and hardware benches. */
export function buildGpuSimStages({
  evaluate,
  init,
  runBenches,
  mergedTimeouts = DEFAULT_STAGE_TIMEOUTS_MS,
  timeoutMs = DEFAULT_SUITE_TIMEOUT_MS,
  evalSlackMs = 5_000,
}) {
  const makeStage = (name, pageFn, arg) => {
    const budget = stageDeadline(mergedTimeouts, name, timeoutMs);
    return {
      name,
      timeoutMs: budget,
      run: () => evaluate(pageFn, arg, budget + evalSlackMs),
    };
  };

  const stages = [
    makeStage("ocean", () => {
      const { mod, checks, host, device, manifest: m } = globalThis.__gpuSimCtx;
      return checks.checkOceanParity(mod, host, device, m.ocean);
    }),
    makeStage("shallow-water", () => {
      const { mod, checks, host, device, manifest: m } = globalThis.__gpuSimCtx;
      return checks.checkShallowWaterParity(mod, host, device, m.shallowWater);
    }),
    makeStage("reaction-diffusion", () => {
      const { mod, checks, host, device, manifest: m } = globalThis.__gpuSimCtx;
      return checks.checkReactionDiffusionParity(mod, host, device, m.reactionDiffusion);
    }),
    makeStage("wildfire", () => {
      const { mod, checks, host, device, manifest: m } = globalThis.__gpuSimCtx;
      return checks.checkWildfireParity(mod, host, device, m.wildfire);
    }),
    makeStage("caustics", () => {
      const { mod, checks, host, device, manifest: m } = globalThis.__gpuSimCtx;
      return checks.checkCausticsParity(mod, host, device, m.caustics);
    }),
  ];

  if (init.hasSmoke3d) {
    stages.push(
      makeStage(
        "smoke",
        (cfg) => {
          const { mod, checks, host, device, manifest: m, software } = globalThis.__gpuSimCtx;
          return checks.checkSmoke3dParity(mod, host, device, m.smoke3d, {
            includeBench: cfg.includeBench,
            software,
          });
        },
        { includeBench: false },
      ),
    );
  }

  if (runBenches) {
    stages.push(
      makeStage("ocean-bench", () => {
        const { mod, checks, host, device, software } = globalThis.__gpuSimCtx;
        return checks.benchOcean1024(mod, host, device, software);
      }),
    );
    if (init.hasSmoke3d) {
      stages.push(
        makeStage("smoke-bench", () => {
          const { mod, checks, host, device, software } = globalThis.__gpuSimCtx;
          return checks.benchSmoke3d128(mod, host, device, { software });
        }),
      );
    }
  }

  return stages;
}

/** Assembles the final Dawn parity result payload from setup metadata, stage outputs, and timings. */
export function assembleGpuSimResult(init, stageTimingsMs, results, includeBench1024) {
  const out = {
    ok: true,
    adapterInfo: init.adapterInfo,
    software: init.software,
    hasTimestampQuery: init.hasTimestampQuery,
    validationErrors: [],
    stageTimingsMs: { ...stageTimingsMs },
  };
  if (includeBench1024 && init.software) {
    out.benchSkipped = "software adapter";
  }
  out.ocean = results.ocean;
  if (results["ocean-bench"]) out.ocean1024 = results["ocean-bench"];
  out.shallowWater = results["shallow-water"];
  out.reactionDiffusion = results["reaction-diffusion"];
  out.wildfire = results.wildfire;
  out.caustics = results.caustics;
  if (results.smoke) {
    out.smoke3d = { ...results.smoke.smoke3d };
    out.smoke3d128 = results.smoke.smoke3d128 ?? null;
  }
  if (results["smoke-bench"]) {
    if (out.smoke3d) out.smoke3d.maxDivergence = results["smoke-bench"].maxDivergence;
    out.smoke3d128 = results["smoke-bench"].smoke3d128;
  }
  return out;
}
