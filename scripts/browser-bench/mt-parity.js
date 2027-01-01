// mt-parity.js — Headless Chromium bit-identity parity and speedup bench for
// multithreaded WASM (`--mt-parity fluids --isolate`).
//
// Loads the demo twice at `?res=64` (once with `?mt=0`, once with threads
// enabled), runs 200 fixed steps in each load, asserts that the 64-bit state
// fingerprints match bit for bit, and records the median step durations and
// speedup ratio.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { withChromiumLock } from "./chromium-lock.js";
import { startStaticServer } from "./server.js";
import { summarizeSamples } from "./stats.js";

/** Builds the demo URL and window bench global name for an MT parity leg. */
export function legConfigFor(slug, port, res, mtDisabled) {
  const mtParam = mtDisabled ? "&mt=0" : "";
  if (slug === "sea") {
    return {
      url: `http://127.0.0.1:${port}/site/demos/sea/index.html?sim=cpu${mtParam}#sim=cpu`,
      benchGlobal: "__seaBench",
    };
  }
  return {
    url: `http://127.0.0.1:${port}/site/demos/${slug}/index.html?sim=cpu&res=${res}${mtParam}#view=candle&res=${res}`,
    benchGlobal: "__fluidsBench",
  };
}

/** Evaluates a single parity leg (single-threaded `?mt=0` or multithreaded). */
async function measureLeg(browser, port, slug, { mtDisabled, res, steps, timeoutMs }) {
  const page = await browser.newPage({ viewport: { width: 960, height: 600 } });
  const errors = [];
  page.on("pageerror", (err) => errors.push(err?.message ?? String(err)));
  const { url, benchGlobal } = legConfigFor(slug, port, res, mtDisabled);

  try {
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: timeoutMs });
    await page.waitForFunction(
      (name) => Boolean(window[name]) && document.body?.dataset?.ready === "true",
      benchGlobal,
      { timeout: timeoutMs },
    );

    const data = await page.evaluate(
      async ({ demoSlug, nx, count }) => {
        if (demoSlug === "sea") {
          const resObj = await window.__seaBench.runFixedSteps({ steps: count });
          const readout = document.getElementById("r-sim-path")?.textContent ?? "";
          return { ...resObj, readout };
        }
        const resObj = await window.__fluidsBench.runFixedSteps({
          view: "candle",
          nx,
          steps: count,
          preconditioner: "multigrid",
        });
        const readout = document.getElementById("r-stepMs")?.textContent ?? "";
        return { ...resObj, readout };
      },
      { demoSlug: slug, nx: res, count: steps },
    );

    if (errors.length > 0) {
      throw new Error(`page errors during ${mtDisabled ? "single-thread" : "mt"} leg: ${errors.join("; ")}`);
    }
    const summary = summarizeSamples(data.stepSamplesMs);
    return {
      mtDisabled,
      threads: data.threads,
      crossOriginIsolated: data.crossOriginIsolated,
      fingerprintHex: data.fingerprintHex,
      steps,
      medianStepMs: summary.p50,
      p95StepMs: summary.p95,
      readout: data.readout,
    };
  } finally {
    await page.close();
  }
}

/**
 * Pure verdict check for an MT parity measurement: requires identical 64-bit
 * state hashes and positive timings.
 */
export function evaluateMtParityResult({ single, mt, isolate }) {
  const hashMatches = Boolean(single?.fingerprintHex) && single.fingerprintHex === mt?.fingerprintHex;
  const speedup = single?.medianStepMs > 0 && mt?.medianStepMs > 0
    ? single.medianStepMs / mt.medianStepMs
    : 0;
  const failures = [];
  if (!hashMatches) {
    failures.push(
      `state hash mismatch after ${single?.steps ?? 0} steps: single=${single?.fingerprintHex} vs mt=${mt?.fingerprintHex}`,
    );
  }
  if (isolate && !mt?.crossOriginIsolated) {
    failures.push("expected crossOriginIsolated === true under --isolate");
  }
  return {
    ok: failures.length === 0,
    hashMatches,
    differingHashes: hashMatches ? 0 : 1,
    speedup,
    failures,
  };
}

/** Runs `--mt-parity <slug>` in headless Chromium and returns the structured report. */
export async function runMtParityBench(opts, rootDir, { loadPlaywright }) {
  const slug = opts.mtParity;
  if (slug !== "fluids" && slug !== "sea") {
    throw new Error(`--mt-parity currently supports "fluids" or "sea", got "${slug}"`);
  }
  const steps = opts.mtSteps ?? (slug === "sea" ? 30 : 200);
  const res = opts.mtRes ?? 64;
  const isolate = Boolean(opts.isolate);
  const timeoutMs = Math.max(opts.timeoutMs ?? 15000, 120000);
  const { chromium } = loadPlaywright();

  const report = await withChromiumLock("exclusive", async () => {
    const { port, close } = await startStaticServer(rootDir, { isolate });
    const browser = await chromium.launch({
      headless: true,
      args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
    });
    try {
      const single = await measureLeg(browser, port, slug, { mtDisabled: true, res, steps, timeoutMs });
      const mt = await measureLeg(browser, port, slug, { mtDisabled: false, res, steps, timeoutMs });
      const verdict = evaluateMtParityResult({ single, mt, isolate });
      return {
        slug,
        res,
        steps,
        isolate,
        browser: `Chromium ${browser.version()}`,
        machine: `${os.type()} ${os.arch()}`,
        cpus: os.cpus().length,
        single,
        mt,
        ...verdict,
      };
    } finally {
      await browser.close();
      await close();
    }
  });

  if (opts.out) {
    const outPath = path.resolve(rootDir, opts.out);
    fs.mkdirSync(path.dirname(outPath), { recursive: true });
    fs.writeFileSync(outPath, `${JSON.stringify(report, null, 2)}\n`);
  }

  console.log(
    `mt-parity ${slug} (res=${res}, steps=${steps}): single=${report.single.medianStepMs.toFixed(2)}ms (${report.single.threads}t, ${report.single.fingerprintHex}) vs mt=${report.mt.medianStepMs.toFixed(2)}ms (${report.mt.threads}t, ${report.mt.fingerprintHex}) -> ${report.speedup.toFixed(2)}x, hashMatches=${report.hashMatches}`,
  );

  if (!report.ok) {
    throw new Error(report.failures.join("\n"));
  }
  return report;
}
