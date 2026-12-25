// Orchestrator for the CI PR real-GPU health sweep + flagship walk gallery run.

import fs from "node:fs";
import path from "node:path";

import { runDemoHealthSweep } from "./demo-health.js";
import { runFlagshipWalkBench } from "./walk-runner.js";

/**
 * Runs the CI PR real-GPU health sweep (capturing CSS-scale JPEGs into
 * `<dir>/after/`) followed by the `--walk 10` flagship scorecard into
 * `<dir>/after/flagship-scorecard.json`.
 */
export async function runHealthGallerySweep(
  opts,
  rootDir = process.cwd(),
  {
    loadPlaywrightFn,
    runDemoHealthSweepFn = runDemoHealthSweep,
    runFlagshipWalkBenchFn = runFlagshipWalkBench,
  } = {},
) {
  const galleryDir = path.resolve(rootDir, opts.healthGallery);
  const afterDir = path.join(galleryDir, "after");
  const gpuMode = opts.gpuMode || "hardware";
  const allowSoftware = gpuMode === "software";

  const health = await runDemoHealthSweepFn(
    {
      manifest: opts.manifest,
      out: path.join(afterDir, "health.json"),
      screenshotDir: afterDir,
      gpuMode,
      demos: opts.demos,
      interactionSeconds: opts.interactionSeconds,
      timeoutMs: opts.timeoutMs,
      headed: opts.headed,
      allowSoftware,
    },
    rootDir,
    { loadPlaywrightFn },
  );

  const walkOpts = {
    ...opts,
    walkSeconds: opts.walkSeconds > 0 ? opts.walkSeconds : 10,
    scorecardOut: path.join(afterDir, "flagship-scorecard.json"),
    allowSoftwareWalk: allowSoftware,
    noGate: true,
  };
  let scorecard = null;
  try {
    scorecard = await runFlagshipWalkBenchFn(walkOpts, rootDir, {
      loadPlaywright: loadPlaywrightFn,
    });
  } catch (err) {
    if (gpuMode !== "webgl-only") throw err;
    scorecard = {
      schemaVersion: 1,
      demo: "flagship-room",
      skipped: true,
      skipReason: `skipped: no adapter (${err?.message || err})`,
    };
    fs.mkdirSync(afterDir, { recursive: true });
    fs.writeFileSync(
      path.join(afterDir, "flagship-scorecard.json"),
      `${JSON.stringify(scorecard, null, 2)}\n`,
    );
  }

  return { health, scorecard, gpuMode, galleryDir, allowSoftwareWalk: allowSoftware };
}
