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
import { launchRealGpuBrowser, measureFlagshipWalk } from "./walk.js";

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
          return await measureFlagshipWalk(browser, port, opts, env);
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

  fs.mkdirSync(path.dirname(scorecardOutPath), { recursive: true });
  fs.writeFileSync(scorecardOutPath, `${JSON.stringify(scorecard, null, 2)}\n`);

  if (scorecard.verdict === "regression" && !opts.noGate) {
    throw new Error(scorecard.regressions.join("\n"));
  }
  return scorecard;
}
