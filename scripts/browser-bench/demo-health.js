#!/usr/bin/env node
// Real-GPU per-demo health sweep runner.
//
// For every demo in `site/demos/manifest.json`, checks:
//   1. Loads and signals ready (`document.body.dataset.ready === "true"`).
//   2. Picture is neither blank (near-zero luminance variance) nor black (<5% luminance),
//      plus frozen/speckle/WebGPU uncapturederror checks from `picture-metrics.js`.
//   3. No readout displays `[object Object]`, `NaN`, or `undefined`.
//   4. Frame cost (rAF intervals + demo readouts) during the demo's declared
//      `[interaction]` (`orbit`, `walk`, `slider:<id>`, or `click:<selector>`) for 3 s.
//
// Refuses SwiftShader software adapters by default; writes `site/status/demo-health.json`.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createRequire } from "node:module";

import { withChromiumLock } from "./chromium-lock.js";
import {
  DEMO_HEALTH_THRESHOLDS,
  buildDemoHealthReport,
  parseDemoReadoutMs,
  parseInteractionSpec,
} from "./demo-health-metrics.js";
import {
  buildHealthProbeInitScript,
  capturePrimaryVisualPng,
  collectDomReadouts,
  detectGpuAdapter,
  driveDemoInteraction,
} from "./demo-health-probe.js";
import {
  buildSkippedDemoEntry,
  isWebGpuOnlyDemo,
  saveGalleryCapture,
} from "./demo-health-gallery.js";
import {
  computeLuminancePlane,
  decodePngRgba,
  evaluatePictureCaptures,
} from "./picture-metrics.js";
import { startStaticServer } from "./server.js";
import { summarizeSamples } from "./stats.js";
import { WALK_VIEWPORT, launchRealGpuBrowser } from "./walk.js";
import { readHeadCommit } from "./walk-runner.js";

export {
  DEMO_HEALTH_THRESHOLDS,
  buildDemoHealthReport,
  isWebGpuOnlyDemo,
  parseDemoReadoutMs,
  parseInteractionSpec,
};

const BROKEN_READOUT_PATTERNS = Object.freeze([
  { token: "[object Object]", test: (s) => s.includes("[object Object]") },
  { token: "NaN", test: (s) => /\bNaN\b/.test(s) },
  { token: "undefined", test: (s) => /\bundefined\b/.test(s) },
]);

function roundMetric(n, decimals = 4) {
  if (typeof n !== "number" || !Number.isFinite(n)) return null;
  const f = 10 ** decimals;
  return Math.round(n * f) / f;
}

/** Computes population variance of Rec.709 luminance `[0, 1]` over an RGBA frame. */
export function computeLuminanceVariance(rgba, width, height) {
  const count = Math.max(0, Math.floor(width) * Math.floor(height));
  if (!rgba || rgba.length < count * 4 || count === 0) return 0;
  const lum = computeLuminancePlane(rgba, width, height);
  let sum = 0;
  for (let i = 0; i < lum.length; i++) sum += lum[i];
  const mean = sum / lum.length;
  let varSum = 0;
  for (let i = 0; i < lum.length; i++) {
    const d = lum[i] - mean;
    varSum += d * d;
  }
  return varSum / lum.length;
}

/**
 * Returns `true` when an RGBA frame is blank (degenerate or flat luminance
 * variance below `minVariance`). Catches solid white, solid gray, solid black,
 * or unpainted canvases.
 */
export function isBlankFrame(
  rgba,
  width,
  height,
  minVariance = DEMO_HEALTH_THRESHOLDS.blankMinLuminanceVariance,
) {
  if (!rgba || width <= 0 || height <= 0) return true;
  return computeLuminanceVariance(rgba, width, height) < minVariance;
}

function normalizeFrameInput(item) {
  if (!item) return null;
  let { width, height, rgba } = item;
  if (!rgba && item.png) {
    ({ width, height, rgba } = decodePngRgba(item.png));
  }
  if (!rgba || !width || !height) return null;
  return {
    phase: item.phase || "capture",
    cameraMoved: Boolean(item.cameraMoved),
    width,
    height,
    rgba,
  };
}

/**
 * Evaluates captured demo frames with `picture-metrics.js` (black, frozen,
 * speckle, WebGPU uncaptured errors) plus the flat-canvas blank variance check.
 */
export function evaluateDemoPicture(
  rawFrames,
  {
    uncapturedErrorCount = 0,
    uncapturedErrorMessages = [],
    thresholds = DEMO_HEALTH_THRESHOLDS,
  } = {},
) {
  const frames = (Array.isArray(rawFrames) ? rawFrames : [])
    .map(normalizeFrameInput)
    .filter(Boolean);
  const base = evaluatePictureCaptures(frames, {
    uncapturedErrorCount,
    uncapturedErrorMessages,
    thresholds,
  });
  const minVarThreshold =
    thresholds.blankMinLuminanceVariance ?? DEMO_HEALTH_THRESHOLDS.blankMinLuminanceVariance;

  let blankFrameCount = 0;
  let minLuminanceVariance = frames.length > 0 ? Number.POSITIVE_INFINITY : null;
  for (const frame of frames) {
    const variance = computeLuminanceVariance(frame.rgba, frame.width, frame.height);
    if (variance < minLuminanceVariance) minLuminanceVariance = variance;
    if (variance < minVarThreshold) blankFrameCount += 1;
  }

  const ok =
    frames.length > 0 &&
    blankFrameCount === 0 &&
    base.blackFrameCount === 0 &&
    base.uncapturedErrorCount === 0;

  return {
    frameCount: base.frameCount,
    blankFrameCount,
    blackFrameCount: base.blackFrameCount,
    frozenFrameCount: base.frozenFrameCount,
    minMeanLuminance: roundMetric(base.minMeanLuminance, 4),
    minLuminanceVariance: roundMetric(minLuminanceVariance, 6),
    maxSpeckleFraction: roundMetric(base.maxSpeckleFraction, 5),
    uncapturedErrorCount: base.uncapturedErrorCount,
    uncapturedErrorMessages: base.uncapturedErrorMessages,
    ok,
  };
}

/**
 * Scans readout entries (`{ selector, text }` or raw strings) for broken values:
 * `[object Object]`, `NaN`, or `undefined`.
 */
export function findBrokenReadouts(entries) {
  if (!Array.isArray(entries)) return [];
  const findings = [];
  const seen = new Set();
  for (const raw of entries) {
    const selector =
      typeof raw === "string" ? "readout" : String(raw?.selector || "readout");
    const text = typeof raw === "string" ? raw : String(raw?.text ?? "");
    const compact = text.replace(/\s+/g, " ").trim();
    if (!compact) continue;
    for (const pat of BROKEN_READOUT_PATTERNS) {
      if (pat.test(compact)) {
        const key = `${selector}::${pat.token}`;
        if (!seen.has(key)) {
          seen.add(key);
          findings.push({
            selector,
            token: pat.token,
            snippet: compact.slice(0, 120),
          });
        }
      }
    }
  }
  return findings;
}

async function measureSingleDemo(browser, port, demo, opts) {
  const page = await browser.newPage({
    viewport: { width: WALK_VIEWPORT.width, height: WALK_VIEWPORT.height },
    deviceScaleFactor: WALK_VIEWPORT.dpr,
  });
  await page.addInitScript(buildHealthProbeInitScript());
  const url = `http://127.0.0.1:${port}/site/demos/${demo.slug}/index.html`;
  const interaction = demo.interaction || "orbit";

  try {
    const t0 = Date.now();
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: opts.timeoutMs });
    let ready = true;
    try {
      await page.waitForFunction(() => document.body?.dataset?.ready === "true", {
        timeout: opts.timeoutMs,
      });
    } catch {
      ready = false;
    }
    const loadMs = Date.now() - t0;

    const capturedFrames = [];
    const pngBefore = await capturePrimaryVisualPng(page);
    if (pngBefore) capturedFrames.push({ phase: "load", cameraMoved: false, png: pngBefore });

    await page.evaluate(() => window.__demoHealthProbe?.start?.());
    await driveDemoInteraction(page, interaction, Math.round(opts.interactionSeconds * 1000));
    const pngAfter = await capturePrimaryVisualPng(page);
    if (pngAfter) capturedFrames.push({ phase: "interact", cameraMoved: true, png: pngAfter });
    await saveGalleryCapture(page, demo.slug, opts.screenshotDir, pngAfter || pngBefore);

    const probe = await page.evaluate(
      () => window.__demoHealthProbe?.stop?.() ?? { intervals: [], uncapturedErrorCount: 0, uncapturedErrorMessages: [] },
    );
    const dom = await collectDomReadouts(page);
    const intervalStats = summarizeSamples(probe.intervals);
    const picture = evaluateDemoPicture(capturedFrames, {
      uncapturedErrorCount: probe.uncapturedErrorCount,
      uncapturedErrorMessages: probe.uncapturedErrorMessages,
    });
    const brokenReadouts = findBrokenReadouts(dom.entries);
    const pageFrameMs = parseDemoReadoutMs(dom.frameText) ?? dom.pacer?.p50 ?? null;
    const pageStepMs = parseDemoReadoutMs(dom.stepText) ?? dom.pacer?.stepP50 ?? null;

    return {
      slug: demo.slug,
      title: demo.title || demo.slug,
      interaction,
      ready,
      loadMs,
      interactionP50Ms: intervalStats.count > 0 ? intervalStats.p50 : null,
      interactionP95Ms: intervalStats.count > 0 ? intervalStats.p95 : null,
      interactionP99Ms: intervalStats.count > 0 ? intervalStats.p99 : null,
      interactionMaxMs: intervalStats.count > 0 ? intervalStats.max : null,
      sampleCount: intervalStats.count,
      pageFrameMs,
      pageStepMs,
      picture,
      brokenReadouts,
      error: null,
    };
  } catch (err) {
    const msg = String(err?.message || err);
    if (opts.gpuMode === "webgl-only" && /webgpu.*unavailable|no.*webgpu.*adapter/i.test(msg)) {
      return buildSkippedDemoEntry(demo, "skipped: no adapter", evaluateDemoPicture([]));
    }
    return {
      slug: demo.slug,
      title: demo.title || demo.slug,
      interaction,
      ready: false,
      loadMs: null,
      interactionP50Ms: null,
      interactionP95Ms: null,
      interactionP99Ms: null,
      interactionMaxMs: null,
      sampleCount: 0,
      pageFrameMs: null,
      pageStepMs: null,
      picture: evaluateDemoPicture([]),
      brokenReadouts: [],
      error: msg,
    };
  } finally {
    await page.close();
  }
}

function loadPlaywright() {
  const require = createRequire(import.meta.url);
  for (const id of ["playwright", "/usr/lib/node_modules/playwright"]) {
    try {
      return require(id);
    } catch {}
  }
  throw new Error("playwright package not found");
}

/** Parses CLI flags for `scripts/browser-bench/demo-health.js`. */
export function parseDemoHealthArgs(argv) {
  const opts = {
    manifest: "site/demos/manifest.json",
    out: "site/status/demo-health.json",
    screenshotDir: null,
    gpuMode: "hardware",
    maxDurationMs: null,
    demos: [],
    interactionSeconds: DEMO_HEALTH_THRESHOLDS.interactionSeconds,
    timeoutMs: 15_000,
    headed: false,
    allowSoftware: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    switch (arg) {
      case "--manifest":
        opts.manifest = argv[++i];
        break;
      case "--out":
        opts.out = argv[++i];
        break;
      case "--screenshot-dir":
        opts.screenshotDir = argv[++i];
        break;
      case "--gpu-mode":
        opts.gpuMode = argv[++i];
        break;
      case "--demo":
        opts.demos.push(argv[++i]);
        break;
      case "--interaction-seconds":
        opts.interactionSeconds = Number(argv[++i]);
        break;
      case "--timeout-ms":
        opts.timeoutMs = Number(argv[++i]);
        break;
      case "--headed":
        opts.headed = true;
        break;
      case "--allow-software":
        opts.allowSoftware = true;
        break;
      default:
        throw new Error(`unknown argument "${arg}"`);
    }
  }
  return opts;
}

/** Runs the full real-GPU per-demo health sweep and writes `site/status/demo-health.json`. */
export async function runDemoHealthSweep(
  opts,
  rootDir = process.cwd(),
  { loadPlaywrightFn = loadPlaywright } = {},
) {
  const manifestPath = path.resolve(rootDir, opts.manifest || "site/demos/manifest.json");
  const outPath = path.resolve(rootDir, opts.out || "site/status/demo-health.json");
  const screenshotDir = opts.screenshotDir ? path.resolve(rootDir, opts.screenshotDir) : null;
  const gpuMode = opts.gpuMode || (opts.allowSoftware ? "software" : "hardware");
  const allowSoftware = Boolean(opts.allowSoftware || gpuMode === "software");
  const maxDurationMs =
    typeof opts.maxDurationMs === "number" && Number.isFinite(opts.maxDurationMs) && opts.maxDurationMs > 0
      ? opts.maxDurationMs
      : screenshotDir
        ? 20 * 60 * 1000
        : null;
  const allDemos = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
  const demos =
    Array.isArray(opts.demos) && opts.demos.length > 0
      ? allDemos.filter((d) => opts.demos.includes(d.slug))
      : allDemos;

  const { adapter, results } = await withChromiumLock("exclusive", async () => {
    const { chromium } = loadPlaywrightFn();
    const { port, close } = await startStaticServer(rootDir);
    const browser = await launchRealGpuBrowser(chromium, { headed: opts.headed });
    const env = {
      browser: `Chrome ${browser.version()}`,
      machine: `${os.type()} ${os.arch()}`,
    };
    try {
      const detected = await detectGpuAdapter(browser, port, env);
      if (detected.software && !allowSoftware) {
        throw new Error(
          `Refusing to run demo-health sweep on software adapter (${detected.description}); a real hardware GPU (Chrome + WebGPU) is required.`,
        );
      }
      const sweepStart = Date.now();
      const measured = [];
      for (const demo of demos) {
        if (gpuMode === "webgl-only" && isWebGpuOnlyDemo(demo, rootDir)) {
          measured.push(buildSkippedDemoEntry(demo, "skipped: no adapter", evaluateDemoPicture([])));
          continue;
        }
        if (maxDurationMs !== null && Date.now() - sweepStart >= maxDurationMs) {
          measured.push(
            buildSkippedDemoEntry(demo, "skipped: 20 min sweep time budget reached", evaluateDemoPicture([])),
          );
          continue;
        }
        measured.push(
          await measureSingleDemo(browser, port, demo, {
            ...opts,
            screenshotDir,
            gpuMode,
          }),
        );
      }
      return { adapter: detected, results: measured };
    } finally {
      await browser.close();
      await close();
    }
  });

  const report = buildDemoHealthReport({
    commit: readHeadCommit(rootDir),
    adapter,
    gpuMode,
    config: {
      viewport: { ...WALK_VIEWPORT },
      interactionSeconds: opts.interactionSeconds,
      interactionP95AdvisoryMs: DEMO_HEALTH_THRESHOLDS.interactionP95AdvisoryMs,
    },
    demos: results,
  });

  fs.mkdirSync(path.dirname(outPath), { recursive: true });
  fs.writeFileSync(outPath, `${JSON.stringify(report, null, 2)}\n`);
  return report;
}

const isEntrypoint =
  process.argv[1] &&
  path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname);
if (isEntrypoint) {
  runDemoHealthSweep(parseDemoHealthArgs(process.argv.slice(2))).catch((err) => {
    console.error(err?.message ?? err);
    process.exit(1);
  });
}
