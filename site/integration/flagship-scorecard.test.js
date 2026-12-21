import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { parseCliArgs } from "../../scripts/browser-bench/args.js";
import {
  SCORECARD_TARGETS,
  buildFlagshipScorecard,
  evaluateScorecardAxes,
  extractFlagshipRealism,
  isSoftwareAdapterDescription,
  parseFlagshipRealismFloor,
} from "../../scripts/browser-bench/scorecard.js";
import {
  WALK_VIEWPORT,
  buildWalkProbeInitScript,
  launchRealGpuBrowser,
  measureFlagshipWalk,
  parseFrameReadoutMs,
  selectPeakQualityRung,
} from "../../scripts/browser-bench/walk.js";
import {
  readHeadCommit,
  readJsonIfExists,
  resolveWalkRealism,
  runFlagshipWalkBench,
} from "../../scripts/browser-bench/walk-runner.js";
import { runBrowserBench } from "../../scripts/browser-bench-runner.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

describe("flagship scorecard CLI and pure evaluators", () => {
  // Parses walk-mode flags and rejects invalid walk durations or missing paths.
  it("parses walk-mode CLI flags and validates arguments", () => {
    const opts = parseCliArgs([
      "--walk", "10",
      "--walk-query", "?gi=probes",
      "--report", "r.json",
      "--realism-floor", "floor.txt",
      "--scorecard-out", "sc.json",
      "--baseline", "base.json",
      "--headed",
      "--allow-software-walk",
    ]);
    assert.equal(opts.walkSeconds, 10);
    assert.equal(opts.walkQuery, "?gi=probes");
    assert.equal(opts.report, "r.json");
    assert.equal(opts.realismFloor, "floor.txt");
    assert.equal(opts.scorecardOut, "sc.json");
    assert.equal(opts.baseline, "base.json");
    assert.equal(opts.headed, true);
    assert.equal(opts.allowSoftwareWalk, true);

    assert.throws(() => parseCliArgs(["--walk", "0"]));
    assert.throws(() => parseCliArgs(["--walk", "abc"]));
    assert.throws(() => parseCliArgs(["--scorecard-out"]));
    assert.throws(() => parseCliArgs(["--baseline"]));
  });

  // Detects software rasterisers, parses flagship realism floor, and extracts realism entries from report.json.
  it("identifies software adapters and parses realism inputs", () => {
    assert.equal(isSoftwareAdapterDescription("Google SwiftShader", "", false), true);
    assert.equal(isSoftwareAdapterDescription("llvmpipe", "", false), true);
    assert.equal(isSoftwareAdapterDescription("Apple M3 Max", "", true), true);
    assert.equal(isSoftwareAdapterDescription("Apple Metal (M3)", "WebGPU", false), false);

    const floorText = fs.readFileSync(path.join(REPO_ROOT, "site/realism-floor.txt"), "utf8");
    assert.equal(parseFlagshipRealismFloor(floorText), 0.09);
    assert.equal(parseFlagshipRealismFloor("# comment only\nwalk flip 0.15\n"), null);
    assert.equal(parseFlagshipRealismFloor(null), null);

    const extracted = extractFlagshipRealism({
      commit: "abc1234",
      realism: [
        { slug: "walk", flip: 0.11 },
        { slug: "flagship-room", flip: 0.0442, floorFlip: 0.09, passed: true },
      ],
    });
    assert.deepEqual(extracted, {
      flip: 0.0442,
      floorFlip: 0.09,
      passed: true,
      commit: "abc1234",
      source: "realism-board",
    });
    assert.equal(extractFlagshipRealism({}), null);
  });

  // Evaluates load, usability, and realism axes against targets, baselines, and --slow-demo regressions.
  it("evaluates scorecard axes and detects cross-build regressions", () => {
    const clean = evaluateScorecardAxes({
      load: { timeToFirstPictureS: 1.5, timeToReadyS: 2.1 },
      usability: { walkFrameP95Ms: 15.2, pageFrameMs: 14.0 },
      realism: { flip: 0.044, floorFlip: 0.09 },
    });
    assert.equal(clean.verdict, "pass");
    assert.deepEqual(clean.regressions, []);

    const baseline = buildFlagshipScorecard({
      commit: "base111",
      recordedAt: "2026-12-19T00:00:00Z",
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      config: { viewport: WALK_VIEWPORT, walkSeconds: 10, breezeOn: true },
      load: { timeToFirstPictureMs: 1500, timeToFirstPictureS: 1.5, timeToReadyMs: 2100, timeToReadyS: 2.1 },
      usability: { walkFrameP50Ms: 14, walkFrameP95Ms: 16.0, pageFrameMs: 15.0 },
      realism: { flip: 0.044, floorFlip: 0.09 },
    });

    const regressed = buildFlagshipScorecard({
      commit: "bad222",
      recordedAt: "2026-12-20T00:00:00Z",
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      config: { viewport: WALK_VIEWPORT, walkSeconds: 10, breezeOn: true },
      load: { timeToFirstPictureMs: 3200, timeToFirstPictureS: 3.2, timeToReadyMs: 5000, timeToReadyS: 5.0 },
      usability: { walkFrameP50Ms: 42, walkFrameP95Ms: 48.6, pageFrameMs: 44.0 },
      realism: { flip: 0.085, floorFlip: 0.09 },
      baseline,
      previousHistory: baseline.history,
      historyLimit: 2,
      slowMs: 25,
    });
    assert.equal(regressed.verdict, "regression");
    assert.equal(regressed.axes.load.status, "regression");
    assert.equal(regressed.axes.usability.status, "regression");
    assert.equal(regressed.axes.realism.status, "regression");
    assert.equal(regressed.regressions.length, 3);
    assert.equal(regressed.history.length, 2);

    const slowedOnly = evaluateScorecardAxes({
      load: { timeToFirstPictureS: 1.8, timeToReadyS: 2.2 },
      usability: { walkFrameP95Ms: 45.0, pageFrameMs: 40.0 },
      realism: { flip: 0.04, floorFlip: 0.09 },
      slowMs: 25,
    });
    assert.equal(slowedOnly.verdict, "regression");
    assert.equal(slowedOnly.usabilityStatus, "regression");
  });

  // Validates walk probe script syntax, peak quality rung selection, and frame-time readout parsing.
  it("builds valid walk probe script selects peak rung and parses frame readout", () => {
    const script = buildWalkProbeInitScript({ slowMs: 25 });
    assert.ok(script.includes("__flagshipWalkProbe"));
    assert.ok(script.includes("const SLOW_MS = 25;"));
    assert.doesNotThrow(() => new Function(script));

    assert.equal(selectPeakQualityRung([]), "full");
    assert.equal(selectPeakQualityRung(["full", "render-scale", "gi-scale"]), "gi-scale");
    assert.equal(selectPeakQualityRung(["render-scale", "probe-gi", "full"]), "probe-gi");

    assert.equal(parseFrameReadoutMs("16.4 ms"), 16.4);
    assert.equal(parseFrameReadoutMs("–"), null);
    assert.equal(parseFrameReadoutMs(null), null);
  });

  // Exercises launchRealGpuBrowser channel selection and fallback plus measureFlagshipWalk directly on hardware and software adapters.
  it("launches Chrome with WebGPU flags and measures or refuses adapters in measureFlagshipWalk", async () => {
    const primaryChromium = {
      async launch(cfg) {
        return { kind: "chrome", cfg };
      },
    };
    const br1 = await launchRealGpuBrowser(primaryChromium, { headed: true });
    assert.equal(br1.kind, "chrome");
    assert.equal(br1.cfg.channel, "chrome");
    assert.equal(br1.cfg.headless, false);
    assert.ok(br1.cfg.args.includes("--enable-unsafe-webgpu"));

    const fallbackChromium = {
      attempts: 0,
      async launch(cfg) {
        this.attempts += 1;
        if (cfg.channel === "chrome") throw new Error("chrome channel missing");
        return { kind: "bundled", cfg };
      },
    };
    const br2 = await launchRealGpuBrowser(fallbackChromium, { headed: false });
    assert.equal(br2.kind, "bundled");
    assert.equal(br2.cfg.headless, true);
    assert.equal(fallbackChromium.attempts, 2);

    function makeMockWalkBrowser(adapterInfo) {
      let closed = false;
      let evalStep = 0;
      const page = {
        closed: () => closed,
        async addInitScript() {},
        async goto() {},
        async waitForFunction() {},
        locator: () => ({
          async boundingBox() { return { x: 0, y: 0, width: 100, height: 100 }; },
          async getAttribute() { return "false"; },
        }),
        async click() {},
        keyboard: { async down() {}, async up() {} },
        mouse: { async move() {}, async down() {}, async up() {} },
        async evaluate() {
          evalStep += 1;
          if (evalStep === 1) return adapterInfo;
          if (evalStep === 2) return undefined;
          if (evalStep === 3) {
            return {
              intervals: [15.5, 16.1, 16.4, 16.0],
              rungs: ["full", "render-scale"],
              frameText: "15.8 ms",
              scaleText: "85%",
              qualityRung: "render-scale",
            };
          }
          return { qualityRung: "full", useProbeGi: false, indirectText: "WebGPU ReSTIR GI" };
        },
        async close() { closed = true; },
      };
      return {
        page,
        async newPage() { return page; },
      };
    }

    const hwBrowser = makeMockWalkBrowser({
      renderer: "webgpu",
      rendererLabel: "WebGPU",
      rendererDetail: "Apple Metal M3",
      isFallback: false,
      marks: { firstPictureMs: 1400, readyMs: 2100 },
    });
    const hw = await measureFlagshipWalk(
      hwBrowser,
      4123,
      parseCliArgs(["--walk", "0.2"]),
      { machine: "Darwin arm64", browser: "Chrome 130" },
    );
    assert.equal(hw.adapter.software, false);
    assert.equal(hw.load.timeToFirstPictureS, 1.4);
    assert.equal(hw.usability.governorPeakRung, "render-scale");
    assert.equal(hw.usability.governorStillRung, "full");
    assert.equal(hw.usability.rtGiRestoredWhenStill, true);
    assert.equal(hwBrowser.page.closed(), true);

    const swBrowser = makeMockWalkBrowser({
      renderer: "webgl2",
      rendererLabel: "SwiftShader",
      rendererDetail: "Google SwiftShader",
      isFallback: true,
      marks: { firstPictureMs: 1500, readyMs: 2200 },
    });
    await assert.rejects(
      () =>
        measureFlagshipWalk(
          swBrowser,
          4123,
          parseCliArgs(["--walk", "0.2"]),
          { machine: "Linux x64", browser: "Chrome 130" },
        ),
      /Refusing to report flagship walk usability numbers from software adapter/,
    );
    assert.equal(swBrowser.page.closed(), true);
  });

  // Exercises walk-runner helpers and orchestration including file output, history merge, and regression gating.
  it("orchestrates walk bench persistence realism join and regression gating", async () => {
    assert.ok(typeof readHeadCommit(REPO_ROOT) === "string");
    assert.equal(readJsonIfExists(null), null);
    assert.equal(readJsonIfExists(path.join(REPO_ROOT, "does-not-exist.json")), null);

    const joined = resolveWalkRealism({
      report: { commit: "abc", realism: [{ slug: "flagship-room", flip: 0.048 }] },
      floorText: "flagship-room flip 0.09\n",
      existingScorecard: null,
    });
    assert.equal(joined.flip, 0.048);
    assert.equal(joined.floorFlip, 0.09);

    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "flagship-walk-runner-"));
    try {
      const outPath = path.join(dir, "scorecard.json");
      const opts = parseCliArgs(["--walk", "1", "--scorecard-out", outPath]);
      const fakeMeasure = async () => ({
        adapter: { renderer: "webgpu", description: "Apple Metal", software: false, machine: "Darwin", browser: "Chrome" },
        config: { viewport: WALK_VIEWPORT, walkSeconds: 1, breezeOn: true, query: "" },
        load: { timeToFirstPictureMs: 1200, timeToFirstPictureS: 1.2, timeToReadyMs: 1900, timeToReadyS: 1.9 },
        usability: {
          walkFrameP50Ms: 14.0,
          walkFrameP95Ms: 16.2,
          walkFrameP99Ms: 17.0,
          maxHitchMs: 18.0,
          walkFps: 71.4,
          pageFrameMs: 14.5,
          sampleCount: 60,
          governorPeakRung: "render-scale",
          governorStillRung: "full",
          rtGiRestoredWhenStill: true,
        },
      });
      const sc = await runFlagshipWalkBench(opts, REPO_ROOT, { measureWalk: fakeMeasure });
      assert.equal(sc.axes.load.status, "pass");
      assert.equal(sc.axes.usability.status, "pass");
      assert.equal(fs.existsSync(outPath), true);

      const slowedOpts = parseCliArgs([
        "--walk", "1",
        "--scorecard-out", outPath,
        "--slow-demo", "flagship-room",
        "--slow-ms", "25",
      ]);
      await assert.rejects(
        () =>
          runFlagshipWalkBench(slowedOpts, REPO_ROOT, {
            measureWalk: async () => {
              const m = await fakeMeasure();
              return { ...m, usability: { ...m.usability, walkFrameP95Ms: 48.0 } };
            },
          }),
        /Usability regression/,
      );
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("flagship scorecard live Chromium acceptance", () => {
  // Advisory acceptance test flagship_time_to_first_picture_s: verifies committed baseline and real browser flagship:first-picture and flagship:ready marks plus SwiftShader refusal.
  it("flagship_time_to_first_picture_s", async () => {
    const committed = JSON.parse(
      fs.readFileSync(path.join(REPO_ROOT, "site/status/flagship-scorecard.json"), "utf8"),
    );
    assert.equal(SCORECARD_TARGETS.firstPictureS, 2.5);
    assert.ok(
      committed.axes.load.timeToFirstPictureS <= SCORECARD_TARGETS.firstPictureS,
      `committed baseline first picture ${committed.axes.load.timeToFirstPictureS}s exceeded 2.5s`,
    );

    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "flagship-load-"));
    try {
      const outPath = path.join(dir, "scorecard.json");
      const sc = await runBrowserBench(
        [
          "--walk", "0.6",
          "--walk-query", "?gi=probes",
          "--allow-software-walk",
          "--no-gate",
          "--scorecard-out", outPath,
        ],
        REPO_ROOT,
      );
      assert.ok(sc.axes.load.timeToFirstPictureMs > 0, "expected positive flagship:first-picture mark");
      assert.ok(
        sc.axes.load.timeToReadyMs >= sc.axes.load.timeToFirstPictureMs,
        "expected flagship:ready mark at or after flagship:first-picture",
      );
      if (!sc.adapter.software) {
        assert.ok(
          sc.axes.load.timeToFirstPictureS <= SCORECARD_TARGETS.firstPictureS,
          `hardware cold load ${sc.axes.load.timeToFirstPictureS}s exceeded 2.5s target`,
        );
      } else {
        // Without --allow-software-walk, the walk harness must refuse SwiftShader usability numbers.
        await assert.rejects(
          () =>
            runBrowserBench(
              ["--walk", "0.5", "--walk-query", "?gi=probes", "--scorecard-out", outPath],
              REPO_ROOT,
            ),
          /Refusing to report flagship walk usability numbers from software adapter/,
        );
      }
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  // Advisory acceptance test flagship_walk_frame_ms_p95: runs a real scripted walk in headless Chromium and confirms --slow-demo flags usability regressions.
  it("flagship_walk_frame_ms_p95", async () => {
    assert.equal(SCORECARD_TARGETS.walkFrameP95Ms, 16.7);
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "flagship-walk-"));
    try {
      const outPath = path.join(dir, "scorecard.json");
      const sc = await runBrowserBench(
        [
          "--walk", "0.6",
          "--walk-query", "?gi=probes",
          "--allow-software-walk",
          "--no-gate",
          "--scorecard-out", outPath,
        ],
        REPO_ROOT,
      );
      assert.ok(sc.axes.usability.sampleCount > 0, "expected rAF samples during scripted walk");
      assert.ok(sc.axes.usability.walkFrameP95Ms > 0, "expected positive walk p95 frame time");
      assert.equal(sc.axes.usability.governorStillRung, "full");
      if (!sc.adapter.software) {
        assert.ok(
          sc.axes.usability.walkFrameP95Ms <= SCORECARD_TARGETS.walkFrameP95Ms,
          `hardware walk p95 ${sc.axes.usability.walkFrameP95Ms} ms exceeded 16.7 ms target`,
        );
      }

      // Deliberately slowed build (--slow-demo flagship-room --slow-ms 30) must trip the regression gate.
      await assert.rejects(
        () =>
          runBrowserBench(
            [
              "--walk", "0.6",
              "--walk-query", "?gi=probes",
              "--allow-software-walk",
              "--slow-demo", "flagship-room",
              "--slow-ms", "30",
              "--scorecard-out", outPath,
            ],
            REPO_ROOT,
          ),
        /Usability regression/,
      );
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });
});
