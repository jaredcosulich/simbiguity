import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  WORLD_WALK_TARGETS,
  evaluateWorldWalkTargets,
  runWorldWalkBench,
  summarizeWorldWalk,
} from "../../scripts/browser-bench/world-walk.js";

describe("summarizeWorldWalk", () => {
  // Summarizes walk p95, threshold max frame time, and streaming metrics cleanly.
  it("computes p95 walk time and threshold crossing max frame time", () => {
    const report = summarizeWorldWalk({
      firstFrameReadyMs: 420,
      streamCompleteMs: 1850,
      streamSliceMaxMs: 2.9,
      walkFrameSamplesMs: [8.0, 9.5, 10.2, 11.0, 12.5, 14.0],
      thresholdFrameSamplesMs: [10.5, 15.2, 12.1],
      walkedToZ: -32.4,
      reachedHillside30m: true,
      renderer: "WebGPU",
    });
    assert.equal(report.renderer, "WebGPU");
    assert.equal(report.world_first_frame_ready_ms, 420);
    assert.equal(report.world_stream_complete_ms, 1850);
    assert.equal(report.world_stream_slice_ms_max, 2.9);
    assert.equal(report.world_threshold_crossing_max_frame_ms, 15.2);
    assert.ok(report.world_walk_p95_ms <= WORLD_WALK_TARGETS.walkP95Ms);
    assert.equal(report.walkFrames, 6);
    assert.equal(report.thresholdFrames, 3);
    assert.equal(report.reachedHillside30m, true);
    assert.equal(report.targetChecks.allMet, true);
  });

  // Verifies target checker catches each browser acceptance threshold violation.
  it("evaluateWorldWalkTargets flags missed browser acceptance targets", () => {
    const bad = evaluateWorldWalkTargets({
      world_first_frame_ready_ms: 1600,
      world_stream_complete_ms: 6500,
      world_stream_slice_ms_max: 5.5,
      world_walk_p95_ms: 19.0,
      world_threshold_crossing_max_frame_ms: 40.0,
    });
    assert.equal(bad.allMet, false);
    assert.equal(bad.checks.world_first_frame_ready_ms, false);
    assert.equal(bad.checks.world_stream_complete_ms, false);
    assert.equal(bad.checks.world_stream_slice_ms_max, false);
    assert.equal(bad.checks.world_walk_p95_ms, false);
    assert.equal(bad.checks.world_threshold_crossing_max_frame_ms, false);
  });

  // Handles empty sample arrays without throwing or producing NaN.
  it("handles empty walk sample arrays safely", () => {
    const report = summarizeWorldWalk({});
    assert.equal(report.walkFrames, 0);
    assert.equal(report.thresholdFrames, 0);
    assert.equal(report.renderer, "unknown");
  });

  // Exercises runWorldWalkBench end to end against a mocked Playwright browser.
  it("runs walk bench and summarizes evaluated page telemetry", async () => {
    let closed = false;
    const fakePage = {
      goto: async () => {},
      waitForFunction: async () => {},
      evaluate: async () => ({
        renderer: "WebGPU",
        firstFrameReadyMs: 480,
        streamCompleteMs: 1900,
        streamSliceMaxMs: 2.4,
        walkFrameSamplesMs: [7.2, 8.1, 9.4, 11.2],
        thresholdFrameSamplesMs: [9.4, 12.3],
        startReadouts: { inside: true },
        endReadouts: { inside: false },
      }),
      close: async () => { closed = true; },
    };
    const fakePlaywright = () => ({
      chromium: {
        launch: async () => ({
          newPage: async () => fakePage,
          close: async () => {},
        }),
      },
    });
    const report = await runWorldWalkBench(
      { allowSoftwareWalk: true, headed: false, timeoutMs: 5000 },
      process.cwd(),
      { loadPlaywright: fakePlaywright },
    );
    assert.equal(closed, true);
    assert.equal(report.renderer, "WebGPU");
    assert.equal(report.world_first_frame_ready_ms, 480);
    assert.equal(report.world_threshold_crossing_max_frame_ms, 12.3);
  });
});
