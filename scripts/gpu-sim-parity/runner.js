// scripts/gpu-sim-parity/runner.js — Headless Chromium Dawn driver for
// CPU-vs-GPU agreement verification across all 5 WGSL compute kernels
// (`ocean_fft`, `shallow_water`, `reaction_diffusion`, `wildfire`, `caustics`).
//
// Invoked either directly by `cargo run -p xtask -- gpu-sim-parity` (passing
// `--fixtures <dir>` and `--out <result.json>`) or imported by Node integration
// tests. Zero npm dependencies outside the repo's existing WebGPU harness.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { runInWebGPUBrowser } from "../webgpu-prototype/webgpu-harness.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

const JS_MODULES = [
  "gpu-sim.js",
  "gpu-sim-buffers.js",
  "gpu-sim-readback.js",
  "gpu-sim-host.js",
  "gpu-sim-engines.js",
  "gpu-canvas-presenter.js",
  "gpu-ocean-pipelines.js",
  "gpu-ocean-sim.js",
  "gpu-shallow-water-sim.js",
  "gpu-reaction-diffusion-sim.js",
  "gpu-wildfire-sim.js",
  "gpu-caustics-sim.js",
];

const SHADER_FILES = [
  "ocean_fft.wgsl",
  "shallow_water.wgsl",
  "reaction_diffusion.wgsl",
  "wildfire.wgsl",
  "caustics.wgsl",
];

export function buildGpuSimRoutes(repoRoot, extraRoutes = {}) {
  const siteDir = path.join(repoRoot, "site");
  const routes = {
    "/parity/browser-checks.js": {
      contentType: "application/javascript; charset=utf-8",
      body: fs.readFileSync(path.join(repoRoot, "scripts/gpu-sim-parity/browser-checks.js"), "utf8"),
    },
  };
  for (const name of JS_MODULES) {
    routes[`/js/${name}`] = {
      contentType: "application/javascript; charset=utf-8",
      body: fs.readFileSync(path.join(siteDir, "js", name), "utf8"),
    };
  }
  for (const name of SHADER_FILES) {
    routes[`/js/shaders/wgsl/${name}`] = {
      contentType: "text/plain; charset=utf-8",
      body: fs.readFileSync(path.join(siteDir, "js/shaders/wgsl", name), "utf8"),
    };
  }
  return { ...routes, ...extraRoutes };
}

/**
 * Compiles all 5 WGSL compute shaders and runs the full CPU–GPU parity &
 * mass-conservation benchmark suite in headless Chromium Dawn.
 */
export async function runGpuSimParityInBrowser({
  repoRoot = REPO_ROOT,
  fixturesDir,
  includeBench1024 = true,
  timeoutMs = 240_000,
} = {}) {
  const metaPath = path.join(fixturesDir, "manifest.json");
  const manifest = JSON.parse(fs.readFileSync(metaPath, "utf8"));
  const fixtureRoutes = {
    "/fixtures/manifest.json": {
      contentType: "application/json; charset=utf-8",
      body: JSON.stringify(manifest),
    },
  };
  for (const binName of manifest.files) {
    fixtureRoutes[`/fixtures/${binName}`] = {
      contentType: "application/octet-stream",
      body: fs.readFileSync(path.join(fixturesDir, binName)),
    };
  }

  const routes = buildGpuSimRoutes(repoRoot, fixtureRoutes);

  return runInWebGPUBrowser(
    async (cfg) => {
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
      const m = await (await fetch("/fixtures/manifest.json")).json();

      device.pushErrorScope("validation");
      const software = mod.isSoftwareAdapterInfo(adapter.info ?? null);
      const out = {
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
        validationErrors: [],
      };

      try {
        Object.assign(
          out,
          await checks.runAllGpuSimChecks(mod, host, device, m, {
            includeBench1024: cfg.includeBench1024,
            software,
          }),
        );
      } finally {
        const valErr = await device.popErrorScope();
        if (valErr) {
          out.validationErrors.push(valErr.message || String(valErr));
          out.ok = false;
        }
        host.destroy();
        device.destroy();
      }
      return out;
    },
    { includeBench1024 },
    { repoRoot, routes, timeoutMs },
  );
}

// CLI entry point invoked by `xtask gpu-sim-parity`:
//   node scripts/gpu-sim-parity/runner.js --fixtures <dir> [--out <json>] [--no-bench]
if (process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url))) {
  const args = process.argv.slice(2);
  let fixturesDir = null;
  let outPath = null;
  let includeBench1024 = true;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--fixtures") fixturesDir = args[++i];
    else if (args[i] === "--out") outPath = args[++i];
    else if (args[i] === "--no-bench") includeBench1024 = false;
  }
  if (!fixturesDir) {
    console.error("usage: node scripts/gpu-sim-parity/runner.js --fixtures <dir> [--out <json>]");
    process.exit(2);
  }
  runGpuSimParityInBrowser({ fixturesDir, includeBench1024 })
    .then((res) => {
      const payload = JSON.stringify(res, null, 2);
      if (outPath) fs.writeFileSync(outPath, payload, "utf8");
      else console.log(payload);
      if (!res.available || !res.value?.ok) process.exit(1);
    })
    .catch((err) => {
      console.error(err?.stack || String(err));
      process.exit(1);
    });
}
