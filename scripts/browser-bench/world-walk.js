// Scripted walk runner for the "One walkable world" demo:
//   #inside → through the front doorway → 30 m onto the hillside → turn & look back.
// Measures first-frame ready time, streaming completion, max stream slice ms,
// walking p95 frame time, and threshold-crossing max frame time.

import fs from "node:fs";
import path from "node:path";

import { withChromiumLock } from "./chromium-lock.js";
import { startStaticServer } from "./server.js";
import { summarizeSamples } from "./stats.js";
import { launchRealGpuBrowser, WALK_VIEWPORT } from "./walk.js";

/** Acceptance targets for the walkable world browser walk runner. */
export const WORLD_WALK_TARGETS = Object.freeze({
  firstFrameReadyMs: 1500,
  streamCompleteMs: 6000,
  streamSliceMaxMs: 4.0,
  streamSliceToleranceMs: 1.0,
  walkP95Ms: 16.7,
  thresholdCrossingMaxFrameMs: 33.4,
});

/** Evaluates a summarized world-walk report against the plan's browser targets. */
export function evaluateWorldWalkTargets(report) {
  const sliceLimit =
    WORLD_WALK_TARGETS.streamSliceMaxMs + WORLD_WALK_TARGETS.streamSliceToleranceMs;
  const checks = {
    world_first_frame_ready_ms:
      typeof report.world_first_frame_ready_ms === "number" &&
      report.world_first_frame_ready_ms <= WORLD_WALK_TARGETS.firstFrameReadyMs,
    world_stream_complete_ms:
      typeof report.world_stream_complete_ms === "number" &&
      report.world_stream_complete_ms <= WORLD_WALK_TARGETS.streamCompleteMs,
    world_stream_slice_ms_max:
      typeof report.world_stream_slice_ms_max === "number" &&
      report.world_stream_slice_ms_max <= sliceLimit,
    world_walk_p95_ms:
      typeof report.world_walk_p95_ms === "number" &&
      report.world_walk_p95_ms <= WORLD_WALK_TARGETS.walkP95Ms,
    world_threshold_crossing_max_frame_ms:
      typeof report.world_threshold_crossing_max_frame_ms === "number" &&
      report.world_threshold_crossing_max_frame_ms <=
        WORLD_WALK_TARGETS.thresholdCrossingMaxFrameMs,
  };
  return {
    allMet: Object.values(checks).every(Boolean),
    checks,
  };
}

/** Pure summary builder for world walk telemetry. */
export function summarizeWorldWalk({
  firstFrameReadyMs = null,
  streamCompleteMs = null,
  streamSliceMaxMs = null,
  walkFrameSamplesMs = [],
  thresholdFrameSamplesMs = [],
  walkedToZ = null,
  reachedHillside30m = false,
  startReadouts = null,
  endReadouts = null,
  renderer = "unknown",
} = {}) {
  const walk = summarizeSamples(walkFrameSamplesMs);
  const threshold = summarizeSamples(thresholdFrameSamplesMs);
  const summary = {
    renderer,
    world_first_frame_ready_ms: firstFrameReadyMs,
    world_stream_complete_ms: streamCompleteMs,
    world_stream_slice_ms_max: streamSliceMaxMs,
    world_walk_p95_ms: walk.p95,
    world_walk_p50_ms: walk.p50,
    world_threshold_crossing_max_frame_ms: threshold.max,
    walkFrames: walk.count,
    thresholdFrames: threshold.count,
    walkedToZ,
    reachedHillside30m,
    startReadouts,
    endReadouts,
    targets: WORLD_WALK_TARGETS,
  };
  summary.targetChecks = evaluateWorldWalkTargets(summary);
  return summary;
}

/**
 * Runs the scripted doorway walk (`#inside` -> through doorway -> 30 m out ->
 * turn & look back) in Chromium and writes a JSON report if `opts.worldWalkOut`
 * is provided.
 */
export async function runWorldWalkBench(
  opts,
  rootDir = process.cwd(),
  { loadPlaywright } = {},
) {
  const { chromium } = loadPlaywright();
  const timeoutMs = Math.max(opts.timeoutMs ?? 30_000, 30_000);
  const report = await withChromiumLock("exclusive", async () => {
    const { port, close } = await startStaticServer(rootDir);
    const browser = opts.allowSoftwareWalk
      ? await chromium.launch({
          headless: !opts.headed,
          args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
        })
      : await launchRealGpuBrowser(chromium, { headed: opts.headed });
    try {
      const page = await browser.newPage({
        viewport: { width: WALK_VIEWPORT.width, height: WALK_VIEWPORT.height },
        deviceScaleFactor: WALK_VIEWPORT.dpr,
      });
      const url = `http://127.0.0.1:${port}/site/demos/world/index.html#inside&hour=12.0`;
      await page.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
      await page.waitForFunction(() => document.body?.dataset?.ready === "true", { timeout: timeoutMs });

      const metrics = await page.evaluate(async () => {
        const b = window.__worldBench;
        const startReadouts = b.readouts();
        // Wait for streaming to reach Done (bounded to 8 s).
        const streamDeadline = performance.now() + 8000;
        while (!b.isStreamDone() && performance.now() < streamDeadline) {
          await new Promise((r) => requestAnimationFrame(r));
        }

        const walkFrameSamplesMs = [];
        const thresholdFrameSamplesMs = [];
        let lastTs = performance.now();

        const measureStep = async (fwd, strafe, dt, isThreshold) => {
          b.step(fwd, strafe, dt);
          await b.drawNow();
          const now = performance.now();
          const frameMs = now - lastTs;
          lastTs = now;
          walkFrameSamplesMs.push(frameMs);
          if (isThreshold) thresholdFrameSamplesMs.push(frameMs);
        };

        // 1. Walk forward from #inside (z = +1.55) through the front doorway (z = -2.2)
        //    and 30 m out onto the hillside (z <= -32.0), using fine 1/60 s frames
        //    across the doorway threshold z ∈ [-3.5, -1.0] (~110 steps) and 0.25 s
        //    strides outdoors (~90 steps) so the full 30 m walk always completes.
        for (let i = 0; i < 320; i++) {
          const z = b.readouts().eye.z;
          const onThreshold = z >= -3.5 && z <= -1.0;
          await measureStep(1.0, 0.0, onThreshold ? 1 / 60 : 0.25, onThreshold);
          if (b.readouts().eye.z <= -32.0) break;
        }
        const walkedToZ = b.readouts().eye.z;
        const reachedHillside30m = walkedToZ <= -32.0;

        // 2. Turn and look back at the cottage on its pad.
        b.setPlace("look-back");
        await b.drawNow();

        return {
          renderer: document.body?.dataset?.rendererLabel || document.body?.dataset?.renderer || "unknown",
          firstFrameReadyMs: b.firstFrameReadyMs,
          streamCompleteMs: b.streamCompleteMs,
          streamSliceMaxMs: b.streamSliceMaxMs,
          walkFrameSamplesMs,
          thresholdFrameSamplesMs,
          walkedToZ,
          reachedHillside30m,
          startReadouts,
          endReadouts: b.readouts(),
        };
      });
      await page.close();
      return summarizeWorldWalk(metrics);
    } finally {
      await browser.close();
      await close();
    }
  });

  if (opts.worldWalkOut) {
    const outPath = path.resolve(rootDir, opts.worldWalkOut);
    fs.mkdirSync(path.dirname(outPath), { recursive: true });
    fs.writeFileSync(outPath, `${JSON.stringify(report, null, 2)}\n`);
  }
  return report;
}
