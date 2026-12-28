// scripts/gpu-sim-parity/runner.js — Headless Chromium Dawn driver for
// CPU-vs-GPU agreement verification across all 6 WGSL compute kernels
// (`ocean_fft`, `shallow_water`, `reaction_diffusion`, `wildfire`, `caustics`, `smoke3d`).
//
// Invoked either directly by `cargo run -p xtask -- gpu-sim-parity` (passing
// `--fixtures <dir>` and `--out <result.json>`) or imported by Node integration
// tests. Zero npm dependencies outside the repo's existing WebGPU harness.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { siteJsStaticDirs } from "../webgpu-prototype/webgpu-harness.js";
import { runWebGpuBrowserSession } from "./webgpu-session.js";
import {
  DEFAULT_STAGE_TIMEOUTS_MS,
  DEFAULT_SUITE_TIMEOUT_MS,
  assembleGpuSimResult,
  buildGpuSimStages,
  runStagesWithDeadlines,
  setupGpuSimPageContext,
  stageDeadline,
  teardownGpuSimPageContext,
} from "./runner-stages.js";

export {
  DEFAULT_STAGE_TIMEOUTS_MS,
  DEFAULT_SUITE_TIMEOUT_MS,
  assembleGpuSimResult,
  buildGpuSimStages,
  runStagesWithDeadlines,
  setupGpuSimPageContext,
  stageDeadline,
  teardownGpuSimPageContext,
};

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

/**
 * Builds the WebGPU harness server options serving `site/js/` (including
 * `site/js/shaders/wgsl/`) dynamically from disk alongside the parity check
 * script and any per-run fixture routes.
 */
export function buildGpuSimServerOptions(repoRoot, extraRoutes = {}) {
  const routes = {
    "/parity/browser-checks.js": {
      contentType: "application/javascript; charset=utf-8",
      body: fs.readFileSync(path.join(repoRoot, "scripts/gpu-sim-parity/browser-checks.js"), "utf8"),
    },
  };
  const smoke3dCheck = path.join(repoRoot, "scripts/gpu-sim-parity/smoke3d-check.js");
  if (fs.existsSync(smoke3dCheck)) {
    routes["/parity/smoke3d-check.js"] = {
      contentType: "application/javascript; charset=utf-8",
      body: fs.readFileSync(smoke3dCheck, "utf8"),
    };
  }
  return {
    routes: { ...routes, ...extraRoutes },
    staticDirs: siteJsStaticDirs(repoRoot),
  };
}

/** Loads `manifest.json` and all binary `.f32` fixtures from `fixturesDir` into static route entries. */
export function loadFixtureRoutes(fixturesDir) {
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
  return { manifest, fixtureRoutes };
}

/** Parses CLI arguments for the standalone `runner.js` entry point. */
export function parseRunnerCliArgs(argv) {
  let fixturesDir = null;
  let outPath = null;
  let includeBench1024 = true;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--fixtures") fixturesDir = argv[++i];
    else if (argv[i] === "--out") outPath = argv[++i];
    else if (argv[i] === "--no-bench") includeBench1024 = false;
  }
  return { fixturesDir, outPath, includeBench1024 };
}

/**
 * Compiles all 6 WGSL compute shaders and runs the full CPU–GPU parity &
 * mass-conservation benchmark suite in headless Chromium Dawn, evaluating each
 * stage separately on one shared page and WebGPU device with per-stage deadlines.
 */
export async function runGpuSimParityInBrowser({
  repoRoot = REPO_ROOT,
  fixturesDir,
  includeBench1024 = true,
  timeoutMs = DEFAULT_SUITE_TIMEOUT_MS,
  stageTimeoutsMs = {},
  lockMode = "shared",
} = {}) {
  const { fixtureRoutes } = loadFixtureRoutes(fixturesDir);
  const { routes, staticDirs } = buildGpuSimServerOptions(repoRoot, fixtureRoutes);
  const mergedTimeouts = { ...DEFAULT_STAGE_TIMEOUTS_MS, ...stageTimeoutsMs };
  const evalSlackMs = 5_000;

  return runWebGpuBrowserSession(
    async ({ evaluate }) => {
      const setupBudget = stageDeadline(mergedTimeouts, "setup", timeoutMs);
      const { results: setupRes, stageTimingsMs } = await runStagesWithDeadlines([
        {
          name: "setup",
          timeoutMs: setupBudget,
          run: () => evaluate(setupGpuSimPageContext, undefined, setupBudget + evalSlackMs),
        },
      ]);

      const init = setupRes.setup;
      if (!init?.ok) return init;

      const runBenches = Boolean(includeBench1024) && !init.software;
      const stageList = buildGpuSimStages({
        evaluate,
        init,
        runBenches,
        mergedTimeouts,
        timeoutMs,
        evalSlackMs,
      });

      let stagedFailed = false;
      try {
        const { results, stageTimingsMs: runTimings } = await runStagesWithDeadlines(stageList);
        const out = assembleGpuSimResult(
          init,
          { ...stageTimingsMs, ...runTimings },
          results,
          includeBench1024,
        );
        const valErrMsg = await evaluate(teardownGpuSimPageContext, undefined, 15_000);
        if (valErrMsg) {
          out.validationErrors.push(valErrMsg);
          out.ok = false;
        }
        return out;
      } catch (err) {
        stagedFailed = true;
        throw err;
      } finally {
        if (stagedFailed) {
          await evaluate(teardownGpuSimPageContext, undefined, 5_000).catch(() => {});
        }
      }
    },
    { repoRoot, routes, staticDirs, timeoutMs, lockMode },
  );
}

// CLI entry point invoked by `xtask gpu-sim-parity`:
//   node scripts/gpu-sim-parity/runner.js --fixtures <dir> [--out <json>] [--no-bench]
if (process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url))) {
  const { fixturesDir, outPath, includeBench1024 } = parseRunnerCliArgs(process.argv.slice(2));
  if (!fixturesDir) {
    console.error("usage: node scripts/gpu-sim-parity/runner.js --fixtures <dir> [--out <json>]");
    process.exit(2);
  }
  runGpuSimParityInBrowser({ fixturesDir, includeBench1024, lockMode: "exclusive" })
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
