// Flagship walk-mode orchestration: loads realism inputs, drives the Playwright
// GPU walk harness under the Chromium lock, builds and writes the scorecard JSON,
// and enforces cross-build regression gating.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execSync } from "node:child_process";

import { withChromiumLock } from "./chromium-lock.js";
import {
  buildFlagshipScorecard,
  extractFlagshipRealism,
  parseFlagshipRealismFloor,
} from "./scorecard.js";
import { startStaticServer } from "./server.js";
import { summarizeSamples } from "./stats.js";
import { launchRealGpuBrowser, measureFlagshipWalk, WALK_VIEWPORT } from "./walk.js";

/** Summarizes WebGPU frame-timestamp A/B samples (`air on` minus `air off`) for Flagship Noon and Landscape Morning. */
export function summarizeAirAb({
  flagshipOnMs = [],
  flagshipOffMs = [],
  landscapeOnMs = [],
  landscapeOffMs = [],
} = {}) {
  const pair = (onSamples, offSamples) => {
    const on = summarizeSamples(onSamples);
    const off = summarizeSamples(offSamples);
    const deltaMs = on.count > 0 && off.count > 0 ? Math.max(0, on.p50 - off.p50) : null;
    return {
      onMedianMs: on.count > 0 ? on.p50 : null,
      offMedianMs: off.count > 0 ? off.p50 : null,
      deltaMs,
      samplesOn: on.count,
      samplesOff: off.count,
    };
  };
  const flagshipNoon = pair(flagshipOnMs, flagshipOffMs);
  const landscapeMorning = pair(landscapeOnMs, landscapeOffMs);
  return {
    air_gpu_ms_flagship_noon: flagshipNoon.deltaMs,
    air_gpu_ms_landscape_morning: landscapeMorning.deltaMs,
    flagshipNoon,
    landscapeMorning,
  };
}

async function sampleDemoGpuTimestamps(browser, url, { timeoutMs = 60_000, frames = 24 } = {}) {
  const page = await browser.newPage({
    viewport: { width: WALK_VIEWPORT.width, height: WALK_VIEWPORT.height },
    deviceScaleFactor: WALK_VIEWPORT.dpr,
  });
  try {
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
    await page.waitForFunction(() => document.body?.dataset?.ready === "true", { timeout: timeoutMs });
    const breeze = page.locator("#breeze-toggle");
    if ((await breeze.count()) > 0 && (await breeze.getAttribute("aria-pressed")) !== "true") {
      await breeze.click();
    }
    const samples = await page.evaluate(async (targetFrames) => {
      const out = [];
      const canvas = document.getElementById("view");
      for (let i = 0; i < targetFrames; i++) {
        if (canvas && !document.getElementById("breeze-toggle")) {
          window.dispatchEvent(new KeyboardEvent("keydown", { code: i % 2 === 0 ? "KeyW" : "KeyS" }));
        }
        await new Promise((r) => requestAnimationFrame(r));
        const ms = window.__simbiguityLastExecutor?.lastGpuMs?.();
        if (typeof ms === "number" && Number.isFinite(ms) && ms > 0) {
          out.push(ms);
        }
      }
      if (!document.getElementById("breeze-toggle")) {
        window.dispatchEvent(new KeyboardEvent("keyup", { code: "KeyW" }));
        window.dispatchEvent(new KeyboardEvent("keyup", { code: "KeyS" }));
      }
      return out;
    }, frames);
    return samples;
  } finally {
    await page.close();
  }
}

/** Measures WebGPU air on/off GPU timestamp deltas for Flagship Noon and Landscape Morning. */
export async function measureAirAb(browser, port, opts = {}) {
  const timeoutMs = Math.max(opts.timeoutMs ?? 60_000, 60_000);
  const base = `http://127.0.0.1:${port}/site/demos`;
  const flagshipOnMs = await sampleDemoGpuTimestamps(
    browser,
    `${base}/flagship-room/index.html#preset=noon&air=1`,
    { timeoutMs },
  );
  const flagshipOffMs = await sampleDemoGpuTimestamps(
    browser,
    `${base}/flagship-room/index.html#preset=noon&air=0`,
    { timeoutMs },
  );
  const landscapeOnMs = await sampleDemoGpuTimestamps(
    browser,
    `${base}/landscape/index.html#hour=7.0&air=1`,
    { timeoutMs },
  );
  const landscapeOffMs = await sampleDemoGpuTimestamps(
    browser,
    `${base}/landscape/index.html#hour=7.0&air=0`,
    { timeoutMs },
  );
  return summarizeAirAb({ flagshipOnMs, flagshipOffMs, landscapeOnMs, landscapeOffMs });
}

/** Reads `git rev-parse HEAD` in `rootDir`, or `null` when unavailable. */
export function readHeadCommit(rootDir) {
  try {
    return execSync("git rev-parse HEAD", { cwd: rootDir, encoding: "utf8" }).trim();
  } catch {
    return null;
  }
}

/** Reads and parses a JSON file when present, returning `null` if missing or malformed. */
export function readJsonIfExists(filePath) {
  if (!filePath || !fs.existsSync(filePath)) return null;
  try {
    return JSON.parse(fs.readFileSync(filePath, "utf8"));
  } catch {
    return null;
  }
}

/** Resolves the flagship realism axis by joining `report.json` with `site/realism-floor.txt`. */
export function resolveWalkRealism({ report, floorText, existingScorecard }) {
  const floorFlip = typeof floorText === "string" ? parseFlagshipRealismFloor(floorText) : null;
  const realismFromReport = extractFlagshipRealism(report);
  if (realismFromReport) {
    return { ...realismFromReport, floorFlip: realismFromReport.floorFlip ?? floorFlip };
  }
  return {
    flip: existingScorecard?.axes?.realism?.flip ?? null,
    floorFlip,
    stillConverged: true,
    source: "realism-floor",
  };
}

/** Runs the Flagship Period Room `--walk` benchmark and writes `flagship-scorecard.json`. */
export async function runFlagshipWalkBench(
  opts,
  rootDir = process.cwd(),
  { loadPlaywright, measureWalk = null } = {},
) {
  const scorecardOutPath = path.resolve(rootDir, opts.scorecardOut);
  const reportPath = path.resolve(rootDir, opts.report);
  const floorPath = path.resolve(rootDir, opts.realismFloor);
  const existing = readJsonIfExists(scorecardOutPath);
  const baseline = opts.baseline ? readJsonIfExists(path.resolve(rootDir, opts.baseline)) : null;
  const report = readJsonIfExists(reportPath);
  const floorText = fs.existsSync(floorPath) ? fs.readFileSync(floorPath, "utf8") : null;
  const realism = resolveWalkRealism({ report, floorText, existingScorecard: existing });

  const measured = measureWalk
    ? await measureWalk(opts, rootDir)
    : await withChromiumLock("exclusive", async () => {
        const { chromium } = loadPlaywright();
        const { port, close } = await startStaticServer(rootDir);
        const browser = await launchRealGpuBrowser(chromium, { headed: opts.headed });
        const env = {
          browser: `Chrome ${browser.version()}`,
          machine: `${os.type()} ${os.arch()}`,
        };
        try {
          const walk = await measureFlagshipWalk(browser, port, opts, env);
          if (opts.airAb !== false) {
            walk.airAb = await measureAirAb(browser, port, opts);
          }
          return walk;
        } finally {
          await browser.close();
          await close();
        }
      });

  const slowMs = opts.slowDemo === "flagship-room" ? opts.slowMs : 0;
  const scorecard = buildFlagshipScorecard({
    commit: readHeadCommit(rootDir),
    adapter: measured.adapter,
    config: measured.config,
    load: measured.load,
    usability: measured.usability,
    realism,
    picture: measured.picture ?? null,
    baseline,
    previousHistory: existing?.history ?? [],
    historyLimit: opts.historyLimit,
    slowMs,
  });

  if (measured.gpuDriven) {
    scorecard.gpuDriven = measured.gpuDriven;
  }
  if (measured.airAb) {
    scorecard.airAb = measured.airAb;
  }

  fs.mkdirSync(path.dirname(scorecardOutPath), { recursive: true });
  fs.writeFileSync(scorecardOutPath, `${JSON.stringify(scorecard, null, 2)}\n`);

  if (scorecard.verdict === "regression" && !opts.noGate) {
    throw new Error(scorecard.regressions.join("\n"));
  }
  return scorecard;
}
