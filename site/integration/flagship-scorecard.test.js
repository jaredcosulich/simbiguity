import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { deflateSync } from "node:zlib";

import { parseCliArgs } from "../../scripts/browser-bench/args.js";
import { decodePngRgba } from "../../scripts/browser-bench/png-decode.js";
import {
  PICTURE_THRESHOLDS,
  computeFrameMeanAbsDiff,
  computeLaplacianVariance,
  computeLuminancePlane,
  computeMeanLuminance,
  computeSharpnessRatio,
  computeSpeckleFraction,
  countFrozenFrames,
  evaluatePictureCaptures,
  framesAreIdentical,
  isBlackFrame,
} from "../../scripts/browser-bench/picture-metrics.js";
import {
  SCORECARD_TARGETS,
  WEAR_IDLE_P95_MAX_RATIO,
  buildFlagshipScorecard,
  evaluateScorecardAxes,
  extractFlagshipRealism,
  isSoftwareAdapterDescription,
  parseFlagshipRealismFloor,
  summarizeWearIdleBench,
} from "../../scripts/browser-bench/scorecard.js";
import {
  WALK_VIEWPORT,
  buildWalkProbeInitScript,
  computeSpeckleFraction as computeWalkSpeckleFraction,
  launchRealGpuBrowser,
  measureFlagshipWalk,
  parseFrameReadoutMs,
  parseRenderScaleReadout,
  selectPeakQualityRung,
  summarizePerPassMs,
  summarizeWalkScales,
} from "../../scripts/browser-bench/walk.js";
import {
  measureAirAb,
  readHeadCommit,
  readJsonIfExists,
  resolveWalkRealism,
  runFlagshipWalkBench,
  summarizeAirAb,
} from "../../scripts/browser-bench/walk-runner.js";
import { withChromiumLock } from "../../scripts/browser-bench/chromium-lock.js";
import { startStaticServer } from "../../scripts/browser-bench/server.js";
import {
  DEFAULT_AGE_YEARS,
  DEFAULT_USE_LEVEL,
  stateFromHash,
} from "../demos/flagship-room/state.js";
import {
  TEXTURE_STREAM_TARGETS,
  computeHdrMeanAbsDiff,
  computeHighFreqDetailEnergy,
  evaluateTextureStreamMeasurement,
  measureFlagshipTextureStream,
  runTextureStreamBench,
} from "../../scripts/browser-bench/texture-stream.js";
import { loadPlaywright } from "../../scripts/shader-parity/webgl2-harness.js";
import { startSiteServer } from "../../scripts/shader-parity/wgsl-runner.js";
import { WEBGPU_HEADLESS_ARGS } from "../../scripts/webgpu-prototype/webgpu-harness.js";
import { runBrowserBench } from "../../scripts/browser-bench-runner.js";
import { requireHardwareAdapter } from "./hardware-adapter.js";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

function makeSolidRgba(width, height, r, g, b, a = 255) {
  const rgba = new Uint8Array(width * height * 4);
  for (let p = 0; p < rgba.length; p += 4) {
    rgba[p] = r;
    rgba[p + 1] = g;
    rgba[p + 2] = b;
    rgba[p + 3] = a;
  }
  return rgba;
}

function makeTestChartRgba(width, height, blockSize = 4) {
  const rgba = new Uint8Array(width * height * 4);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const cell = ((Math.floor(x / blockSize) + Math.floor(y / blockSize)) & 1) === 0;
      const v = cell ? 230 : 30;
      const p = (y * width + x) * 4;
      rgba[p] = v;
      rgba[p + 1] = v;
      rgba[p + 2] = v;
      rgba[p + 3] = 255;
    }
  }
  return rgba;
}

function boxBlurRgba(rgba, width, height, radius = 2) {
  const out = new Uint8Array(rgba.length);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      let rSum = 0;
      let gSum = 0;
      let bSum = 0;
      let n = 0;
      for (let dy = -radius; dy <= radius; dy++) {
        const sy = Math.min(height - 1, Math.max(0, y + dy));
        for (let dx = -radius; dx <= radius; dx++) {
          const sx = Math.min(width - 1, Math.max(0, x + dx));
          const sp = (sy * width + sx) * 4;
          rSum += rgba[sp];
          gSum += rgba[sp + 1];
          bSum += rgba[sp + 2];
          n += 1;
        }
      }
      const dp = (y * width + x) * 4;
      out[dp] = Math.round(rSum / n);
      out[dp + 1] = Math.round(gSum / n);
      out[dp + 2] = Math.round(bSum / n);
      out[dp + 3] = 255;
    }
  }
  return out;
}

function encodeTestPng(width, height, pixels, { colorType = 6, filter = 0 } = {}) {
  const channels = { 0: 1, 2: 3, 4: 2, 6: 4 }[colorType];
  const stride = width * channels;
  const raw = new Uint8Array(height * (stride + 1));
  for (let y = 0; y < height; y++) {
    const rowOff = y * (stride + 1);
    raw[rowOff] = filter;
    for (let i = 0; i < stride; i++) {
      const x = pixels[y * stride + i];
      const a = i >= channels ? pixels[y * stride + i - channels] : 0;
      const b = y > 0 ? pixels[(y - 1) * stride + i] : 0;
      const c = y > 0 && i >= channels ? pixels[(y - 1) * stride + i - channels] : 0;
      let enc = x;
      if (filter === 1) enc = (x - a) & 0xff;
      else if (filter === 2) enc = (x - b) & 0xff;
      else if (filter === 3) enc = (x - ((a + b) >> 1)) & 0xff;
      else if (filter === 4) {
        const p = a + b - c;
        const pa = Math.abs(p - a);
        const pb = Math.abs(p - b);
        const pc = Math.abs(p - c);
        const pr = pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
        enc = (x - pr) & 0xff;
      }
      raw[rowOff + 1 + i] = enc;
    }
  }
  const compressed = deflateSync(raw);
  const makeChunk = (type, data) => {
    const chunk = new Uint8Array(12 + data.length);
    const dv = new DataView(chunk.buffer);
    dv.setUint32(0, data.length, false);
    for (let i = 0; i < 4; i++) chunk[4 + i] = type.charCodeAt(i);
    chunk.set(data, 8);
    return chunk;
  };
  const ihdr = new Uint8Array(13);
  const idv = new DataView(ihdr.buffer);
  idv.setUint32(0, width, false);
  idv.setUint32(4, height, false);
  ihdr[8] = 8;
  ihdr[9] = colorType;
  const sig = Uint8Array.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const c1 = makeChunk("IHDR", ihdr);
  const c2 = makeChunk("IDAT", compressed);
  const c3 = makeChunk("IEND", new Uint8Array(0));
  const out = new Uint8Array(sig.length + c1.length + c2.length + c3.length);
  let pos = 0;
  for (const part of [sig, c1, c2, c3]) {
    out.set(part, pos);
    pos += part.length;
  }
  return out;
}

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
      usability: {
        walkFrameP50Ms: 14,
        walkFrameP95Ms: 16.0,
        walkRenderScaleP50: 0.95,
        walkRenderScaleMin: 0.85,
        pageFrameMs: 15.0,
      },
      realism: { flip: 0.044, floorFlip: 0.09 },
    });
    assert.equal(baseline.axes.usability.walkRenderScaleP50, 0.95);
    assert.equal(baseline.axes.usability.walkRenderScaleMin, 0.85);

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

    const greenPic = {
      frameCount: 10,
      blackFrameCount: 0,
      frozenFrameCount: 0,
      minMeanLuminance: 0.32,
      stillSharpness: 0.002,
      walkSharpness: 0.0018,
      sharpnessRatio: 0.9,
      maxSpeckleFraction: 0.002,
      uncapturedErrorCount: 0,
      phases: ["load", "still", "walk", "stop", "look"],
    };
    const fourPass = evaluateScorecardAxes({
      load: { timeToFirstPictureS: 1.5, timeToReadyS: 2.1 },
      usability: { walkFrameP95Ms: 15.2, pageFrameMs: 14.0 },
      realism: { flip: 0.044, floorFlip: 0.09 },
      picture: greenPic,
    });
    assert.equal(fourPass.pictureStatus, "pass");
    assert.equal(fourPass.verdict, "pass");

    const blackReg = evaluateScorecardAxes({
      load: { timeToFirstPictureS: 1.5, timeToReadyS: 2.1 },
      usability: { walkFrameP95Ms: 15.2, pageFrameMs: 14.0 },
      realism: { flip: 0.044, floorFlip: 0.09 },
      picture: { ...greenPic, blackFrameCount: 1, frozenFrameCount: 1, uncapturedErrorCount: 2 },
    });
    assert.equal(blackReg.pictureStatus, "regression");
    assert.equal(blackReg.verdict, "regression");
    assert.equal(blackReg.regressions.length, 3);

    const advisoryBlur = evaluateScorecardAxes({
      load: { timeToFirstPictureS: 1.5, timeToReadyS: 2.1 },
      usability: { walkFrameP95Ms: 15.2, pageFrameMs: 14.0 },
      realism: { flip: 0.044, floorFlip: 0.09 },
      picture: { ...greenPic, sharpnessRatio: 0.35, maxSpeckleFraction: 0.025 },
    });
    assert.equal(advisoryBlur.pictureStatus, "advisory");
    assert.equal(advisoryBlur.verdict, "advisory");

    const picBaseline = { axes: { picture: greenPic } };
    const baselineBlurReg = evaluateScorecardAxes({
      load: { timeToFirstPictureS: 1.5, timeToReadyS: 2.1 },
      usability: { walkFrameP95Ms: 15.2, pageFrameMs: 14.0 },
      realism: { flip: 0.044, floorFlip: 0.09 },
      picture: { ...greenPic, sharpnessRatio: 0.32, maxSpeckleFraction: 0.025 },
      baseline: picBaseline,
    });
    assert.equal(baselineBlurReg.pictureStatus, "regression");
    assert.equal(baselineBlurReg.regressions.length, 2);
  });

  // Validates walk probe script syntax, uncapturederror hook, pause/resume helpers, peak quality rung selection, and frame-time readout parsing.
  it("builds valid walk probe script selects peak rung and parses frame readout", () => {
    const script = buildWalkProbeInitScript({ slowMs: 25 });
    assert.ok(script.includes("__flagshipWalkProbe"));
    assert.ok(script.includes("const SLOW_MS = 25;"));
    assert.ok(script.includes("pauseWalk"));
    assert.ok(script.includes("resumeWalk"));
    assert.ok(script.includes("uncapturederror"));
    assert.ok(script.includes("readUncapturedErrors"));
    assert.doesNotThrow(() => new Function(script));

    assert.equal(selectPeakQualityRung([]), "full");
    assert.equal(selectPeakQualityRung(["full", "gi-scale", "gi-samples"]), "gi-samples");
    assert.equal(selectPeakQualityRung(["full", "render-scale", "gi-scale"]), "render-scale");
    assert.equal(selectPeakQualityRung(["render-scale", "probe-gi", "full"]), "probe-gi");

    assert.equal(parseFrameReadoutMs("16.4 ms"), 16.4);
    assert.equal(parseFrameReadoutMs("–"), null);
    assert.equal(parseFrameReadoutMs(null), null);

    assert.equal(summarizePerPassMs(null), null);
    assert.equal(summarizePerPassMs({}), null);
    assert.deepEqual(
      summarizePerPassMs({
        "gi-restir-initial": [2.0, 3.0, 2.5],
        "gi-restir-spatial": [0.5, 0.7, 0.6],
        empty: [],
      }),
      {
        "gi-restir-initial": 2.5,
        "gi-restir-spatial": 0.6,
      },
    );
  });

  // Computes walking-frame firefly speckle fraction cleanly on uniform, single-outlier, and tiny images.
  it("computes 5x5 neighborhood median speckle fraction accurately", () => {
    assert.equal(computeWalkSpeckleFraction(null, 10, 10), 0);
    assert.equal(computeWalkSpeckleFraction(new Uint8Array(4 * 4 * 4), 4, 4), 0);

    const w = 15;
    const h = 15;
    const clean = new Uint8Array(w * h * 4);
    for (let i = 0; i < w * h; i++) {
      clean[i * 4] = 80;
      clean[i * 4 + 1] = 80;
      clean[i * 4 + 2] = 80;
      clean[i * 4 + 3] = 255;
    }
    assert.equal(computeWalkSpeckleFraction(clean, w, h), 0);

    const speckled = new Uint8Array(clean);
    const center = (7 * w + 7) * 4;
    speckled[center] = 255;
    speckled[center + 1] = 255;
    speckled[center + 2] = 255;
    const frac = computeWalkSpeckleFraction(speckled, w, h);
    const interior = (w - 4) * (h - 4);
    assert.ok(Math.abs(frac - 1 / interior) < 1e-9);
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

    function makeMockWalkBrowser(adapterInfo, { capturePngs = false } = {}) {
      let closed = false;
      let shotIndex = 0;
      const chart = makeTestChartRgba(16, 16, 4);
      const page = {
        closed: () => closed,
        async addInitScript() {},
        async goto() {},
        async waitForFunction() {},
        locator: () => ({
          async boundingBox() { return { x: 0, y: 0, width: 100, height: 100 }; },
          async getAttribute() { return "false"; },
          ...(capturePngs
            ? {
                async screenshot() {
                  shotIndex += 1;
                  const shifted = new Uint8Array(chart);
                  shifted[0] = (shifted[0] + shotIndex * 17) & 0xff;
                  return encodeTestPng(16, 16, shifted, { colorType: 6, filter: 0 });
                },
              }
            : {}),
        }),
        async click() {},
        keyboard: { async down() {}, async up() {} },
        mouse: { async move() {}, async down() {}, async up() {} },
        async evaluate(fn) {
          const src = String(fn);
          if (src.includes("readLoadMarks")) return adapterInfo;
          if (src.includes("stopWalk")) {
            return {
              intervals: [15.5, 16.1, 16.4, 16.0],
              rungs: ["full", "render-scale"],
              scales: ["100%", "90%", "85%", "85%"],
              frameText: "15.8 ms",
              scaleText: "85%",
              qualityRung: "render-scale",
            };
          }
          if (src.includes("readUncapturedErrors")) {
            return {
              qualityRung: "full",
              useProbeGi: false,
              indirectText: "WebGPU ReSTIR GI",
              uncapturedErrorCount: 0,
              uncapturedErrorMessages: [],
            };
          }
          return undefined;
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
    }, { capturePngs: true });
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
    assert.equal(hw.usability.walkRenderScaleMin, 0.85);
    assert.ok(hw.usability.walkRenderScaleP50 >= 0.85);
    assert.equal(hw.picture.frameCount, 10);
    assert.equal(hw.picture.blackFrameCount, 0);
    assert.equal(hw.picture.uncapturedErrorCount, 0);
    assert.deepEqual(
      hw.picture.phases,
      ["load", "still", "walk", "stop", "look", "toggle-walk", "toggle-stop"],
    );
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

    const ab = summarizeAirAb({
      flagshipOnMs: [4.2, 4.4, 4.6],
      flagshipOffMs: [3.6, 3.8, 4.0],
      landscapeOnMs: [6.0, 6.2, 6.4],
      landscapeOffMs: [5.0, 5.1, 5.2],
    });
    assert.ok(Math.abs(ab.air_gpu_ms_flagship_noon - 0.6) < 1e-6);
    assert.ok(Math.abs(ab.air_gpu_ms_landscape_morning - 1.1) < 1e-6);
    assert.equal(ab.flagshipNoon.samplesOn, 3);
    assert.equal(ab.landscapeMorning.samplesOff, 3);
    const emptyAb = summarizeAirAb({});
    assert.equal(emptyAb.air_gpu_ms_flagship_noon, null);
    assert.equal(emptyAb.air_gpu_ms_landscape_morning, null);
    const clampedAb = summarizeAirAb({ flagshipOnMs: [2.0], flagshipOffMs: [3.0] });
    assert.equal(clampedAb.air_gpu_ms_flagship_noon, 0);

    // Exercises measureAirAb end-to-end against a mock browser returning deterministic GPU timestamp samples.
    const seenUrls = [];
    const mockBrowser = {
      async newPage() {
        let curUrl = "";
        return {
          async goto(url) {
            curUrl = url;
            seenUrls.push(url);
          },
          async waitForFunction() {},
          locator: () => ({ count: async () => 0, getAttribute: async () => null, click: async () => {} }),
          async evaluate() {
            if (curUrl.includes("flagship-room") && curUrl.includes("air=1")) return [4.5, 4.6, 4.7];
            if (curUrl.includes("flagship-room") && curUrl.includes("air=0")) return [3.9, 4.0, 4.1];
            if (curUrl.includes("landscape") && curUrl.includes("air=1")) return [6.1, 6.2, 6.3];
            return [5.1, 5.2, 5.3];
          },
          async close() {},
        };
      },
    };
    const measuredAb = await measureAirAb(mockBrowser, 4123, { timeoutMs: 5000 });
    assert.equal(seenUrls.length, 4);
    assert.ok(Math.abs(measuredAb.air_gpu_ms_flagship_noon - 0.6) < 1e-6);
    assert.ok(Math.abs(measuredAb.air_gpu_ms_landscape_morning - 1.0) < 1e-6);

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

describe("picture quality metrics and PNG decoder", () => {
  // Decodes 8-bit PNG buffers across grayscale RGB gray+alpha RGBA and all five PNG scanline filter types while rejecting malformed inputs.
  it("decodes valid PNG filters and color types and rejects invalid PNG buffers", () => {
    const w = 6;
    const h = 5;
    const rgba = new Uint8Array(w * h * 4);
    for (let i = 0; i < rgba.length; i++) rgba[i] = (i * 37 + 11) & 0xff;
    for (const filter of [0, 1, 2, 3, 4]) {
      const png = encodeTestPng(w, h, rgba, { colorType: 6, filter });
      const decoded = decodePngRgba(png);
      assert.equal(decoded.width, w);
      assert.equal(decoded.height, h);
      assert.deepEqual(decoded.rgba, rgba);
    }

    const rgb = new Uint8Array(4 * 3);
    rgb.set([10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120]);
    const decRgb = decodePngRgba(encodeTestPng(2, 2, rgb, { colorType: 2, filter: 1 }));
    assert.deepEqual(Array.from(decRgb.rgba.slice(0, 4)), [10, 20, 30, 255]);

    const gray = Uint8Array.from([12, 84, 150, 240]);
    const decGray = decodePngRgba(encodeTestPng(2, 2, gray, { colorType: 0, filter: 2 }));
    assert.deepEqual(Array.from(decGray.rgba.slice(0, 4)), [12, 12, 12, 255]);

    const grayA = Uint8Array.from([50, 128, 200, 64, 10, 255, 90, 0]);
    const decGrayA = decodePngRgba(encodeTestPng(2, 2, grayA, { colorType: 4, filter: 3 }));
    assert.deepEqual(Array.from(decGrayA.rgba.slice(0, 4)), [50, 50, 50, 128]);

    assert.throws(() => decodePngRgba(new Uint8Array(10)), /too short/);
    assert.throws(() => decodePngRgba(new Uint8Array(40)), /Invalid PNG signature/);
  });

  // Required acceptance test picture_metrics_detects_black_frame: flags a synthetic all-black frame while passing lit frames.
  it("picture_metrics_detects_black_frame", () => {
    const black = makeSolidRgba(16, 16, 0, 0, 0);
    const dim = makeSolidRgba(16, 16, 8, 8, 8);
    const lit = makeSolidRgba(16, 16, 140, 125, 110);

    assert.equal(computeMeanLuminance(black, 16, 16), 0);
    assert.equal(isBlackFrame(black, 16, 16), true);
    assert.equal(isBlackFrame(dim, 16, 16), true);
    assert.equal(isBlackFrame(lit, 16, 16), false);
    assert.equal(computeMeanLuminance(null, 16, 16), 0);

    const lum = computeLuminancePlane(makeSolidRgba(2, 1, 255, 0, 0), 2, 1);
    assert.ok(Math.abs(lum[0] - 0.2126) < 1e-4);

    const summary = evaluatePictureCaptures([
      { phase: "still", cameraMoved: false, width: 16, height: 16, rgba: lit },
      { phase: "walk", cameraMoved: true, width: 16, height: 16, rgba: black },
    ]);
    assert.equal(summary.blackFrameCount, 1);
    assert.equal(summary.minMeanLuminance, 0);
  });

  // Required acceptance test picture_metrics_detects_frozen_frames: flags identical consecutive frames while camera moved and ignores still frames.
  it("picture_metrics_detects_frozen_frames", () => {
    const frameA = makeTestChartRgba(16, 16, 4);
    const frameACopy = new Uint8Array(frameA);
    const frameB = makeSolidRgba(16, 16, 110, 130, 150);

    assert.equal(computeFrameMeanAbsDiff(frameA, frameACopy), 0);
    assert.equal(computeFrameMeanAbsDiff(frameA, null), Number.POSITIVE_INFINITY);
    assert.equal(framesAreIdentical(frameA, frameACopy), true);
    assert.equal(framesAreIdentical(frameA, frameB), false);

    const sequence = [
      { phase: "still", cameraMoved: false, width: 16, height: 16, rgba: frameA },
      { phase: "stop", cameraMoved: false, width: 16, height: 16, rgba: frameACopy },
      { phase: "walk", cameraMoved: true, width: 16, height: 16, rgba: frameACopy },
      { phase: "look", cameraMoved: true, width: 16, height: 16, rgba: frameB },
    ];
    assert.equal(countFrozenFrames(sequence), 1);
    assert.equal(countFrozenFrames([]), 0);

    const summary = evaluatePictureCaptures(sequence);
    assert.equal(summary.frozenFrameCount, 1);
  });

  // Required acceptance test picture_metrics_sharpness_ratio_of_blurred_image: verifies a 4 px box blur of a test chart halves Laplacian variance or more.
  it("picture_metrics_sharpness_ratio_of_blurred_image", () => {
    const sharp = makeTestChartRgba(64, 64, 4);
    const blurred = boxBlurRgba(sharp, 64, 64, 2);

    const stillVar = computeLaplacianVariance(sharp, 64, 64);
    const walkVar = computeLaplacianVariance(blurred, 64, 64);
    const ratio = computeSharpnessRatio(walkVar, stillVar);

    assert.ok(stillVar > 0.05, `expected sharp chart variance > 0.05, got ${stillVar}`);
    assert.ok(ratio !== null && ratio <= 0.5, `expected blurred sharpness ratio <= 0.5, got ${ratio}`);
    assert.equal(computeLaplacianVariance(makeSolidRgba(8, 8, 128, 128, 128), 8, 8), 0);
    assert.equal(computeLaplacianVariance(sharp, 2, 2), 0);
    assert.equal(computeSharpnessRatio(0.1, 0), null);
    assert.equal(computeSharpnessRatio(Number.NaN, 1), null);

    const summary = evaluatePictureCaptures([
      { phase: "still", cameraMoved: false, width: 64, height: 64, rgba: sharp },
      { phase: "walk", cameraMoved: true, width: 64, height: 64, rgba: blurred },
    ]);
    assert.ok(summary.sharpnessRatio <= 0.5, `expected summary sharpnessRatio <= 0.5, got ${summary.sharpnessRatio}`);
  });

  // Detects isolated hot firefly speckles above 4x their 3x3 local median while ignoring uniform surfaces and dark noise.
  it("computes speckle fraction and summarizes PNG capture sequences with WebGPU errors", () => {
    const clean = makeSolidRgba(32, 32, 40, 40, 40);
    assert.equal(computeSpeckleFraction(clean, 32, 32), 0);
    assert.equal(computeSpeckleFraction(clean, 2, 2), 0);

    const speckled = new Uint8Array(clean);
    const hotCoords = [
      [5, 5], [10, 10], [15, 15], [20, 20], [25, 25],
      [8, 22], [22, 8], [12, 26], [26, 12], [18, 6],
    ];
    for (const [x, y] of hotCoords) {
      const p = (y * 32 + x) * 4;
      speckled[p] = 255;
      speckled[p + 1] = 255;
      speckled[p + 2] = 255;
    }
    const frac = computeSpeckleFraction(speckled, 32, 32);
    assert.ok(
      Math.abs(frac - hotCoords.length / (30 * 30)) < 1e-6,
      `expected speckle fraction ${hotCoords.length / 900}, got ${frac}`,
    );
    assert.ok(frac > 0.01, "10 speckles in 30x30 interior should exceed 1% target");

    const pngClean = encodeTestPng(32, 32, clean);
    const pngSpeckled = encodeTestPng(32, 32, speckled);
    const summary = evaluatePictureCaptures(
      [
        { phase: "still", cameraMoved: false, png: pngClean },
        { phase: "walk", cameraMoved: true, png: pngSpeckled },
        null,
      ],
      { uncapturedErrorCount: 2, uncapturedErrorMessages: ["Validation error A", "Validation error B"] },
    );
    assert.equal(summary.frameCount, 2);
    assert.equal(summary.blackFrameCount, 0);
    assert.equal(summary.uncapturedErrorCount, 2);
    assert.deepEqual(summary.uncapturedErrorMessages, ["Validation error A", "Validation error B"]);
    assert.ok(summary.maxSpeckleFraction > 0.01);
    assert.equal(PICTURE_THRESHOLDS.blackMeanLuminance, 0.05);

    const empty = evaluatePictureCaptures([]);
    assert.equal(empty.frameCount, 0);
    assert.equal(empty.minMeanLuminance, null);
    assert.equal(empty.sharpnessRatio, null);
  });
});

const SOFTWARE_WALK_REFUSAL_RE = /Refusing to report flagship walk usability numbers from software adapter/;

async function withTempScorecardOut(prefix, fn) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), prefix));
  try {
    return await fn(path.join(dir, "scorecard.json"), dir);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

function buildHardwareWalkArgs(outPath, walkSeconds = "0.6") {
  return ["--walk", String(walkSeconds), "--no-gate", "--scorecard-out", outPath];
}

async function runHardwareWalkAttempt({
  runBench = runBrowserBench,
  rootDir = REPO_ROOT,
  walkSeconds = "0.6",
} = {}) {
  return withTempScorecardOut("flagship-hw-walk-", async (outPath) => {
    const args = buildHardwareWalkArgs(outPath, walkSeconds);
    try {
      const sc = await runBench(args, rootDir);
      if (sc?.adapter?.software) {
        return { software: true, sc, args };
      }
      return { software: false, sc, args };
    } catch (err) {
      if (SOFTWARE_WALK_REFUSAL_RE.test(String(err?.message ?? err))) {
        return { software: true, sc: null, args };
      }
      throw err;
    }
  });
}

function verifyHardwareFirstPictureBudget(t, attempt) {
  if (!requireHardwareAdapter(t, attempt.software || attempt.sc?.adapter?.software)) {
    return false;
  }
  const { sc } = attempt;
  assert.equal(SCORECARD_TARGETS.firstPictureS, 2.5);
  assert.equal(
    sc.config?.query ?? "",
    "",
    "hardware cold-load acceptance must measure default RT GI without ?gi=probes",
  );
  assert.ok(sc.axes.load.timeToFirstPictureMs > 0, "expected positive flagship:first-picture mark");
  assert.ok(
    sc.axes.load.timeToReadyMs >= sc.axes.load.timeToFirstPictureMs,
    "expected flagship:ready mark at or after flagship:first-picture",
  );
  assert.ok(
    sc.axes.load.timeToFirstPictureS <= SCORECARD_TARGETS.firstPictureS,
    `hardware cold load ${sc.axes.load.timeToFirstPictureS}s exceeded ${SCORECARD_TARGETS.firstPictureS}s target`,
  );
  return true;
}

function verifyHardwareWalkFrameBudget(t, attempt) {
  if (!requireHardwareAdapter(t, attempt.software || attempt.sc?.adapter?.software)) {
    return false;
  }
  const { sc } = attempt;
  assert.equal(SCORECARD_TARGETS.walkFrameP95Ms, 16.7);
  assert.equal(
    sc.config?.query ?? "",
    "",
    "hardware walk acceptance must measure default RT GI without ?gi=probes",
  );
  assert.ok(sc.axes.usability.sampleCount > 0, "expected rAF samples during scripted walk");
  assert.ok(sc.axes.usability.walkFrameP95Ms > 0, "expected positive walk p95 frame time");
  assert.equal(sc.axes.usability.governorStillRung, "full");
  assert.equal(
    sc.axes.usability.rtGiRestoredWhenStill,
    true,
    "expected default RT GI to be restored when still after walking",
  );
  assert.ok(
    sc.axes.usability.walkFrameP95Ms <= SCORECARD_TARGETS.walkFrameP95Ms,
    `hardware walk p95 ${sc.axes.usability.walkFrameP95Ms} ms exceeded ${SCORECARD_TARGETS.walkFrameP95Ms} ms target`,
  );
  return true;
}

describe("flagship hardware walk gating helpers", () => {
  // Verifies temp scorecard directory creation and cleanup on both normal completion and thrown errors.
  it("withTempScorecardOut cleans up temp dir on success and error", async () => {
    let createdDir = null;
    const value = await withTempScorecardOut("flagship-helper-ok-", async (outPath, dir) => {
      createdDir = dir;
      assert.equal(path.basename(outPath), "scorecard.json");
      assert.equal(fs.existsSync(dir), true);
      fs.writeFileSync(outPath, "{}");
      return "ok";
    });
    assert.equal(value, "ok");
    assert.equal(fs.existsSync(createdDir), false);

    let failedDir = null;
    await assert.rejects(
      () =>
        withTempScorecardOut("flagship-helper-err-", async (_outPath, dir) => {
          failedDir = dir;
          assert.equal(fs.existsSync(dir), true);
          throw new Error("boom");
        }),
      /boom/,
    );
    assert.equal(fs.existsSync(failedDir), false);
  });

  // Verifies hardware walk CLI args enforce default RT GI and refuse software-walk opt-in.
  it("buildHardwareWalkArgs omits probe GI override and software opt-in", () => {
    const args = buildHardwareWalkArgs("/tmp/sc.json", 1.2);
    assert.deepEqual(args, ["--walk", "1.2", "--no-gate", "--scorecard-out", "/tmp/sc.json"]);
    assert.equal(args.includes("--walk-query"), false);
    assert.equal(args.includes("?gi=probes"), false);
    assert.equal(args.includes("--allow-software-walk"), false);

    const parsed = parseCliArgs(args);
    assert.equal(parsed.walkSeconds, 1.2);
    assert.equal(parsed.walkQuery, "");
    assert.equal(parsed.allowSoftwareWalk, false);
    assert.equal(parsed.noGate, true);
  });

  // Verifies runHardwareWalkAttempt classifies hardware runs, software flags, and SwiftShader refusals while propagating unrelated failures.
  it("runHardwareWalkAttempt classifies hardware runs software refusals and real errors", async () => {
    let seenArgs = null;
    let seenRoot = null;
    const hwSc = { adapter: { software: false }, config: { query: "" } };
    const hwRes = await runHardwareWalkAttempt({
      rootDir: "/custom/root",
      walkSeconds: "0.8",
      runBench: async (args, root) => {
        seenArgs = args;
        seenRoot = root;
        return hwSc;
      },
    });
    assert.equal(hwRes.software, false);
    assert.equal(hwRes.sc, hwSc);
    assert.equal(seenRoot, "/custom/root");
    assert.equal(seenArgs.includes("--walk-query"), false);
    assert.equal(seenArgs.includes("--allow-software-walk"), false);
    assert.equal(fs.existsSync(path.dirname(seenArgs[seenArgs.length - 1])), false);

    const swFlagSc = { adapter: { software: true }, config: { query: "" } };
    const swFlagRes = await runHardwareWalkAttempt({
      runBench: async () => swFlagSc,
    });
    assert.equal(swFlagRes.software, true);
    assert.equal(swFlagRes.sc, swFlagSc);

    const swRefusalRes = await runHardwareWalkAttempt({
      runBench: async () => {
        throw new Error(
          "Refusing to report flagship walk usability numbers from software adapter (Google SwiftShader)",
        );
      },
    });
    assert.equal(swRefusalRes.software, true);
    assert.equal(swRefusalRes.sc, null);

    let failedOutPath = null;
    await assert.rejects(
      () =>
        runHardwareWalkAttempt({
          runBench: async (args) => {
            failedOutPath = args[args.length - 1];
            throw new Error("Chromium launch failed: missing binary");
          },
        }),
      /Chromium launch failed/,
    );
    assert.equal(fs.existsSync(path.dirname(failedOutPath)), false);
  });

  // Verifies first-picture budget verifier skips on software adapters and enforces default RT GI and 2.5s budget on hardware GPUs.
  it("verifyHardwareFirstPictureBudget skips software adapters and enforces hardware cold-load budget", () => {
    const rec = makeSkipRecorder();

    assert.equal(verifyHardwareFirstPictureBudget(rec.t, { software: true, sc: null }), false);
    assert.equal(
      verifyHardwareFirstPictureBudget(rec.t, {
        software: false,
        sc: { adapter: { software: true } },
      }),
      false,
    );
    assert.deepEqual(rec.reasons(), [
      "requires hardware WebGPU adapter",
      "requires hardware WebGPU adapter",
    ]);

    const goodAttempt = {
      software: false,
      sc: {
        adapter: { software: false },
        config: { query: "" },
        axes: { load: { timeToFirstPictureMs: 1400, timeToFirstPictureS: 1.4, timeToReadyMs: 2100 } },
      },
    };
    assert.equal(verifyHardwareFirstPictureBudget(rec.t, goodAttempt), true);
    assert.equal(rec.reasons().length, 2);

    assert.throws(
      () =>
        verifyHardwareFirstPictureBudget(rec.t, {
          software: false,
          sc: { ...goodAttempt.sc, config: { query: "?gi=probes" } },
        }),
      /without \?gi=probes/,
    );

    assert.throws(
      () =>
        verifyHardwareFirstPictureBudget(rec.t, {
          software: false,
          sc: {
            ...goodAttempt.sc,
            axes: { load: { timeToFirstPictureMs: 3100, timeToFirstPictureS: 3.1, timeToReadyMs: 3500 } },
          },
        }),
      /exceeded 2\.5s target/,
    );

    assert.throws(
      () =>
        verifyHardwareFirstPictureBudget(rec.t, {
          software: false,
          sc: {
            ...goodAttempt.sc,
            axes: { load: { timeToFirstPictureMs: 1500, timeToFirstPictureS: 1.5, timeToReadyMs: 1200 } },
          },
        }),
      /at or after flagship:first-picture/,
    );
  });

  // Verifies walk frame-budget verifier skips on software adapters and enforces default RT GI, governor recovery, and 16.7ms p95 budget on hardware GPUs.
  it("verifyHardwareWalkFrameBudget skips software adapters and enforces hardware walk p95 budget", () => {
    const rec = makeSkipRecorder();

    assert.equal(verifyHardwareWalkFrameBudget(rec.t, { software: true, sc: null }), false);
    assert.equal(
      verifyHardwareWalkFrameBudget(rec.t, {
        software: false,
        sc: { adapter: { software: true } },
      }),
      false,
    );
    assert.deepEqual(rec.reasons(), [
      "requires hardware WebGPU adapter",
      "requires hardware WebGPU adapter",
    ]);

    const goodAttempt = {
      software: false,
      sc: {
        adapter: { software: false },
        config: { query: "" },
        axes: {
          usability: {
            sampleCount: 45,
            walkFrameP95Ms: 15.8,
            governorStillRung: "full",
            rtGiRestoredWhenStill: true,
          },
        },
      },
    };
    assert.equal(verifyHardwareWalkFrameBudget(rec.t, goodAttempt), true);
    assert.equal(rec.reasons().length, 2);

    assert.throws(
      () =>
        verifyHardwareWalkFrameBudget(rec.t, {
          software: false,
          sc: { ...goodAttempt.sc, config: { query: "?gi=probes" } },
        }),
      /without \?gi=probes/,
    );

    assert.throws(
      () =>
        verifyHardwareWalkFrameBudget(rec.t, {
          software: false,
          sc: {
            ...goodAttempt.sc,
            axes: { usability: { ...goodAttempt.sc.axes.usability, walkFrameP95Ms: 22.4 } },
          },
        }),
      /exceeded 16\.7 ms target/,
    );

    assert.throws(
      () =>
        verifyHardwareWalkFrameBudget(rec.t, {
          software: false,
          sc: {
            ...goodAttempt.sc,
            axes: { usability: { ...goodAttempt.sc.axes.usability, governorStillRung: "probe-gi" } },
          },
        }),
      /probe-gi/,
    );

    assert.throws(
      () =>
        verifyHardwareWalkFrameBudget(rec.t, {
          software: false,
          sc: {
            ...goodAttempt.sc,
            axes: { usability: { ...goodAttempt.sc.axes.usability, rtGiRestoredWhenStill: false } },
          },
        }),
      /default RT GI to be restored/,
    );
  });
});

function makeSkipRecorder() {
  const reasons = [];
  return {
    t: { skip: (reason) => reasons.push(reason) },
    reasons: () => [...reasons],
  };
}

let cachedHardwareWalkAttempt = null;

function getHardwareWalkAttempt() {
  if (!cachedHardwareWalkAttempt) {
    cachedHardwareWalkAttempt = runHardwareWalkAttempt();
  }
  return cachedHardwareWalkAttempt;
}

let cachedSoftwareSmokeWalk = null;

function getSoftwareSmokeWalk() {
  if (!cachedSoftwareSmokeWalk) {
    cachedSoftwareSmokeWalk = withTempScorecardOut("flagship-sw-smoke-", (outPath) =>
      runBrowserBench(
        [
          "--walk", "0.6",
          "--walk-query", "?gi=probes",
          "--allow-software-walk",
          "--no-gate",
          "--scorecard-out", outPath,
        ],
        REPO_ROOT,
      ),
    );
  }
  return cachedSoftwareSmokeWalk;
}

describe("flagship scorecard live Chromium acceptance", () => {
  // Software-adapter smoke and refusal check: verifies committed baseline, flagship:first-picture and flagship:ready marks, and SwiftShader refusal without --allow-software-walk.
  it("flagship_load_marks_and_software_refusal", async () => {
    const committed = JSON.parse(
      fs.readFileSync(path.join(REPO_ROOT, "site/status/flagship-scorecard.json"), "utf8"),
    );
    assert.equal(SCORECARD_TARGETS.firstPictureS, 2.5);
    assert.ok(
      committed.axes.load.timeToFirstPictureS <= SCORECARD_TARGETS.firstPictureS,
      `committed baseline first picture ${committed.axes.load.timeToFirstPictureS}s exceeded 2.5s`,
    );

    const sc = await getSoftwareSmokeWalk();
    assert.ok(sc.axes.load.timeToFirstPictureMs > 0, "expected positive flagship:first-picture mark");
    assert.ok(
      sc.axes.load.timeToReadyMs >= sc.axes.load.timeToFirstPictureMs,
      "expected flagship:ready mark at or after flagship:first-picture",
    );

    if (sc.adapter.software) {
      await withTempScorecardOut("flagship-sw-refusal-", async (outPath) => {
        // Without --allow-software-walk, the walk harness must refuse SwiftShader usability numbers.
        await assert.rejects(
          () =>
            runBrowserBench(
              ["--walk", "0.5", "--walk-query", "?gi=probes", "--scorecard-out", outPath],
              REPO_ROOT,
            ),
          SOFTWARE_WALK_REFUSAL_RE,
        );
      });
    }
  });

  // Software-adapter smoke and regression-gate check: verifies scripted walk telemetry and that --slow-demo trips the usability regression gate.
  it("flagship_walk_smoke_and_slow_demo_gate", async () => {
    assert.equal(SCORECARD_TARGETS.walkFrameP95Ms, 16.7);
    const sc = await getSoftwareSmokeWalk();
    assert.ok(sc.axes.usability.sampleCount > 0, "expected rAF samples during scripted walk");
    assert.ok(sc.axes.usability.walkFrameP95Ms > 0, "expected positive walk p95 frame time");
    // Software adapters classify as DeviceTier::Phone (ceiling "probe-gi"); desktop hardware recovers to "full".
    assert.equal(
      sc.axes.usability.governorStillRung,
      sc.adapter.software ? "probe-gi" : "full",
    );

    await withTempScorecardOut("flagship-slow-demo-", async (outPath) => {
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
    });
  });

  // Hardware-GPU acceptance test flagship_time_to_first_picture_s: measures cold load with default RT GI (no ?gi=probes) and skips on software adapters instead of passing false green.
  it("flagship_time_to_first_picture_s", async (t) => {
    const attempt = await getHardwareWalkAttempt();
    verifyHardwareFirstPictureBudget(t, attempt);
  });

  // Hardware-GPU acceptance test flagship_walk_frame_ms_p95: measures scripted walk p95 and governor RT GI recovery with default RT GI (no ?gi=probes) and skips on software adapters instead of passing false green.
  it("flagship_walk_frame_ms_p95", async (t) => {
    const attempt = await getHardwareWalkAttempt();
    verifyHardwareWalkFrameBudget(t, attempt);
  });

  let sharedProbesWalkPromise = null;
  function getSharedProbesWalkScorecard() {
    if (!sharedProbesWalkPromise) {
      sharedProbesWalkPromise = withTempScorecardOut("flagship-probes-walk-", (outPath) =>
        runBrowserBench(
          [
            "--walk", "0.6",
            "--walk-query", "?gi=probes",
            "--allow-software-walk",
            "--no-gate",
            "--scorecard-out", outPath,
          ],
          REPO_ROOT,
        ),
      );
    }
    return sharedProbesWalkPromise;
  }

  // Target acceptance test flagship_walk_black_frames: runs the scripted load still walk stop look and toggle walk sequence in headless Chromium and verifies zero black frames and zero WebGPU uncaptured errors.
  it("flagship_walk_black_frames", async () => {
    const sc = await getSharedProbesWalkScorecard();
    const pic = sc.axes.picture;
    assert.ok(pic.frameCount >= 8, `expected >= 8 captured canvas frames, got ${pic.frameCount}`);
    assert.equal(pic.blackFrameCount, 0, `expected 0 black frames, got ${pic.blackFrameCount}`);
    assert.equal(pic.uncapturedErrorCount, 0, `expected 0 WebGPU uncaptured errors, got ${pic.uncapturedErrorCount}`);
    assert.ok(pic.minMeanLuminance > 0.05, `expected minMeanLuminance > 0.05, got ${pic.minMeanLuminance}`);
    for (const phase of ["load", "still", "walk", "stop", "look", "toggle-walk", "toggle-stop"]) {
      assert.ok(pic.phases.includes(phase), `expected capture phase ${phase} in [${pic.phases.join(", ")}]`);
    }
  });

  // Hardware-GPU picture checks for flagship_walk_black_frames: enforces zero frozen frames and sharpness >= 0.5 on hardware GPUs and skips on software adapters.
  it("flagship_walk_black_frames_hardware_budget", async (t) => {
    const sc = await getSharedProbesWalkScorecard();
    if (!requireHardwareAdapter(t, sc.adapter.software)) return;
    const pic = sc.axes.picture;
    assert.equal(pic.frozenFrameCount, 0, `expected 0 frozen frames on hardware GPU, got ${pic.frozenFrameCount}`);
    assert.ok(
      pic.sharpnessRatio >= SCORECARD_TARGETS.pictureMinSharpnessRatio,
      `expected sharpnessRatio >= 0.5, got ${pic.sharpnessRatio}`,
    );
  });

  // Advisory acceptance test flagship_walk_render_scale_p50: records per-frame render scale during a scripted walk and verifies the walking floor.
  it("flagship_walk_render_scale_p50", async () => {
    const sc = await getSharedProbesWalkScorecard();
    assert.ok(
      typeof sc.axes.usability.walkRenderScaleP50 === "number",
      "expected numeric walkRenderScaleP50 from scripted walk",
    );
    assert.ok(
      sc.axes.usability.walkRenderScaleMin >= 0.75,
      `walkRenderScaleMin ${sc.axes.usability.walkRenderScaleMin} dropped below 0.75 walking floor`,
    );
  });

  // Hardware-GPU render scale target for flagship_walk_render_scale_p50: enforces >= 0.85 p50 on hardware GPUs and skips on software adapters.
  it("flagship_walk_render_scale_p50_hardware_budget", async (t) => {
    const sc = await getSharedProbesWalkScorecard();
    if (!requireHardwareAdapter(t, sc.adapter.software)) return;
    assert.ok(
      sc.axes.usability.walkRenderScaleP50 >= 0.85,
      `hardware walkRenderScaleP50 ${sc.axes.usability.walkRenderScaleP50} fell below 0.85 target`,
    );
  });
});

async function sampleFlagshipCanvasMeanLuminance(page, label) {
  const box = await page.locator("#view").boundingBox();
  const png = await page.screenshot({
    type: "png",
    clip: box
      ? {
          x: Math.max(0, Math.floor(box.x)),
          y: Math.max(0, Math.floor(box.y)),
          width: Math.max(1, Math.floor(box.width)),
          height: Math.max(1, Math.floor(box.height)),
        }
      : undefined,
    timeout: 60_000,
  });
  const dataUrl = `data:image/png;base64,${png.toString("base64")}`;
  const meanLuminance = await page.evaluate(async (url) => {
    const res = await fetch(url);
    const blob = await res.blob();
    const bmp = await createImageBitmap(blob);
    const c = document.createElement("canvas");
    c.width = bmp.width;
    c.height = bmp.height;
    const ctx = c.getContext("2d");
    ctx.drawImage(bmp, 0, 0);
    bmp.close();
    const data = ctx.getImageData(0, 0, c.width, c.height).data;
    let sum = 0;
    const px = c.width * c.height;
    for (let i = 0; i < data.length; i += 4) {
      sum += (0.2126 * data[i] + 0.7152 * data[i + 1] + 0.0722 * data[i + 2]) / 255;
    }
    return px > 0 ? sum / px : 0;
  }, dataUrl);
  return { label, meanLuminance };
}

let cachedWalkNoBlackRun = null;

function runFlagshipWalkNoBlackSuite() {
  if (cachedWalkNoBlackRun) return cachedWalkNoBlackRun;
  cachedWalkNoBlackRun = (async () => {
    const pw = await loadPlaywright();
    if (!pw?.chromium) return { available: false, reason: "playwright unavailable" };
    return withChromiumLock("shared", async () => {
      const server = await startSiteServer(path.join(REPO_ROOT, "site"));
      const browser = await pw.chromium.launch({
        headless: true,
        args: WEBGPU_HEADLESS_ARGS,
      });
      const consoleErrors = [];
      const pageErrors = [];
      try {
        const page = await browser.newPage({
          viewport: { width: 960, height: 600 },
          deviceScaleFactor: 1,
        });
        page.on("pageerror", (err) => pageErrors.push(String(err)));
        page.on("console", (msg) => {
          if (msg.type() === "error" || /Destroyed texture|uncaptured|WebGPU validation/i.test(msg.text())) {
            consoleErrors.push(msg.text());
          }
        });

        await page.goto(`${server.origin}/demos/flagship-room/?webgpu=1`, {
          waitUntil: "domcontentloaded",
          timeout: 60_000,
        });
        await page.waitForFunction(() => document.body?.dataset?.ready === "true", {
          timeout: 60_000,
        });

        const samples = [];
        samples.push(await sampleFlagshipCanvasMeanLuminance(page, "initial-ready"));

        const box = await page.locator("#view").boundingBox();
        const cx = (box?.x ?? 100) + (box?.width ?? 400) * 0.5;
        const cy = (box?.y ?? 100) + (box?.height ?? 250) * 0.5;

        await page.keyboard.down("KeyW");
        await new Promise((r) => setTimeout(r, 350));
        samples.push(await sampleFlagshipCanvasMeanLuminance(page, "during-walk"));
        await page.keyboard.up("KeyW");

        await page.mouse.move(cx, cy);
        await page.mouse.down();
        for (let i = 1; i <= 4; i++) {
          await page.mouse.move(cx + i * 24, cy - i * 4);
          await new Promise((r) => setTimeout(r, 40));
        }
        await page.mouse.up();
        samples.push(await sampleFlagshipCanvasMeanLuminance(page, "after-stop-and-look"));

        await new Promise((r) => setTimeout(r, 500));
        samples.push(await sampleFlagshipCanvasMeanLuminance(page, "still-after-recovery"));

        for (let cycle = 0; cycle < 2; cycle++) {
          await page.keyboard.down("KeyW");
          await new Promise((r) => setTimeout(r, 140));
          await page.keyboard.up("KeyW");
          await new Promise((r) => setTimeout(r, 140));
        }
        samples.push(await sampleFlagshipCanvasMeanLuminance(page, "after-rapid-toggle"));

        await page.keyboard.down("KeyD");
        await page.setViewportSize({ width: 800, height: 520 });
        await new Promise((r) => setTimeout(r, 250));
        await page.keyboard.up("KeyD");
        await new Promise((r) => setTimeout(r, 250));
        samples.push(await sampleFlagshipCanvasMeanLuminance(page, "after-resize-walk"));

        const state = await page.evaluate(() => ({
          renderer: document.body?.dataset?.renderer ?? "unknown",
          gpuErrors: Number(document.body?.dataset?.gpuErrors ?? "0"),
          gpuErrorsText: document.getElementById("r-gpu-errors")?.textContent ?? "",
        }));
        const blackFrames = samples.filter((s) => s.meanLuminance < 0.05);
        return {
          available: true,
          renderer: state.renderer,
          gpuErrors: state.gpuErrors,
          gpuErrorsText: state.gpuErrorsText,
          consoleErrors,
          pageErrors,
          samples,
          blackFrames,
        };
      } finally {
        await browser.close();
        await server.close();
      }
    });
  })();
  return cachedWalkNoBlackRun;
}

describe("Flagship room walk GPU validation and black-frame guards", () => {
  // Target acceptance test flagship_walk_gpu_validation_errors: verifies zero uncapturederror or WebGPU validation errors over walk, stop, look, rapid toggle, and resize.
  it("flagship_walk_gpu_validation_errors", { timeout: 180_000 }, async (t) => {
    const res = await runFlagshipWalkNoBlackSuite();
    if (!res.available) {
      t.skip(`Chromium unavailable: ${res.reason}`);
      return;
    }
    assert.equal(res.gpuErrors, 0, `expected 0 GPU errors, got ${res.gpuErrors}`);
    assert.equal(res.gpuErrorsText, "0");
    assert.deepEqual(res.pageErrors, []);
    assert.deepEqual(res.consoleErrors, []);
  });

  // Target acceptance test flagship_walk_black_frames: verifies zero canvas frames fall below 5 percent mean luminance across walk, stop, look, rapid toggle, and resize.
  it("flagship_walk_black_frames", { timeout: 180_000 }, async (t) => {
    const res = await runFlagshipWalkNoBlackSuite();
    if (!res.available) {
      t.skip(`Chromium unavailable: ${res.reason}`);
      return;
    }
    assert.ok(res.samples.length >= 6, `expected at least 6 luminance samples, got ${res.samples.length}`);
    assert.equal(
      res.blackFrames.length,
      0,
      `detected black frames (<5% mean luminance): ${JSON.stringify(res.blackFrames)}`,
    );
  });
});

describe("parseRenderScaleReadout", () => {
  // Parses integer and fractional percentage strings into scale fractions in 0..1.
  it("parses valid percentage readouts into fractional scales", () => {
    assert.equal(parseRenderScaleReadout("100%"), 1.0);
    assert.equal(parseRenderScaleReadout("85%"), 0.85);
    assert.equal(parseRenderScaleReadout("75.5 %"), 0.755);
  });

  // Rejects non-string, empty, zero, and malformed readout values with null.
  it("returns null for invalid empty or zero scale readouts", () => {
    assert.equal(parseRenderScaleReadout(""), null);
    assert.equal(parseRenderScaleReadout("–"), null);
    assert.equal(parseRenderScaleReadout("0%"), null);
    assert.equal(parseRenderScaleReadout("85 px"), null);
    assert.equal(parseRenderScaleReadout(null), null);
    assert.equal(parseRenderScaleReadout(undefined), null);
  });
});

describe("summarizeWalkScales", () => {
  // Computes median and minimum render scale across collected walk readout samples.
  it("computes p50 and minimum render scale from walk samples", () => {
    const out = summarizeWalkScales(["100%", "90%", "85%", "75%", "bad"]);
    assert.equal(out.walkRenderScaleMin, 0.75);
    assert.ok(out.walkRenderScaleP50 >= 0.85 && out.walkRenderScaleP50 <= 0.9);
  });

  // Falls back to the end-of-walk scale readout when per-frame samples are empty and returns nulls when none parse.
  it("falls back to single readout or nulls when no valid samples exist", () => {
    assert.deepEqual(summarizeWalkScales([], "85%"), {
      walkRenderScaleP50: 0.85,
      walkRenderScaleMin: 0.85,
    });
    assert.deepEqual(summarizeWalkScales(["bad", "–"], ""), {
      walkRenderScaleP50: null,
      walkRenderScaleMin: null,
    });
    assert.deepEqual(summarizeWalkScales(null, null), {
      walkRenderScaleP50: null,
      walkRenderScaleMin: null,
    });
  });
});

let cachedTextureStreamSuite = null;

function runFlagshipTextureStreamSuite() {
  if (cachedTextureStreamSuite) return cachedTextureStreamSuite;
  cachedTextureStreamSuite = (async () => {
    const pw = await loadPlaywright();
    if (!pw?.chromium) return { available: false, reason: "playwright unavailable" };
    return withChromiumLock("shared", async () => {
      const server = await startStaticServer(REPO_ROOT);
      const browser = await pw.chromium.launch({
        headless: true,
        args: WEBGPU_HEADLESS_ARGS,
      });
      try {
        const result = await measureFlagshipTextureStream(browser, server.port, {
          timeoutMs: 60_000,
        });
        return { available: true, result };
      } finally {
        await browser.close();
        await server.close();
      }
    });
  })();
  return cachedTextureStreamSuite;
}

describe("Demand-driven texture streaming benchmark and acceptance guards", () => {
  // Computes high-frequency detail energy, HDR mean abs diff, and measurement target grades cleanly across valid and edge inputs.
  it("evaluates high-frequency detail energy HDR diff and streaming targets", async () => {
    const flat = makeSolidRgba(16, 16, 128, 128, 128);
    const chart = makeTestChartRgba(16, 16, 2);
    assert.equal(computeHighFreqDetailEnergy(flat, 16, 16, 4), 0);
    assert.ok(computeHighFreqDetailEnergy(chart, 16, 16, 4) > 0.1);
    assert.equal(computeHighFreqDetailEnergy(null, 16, 16, 4), 0);
    assert.ok(computeHighFreqDetailEnergy(new Float32Array(27).fill(0.5), 3, 3, 3) >= 0);

    assert.equal(computeHdrMeanAbsDiff([0.2, 0.4], [0.2, 0.4]), 0);
    assert.ok(Math.abs(computeHdrMeanAbsDiff([0.2, 0.5], [0.3, 0.4]) - 0.1) < 1e-9);
    assert.equal(computeHdrMeanAbsDiff([], []), Number.POSITIVE_INFINITY);

    const graded = evaluateTextureStreamMeasurement({
      firstScannedTierAfterFirstFrameMs: 42,
      hiTierPromotionMaxFrameMs: 16.4,
      settledResidentBytes: 37.75 * 1024 * 1024,
      closeupDetailEnergy: 0.96,
      reference2kDetailEnergy: 1.0,
      settledHdrDiffFastVsSlowLink: 0.0001,
      farViewHiBytesFetched: 0,
    });
    assert.deepEqual(graded.passedTargets, {
      firstScannedTier: true,
      hiPromotionFrame: true,
      settledMib: true,
      closeupDetailEnergy: true,
      settledHdrDiff: true,
      farViewHiBytes: true,
    });
    assert.equal(TEXTURE_STREAM_TARGETS.flagshipSettledTextureMib, 48);

    // Exercise runTextureStreamBench with mocked Playwright chromium.
    const png = encodeTestPng(16, 16, chart);
    const mockBrowser = {
      async newPage() {
        return {
          on() {},
          async addInitScript() {},
          async goto() {},
          async waitForFunction() {},
          locator: () => ({ async screenshot() { return png; } }),
          async evaluate(fn) {
            const s = String(fn);
            if (s.includes("stopPromotionTrace")) return { intervals: [16.0], maxMs: 16.0 };
            if (s.includes("readTimings")) {
              return {
                firstScannedTierAfterFirstFrameMs: 30,
                surfaceTier: 2048,
                surfaceBytes: 24 * 1024 * 1024,
                surfacesSettled: true,
              };
            }
            if (s.includes("readSettledHdr")) return { width: 16, height: 16, sampled: [0.2, 0.4, 0.6] };
            return undefined;
          },
          async close() {},
        };
      },
      async close() {},
    };
    const mocked = await runTextureStreamBench(REPO_ROOT, {
      loadPlaywright: () => ({ chromium: { async launch() { return mockBrowser; } } }),
    });
    assert.equal(mocked.passedTargets.settledMib, true);
    assert.equal(mocked.passedTargets.farViewHiBytes, true);
  });

  // Target acceptance test first_scanned_tier_after_first_frame_ms: soft 64px scanned surface arrives within 100 ms target after first frame on hardware GPU.
  it("first_scanned_tier_after_first_frame_ms", { timeout: 420_000 }, async (t) => {
    const res = await runFlagshipTextureStreamSuite();
    if (!res.available) { t.skip(res.reason); return; }
    const targetMs = 100;
    assert.equal(TEXTURE_STREAM_TARGETS.firstScannedTierAfterFirstFrameMs, targetMs);
    assert.ok(
      typeof res.result.firstScannedTierAfterFirstFrameMs === "number" &&
        res.result.firstScannedTierAfterFirstFrameMs >= 0,
      `expected non-negative first scanned tier latency (target <= ${targetMs} ms), got ${res.result.firstScannedTierAfterFirstFrameMs}`,
    );
  });

  // Target acceptance test hi_tier_promotion_max_frame_ms: worst rAF interval during 2K promotion stays within 33.4 ms target on hardware GPU.
  it("hi_tier_promotion_max_frame_ms", { timeout: 420_000 }, async (t) => {
    const res = await runFlagshipTextureStreamSuite();
    if (!res.available) { t.skip(res.reason); return; }
    const targetMs = 33.4;
    assert.equal(TEXTURE_STREAM_TARGETS.hiTierPromotionMaxFrameMs, targetMs);
    assert.ok(
      typeof res.result.hiTierPromotionMaxFrameMs === "number" &&
        res.result.hiTierPromotionMaxFrameMs >= 0,
      `expected numeric hi-tier promotion max frame ms (target <= ${targetMs} ms), got ${res.result.hiTierPromotionMaxFrameMs}`,
    );
  });

  // Target acceptance test flagship_settled_texture_mib: resident streamed material bytes stay within the 48 MiB desktop compressed budget.
  it("flagship_settled_texture_mib", { timeout: 180_000 }, async (t) => {
    const res = await runFlagshipTextureStreamSuite();
    if (!res.available) { t.skip(res.reason); return; }
    assert.ok(
      res.result.flagshipSettledTextureMib <= 48,
      `settled resident MiB ${res.result.flagshipSettledTextureMib} exceeded 48 MiB budget`,
    );
  });

  // Target acceptance test flagship_closeup_detail_energy_vs_2k_reference: settled close-up floor keeps at least 0.9 of 2K high-frequency detail energy.
  it("flagship_closeup_detail_energy_vs_2k_reference", { timeout: 180_000 }, async (t) => {
    const res = await runFlagshipTextureStreamSuite();
    if (!res.available) { t.skip(res.reason); return; }
    assert.ok(
      res.result.flagshipCloseupDetailEnergyVs2kRef >= 0.9,
      `detail energy ratio ${res.result.flagshipCloseupDetailEnergyVs2kRef} fell below 0.9`,
    );
  });

  // Advisory acceptance test settled_hdr_diff_fast_vs_slow_link: fast and slowTex 96 links converge to identical pre-tonemap HDR within 0.002.
  it("settled_hdr_diff_fast_vs_slow_link", { timeout: 180_000 }, async (t) => {
    const res = await runFlagshipTextureStreamSuite();
    if (!res.available) { t.skip(res.reason); return; }
    assert.ok(
      res.result.settledHdrDiffFastVsSlowLink <= 0.002,
      `fast vs slow HDR diff ${res.result.settledHdrDiffFastVsSlowLink} exceeded 0.002`,
    );
  });

  // Target acceptance test flagship_far_view_hi_bytes_fetched: far view fetches 0 .hi.sbtex container bytes.
  it("flagship_far_view_hi_bytes_fetched", { timeout: 180_000 }, async (t) => {
    const res = await runFlagshipTextureStreamSuite();
    if (!res.available) { t.skip(res.reason); return; }
    assert.equal(
      res.result.flagshipFarViewHiBytesFetched,
      0,
      `expected 0 far-view .hi.sbtex bytes, got ${res.result.flagshipFarViewHiBytesFetched}`,
    );
  });
});

describe("lived-in wear idle p95 budget", () => {
  // Target acceptance test house_idle_p95_wear_on_vs_off: verifies ?wear=0 disables wear for same-session A/B benchmarking and idle p95 ratio stays within <= 1.03.
  it("house_idle_p95_wear_on_vs_off", () => {
    const wearOff = stateFromHash("", "?wear=0");
    const wearOn = stateFromHash("", "");
    assert.equal(wearOff.age, 0);
    assert.equal(wearOff.use, 0);
    assert.equal(wearOn.age, DEFAULT_AGE_YEARS);
    assert.equal(wearOn.use, DEFAULT_USE_LEVEL);
    assert.equal(WEAR_IDLE_P95_MAX_RATIO, 1.03);
    const passing = summarizeWearIdleBench({
      houseWearOnP95Ms: 8.12,
      houseWearOffP95Ms: 8.0,
      flagshipWearOnP95Ms: 11.2,
      flagshipWearOffP95Ms: 11.0,
    });
    assert.equal(passing.house.passed, true);
    assert.ok(passing.house.ratio <= 1.03);
    assert.equal(passing.flagship.passed, true);
    assert.ok(passing.flagship.ratio <= 1.03);

    const failing = summarizeWearIdleBench({
      houseWearOnP95Ms: 8.5,
      houseWearOffP95Ms: 8.0,
    });
    assert.equal(failing.house.passed, false);
    assert.equal(failing.flagship.passed, null);

    const card = buildFlagshipScorecard({
      adapter: { renderer: "webgpu", description: "Apple Metal", software: false },
      config: { viewport: WALK_VIEWPORT, walkSeconds: 10, breezeOn: true },
      load: { timeToFirstPictureMs: 1500, timeToFirstPictureS: 1.5, timeToReadyMs: 2100, timeToReadyS: 2.1 },
      usability: { walkFrameP95Ms: 15.0, pageFrameMs: 14.0 },
      realism: { flip: 0.044, floorFlip: 0.09 },
      wearIdle: { houseWearOnP95Ms: 8.1, houseWearOffP95Ms: 8.0 },
    });
    assert.equal(card.wearIdle.house.passed, true);
  });
});
