#!/usr/bin/env node
// Headless Chromium per-demo WebAssembly benchmark runner.
//
// Usage:
//   node scripts/browser-bench-runner.js [--demo <slug>] [--frames 30]
//     [--rounds 5] [--variants scalar,simd] [--out site/status/bench.json]
//     [--budget site/bench-budget.txt] [--slow-demo <slug> --slow-ms 8]
//   node scripts/browser-bench-runner.js --walk 10 [--walk-query ?gi=probes]
//     [--scorecard-out site/status/flagship-scorecard.json] [--slow-demo flagship-room --slow-ms 25]

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { createRequire } from "node:module";

import { isSubsetBenchRun, parseCliArgs } from "./browser-bench/args.js";
import {
  budgetKeyForEntry,
  checkDemoRatioBudgets,
  filterBudgetsForSelection,
  mergeBenchEntries,
  parseMaxRatioBudgets,
} from "./browser-bench/budget.js";
import { loadDemoCatalog } from "./browser-bench/catalog.js";
import { stepCollectionState } from "./browser-bench/collection.js";
import { buildProbeInitScript } from "./browser-bench/probe.js";
import { startStaticServer } from "./browser-bench/server.js";
import { withChromiumLock } from "./browser-bench/chromium-lock.js";
import {
  buildDemoEntry,
  computeInterleavedRatio,
  deriveFrameSamples,
  deriveIntervalSamples,
  formatVariantSplitTable,
  summarizeSamples,
} from "./browser-bench/stats.js";
import { runColdLoadBench } from "./browser-bench/load.js";
import { runFlagshipWalkBench } from "./browser-bench/walk-runner.js";
import { runDemoHealthSweep } from "./browser-bench/demo-health.js";
import { runHealthGallerySweep } from "./browser-bench/health-gallery-runner.js";
import { runRepeatVisitBench } from "./browser-bench/repeat-visit.js";
import { runInputLatencyBench } from "./browser-bench/latency.js";
import { runMtParityBench } from "./browser-bench/mt-parity.js";
import { runWorldWalkBench } from "./browser-bench/world-walk.js";

function loadPlaywright() {
  const require = createRequire(import.meta.url);
  for (const id of ["playwright", "/usr/lib/node_modules/playwright"]) {
    try {
      return require(id);
    } catch {
      // Try next candidate path.
    }
  }
  throw new Error("playwright package not found (tried 'playwright' and '/usr/lib/node_modules/playwright')");
}

async function routeWasmVariant(page, rootDir, variant) {
  await page.route("**/*.wasm*", async (route) => {
    const url = route.request().url();
    if (variant === "simd") {
      if (!url.includes(".simd.wasm") && url.includes(".wasm")) {
        const simdUrl = url.replace(/\.wasm([?#]|$)/, ".simd.wasm$1");
        const pathname = new URL(simdUrl).pathname.replace(/^\/+/, "");
        if (fs.existsSync(path.resolve(rootDir, pathname))) {
          await route.continue({ url: simdUrl });
          return;
        }
      }
    } else if (url.includes(".simd.wasm")) {
      const scalarUrl = url.replace(/\.simd\.wasm([?#]|$)/, ".wasm$1");
      await route.continue({ url: scalarUrl });
      return;
    }
    await route.continue();
  });
}

async function measureDemoVariant(browser, rootDir, port, demo, variant, opts, env) {
  const page = await browser.newPage({ viewport: { width: 960, height: 600 } });
  const slowMs = opts.slowDemo === demo.slug ? opts.slowMs : 0;
  await page.addInitScript(buildProbeInitScript({ slowMs }));
  await routeWasmVariant(page, rootDir, variant);

  const simdFlag = variant === "simd" ? "1" : "0";
  const url = `http://127.0.0.1:${port}/site/demos/${demo.slug}/index.html?simd=${simdFlag}${demo.scenarioHash}`;

  try {
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: opts.timeoutMs });
    const deadline = Date.now() + opts.timeoutMs;
    let collection = { lastSamples: 0, lastActivityAt: null, readySeen: false, samplesAtReady: 0 };
    while (Date.now() < deadline) {
      const progress = await page.evaluate(() => {
        const snap = window.__browserBenchProbe?.readSnapshot();
        const readyAttr = document.body?.dataset?.ready;
        return snap
          ? {
              frames: snap.frames,
              stepCount: snap.stepSamples.length,
              samples: snap.stepSamples.length + snap.encodeSamples.length,
              loading: readyAttr === "false",
            }
          : { frames: 0, stepCount: 0, samples: 0, loading: readyAttr === "false" };
      });
      collection = stepCollectionState(collection, progress, opts.frames, Date.now());
      if (collection.done) break;
      await new Promise((r) => setTimeout(r, 50));
    }

    const { snapshot, interleaved } = await page.evaluate(
      async ({ iterations, rounds }) => {
        const probe = window.__browserBenchProbe;
        const interleavedData = await probe.measureReference(iterations, rounds);
        return { snapshot: probe.readSnapshot(), interleaved: interleavedData };
      },
      { iterations: opts.refIters, rounds: opts.rounds },
    );

    const step = summarizeSamples(snapshot.stepSamples);
    const encode = summarizeSamples(snapshot.encodeSamples);
    const frame = summarizeSamples(deriveFrameSamples(snapshot));
    const interval = summarizeSamples(deriveIntervalSamples(snapshot));
    const gpu = summarizeSamples(snapshot.gpuSamples);
    const giGpu = summarizeSamples(snapshot.giGpuSamples);
    const giRefit = summarizeSamples(snapshot.giRefitSamples);
    const ratioStats = computeInterleavedRatio(interleaved.subjSamples, interleaved.refSamples);

    const partial = isSubsetBenchRun(opts);
    return buildDemoEntry({
      slug: demo.slug,
      variant,
      step,
      encode,
      frame,
      interval,
      gpu,
      giGpu,
      giStageMs: snapshot.lastGiStageMs ?? null,
      giRefit,
      ratio: ratioStats.medianRatio,
      referenceMs: ratioStats.medianReferenceMs,
      browser: env.browser,
      machine: env.machine,
      partial,
    });
  } finally {
    await page.close();
  }
}

async function measureAllTasks(browser, rootDir, port, tasks, opts, env) {
  const results = new Array(tasks.length);
  const workers = Math.max(1, Math.min(opts.concurrency, tasks.length));
  let cursor = 0;
  await Promise.all(
    Array.from({ length: workers }, async () => {
      while (cursor < tasks.length) {
        const idx = cursor++;
        const { demo, variant } = tasks[idx];
        results[idx] = await measureDemoVariant(browser, rootDir, port, demo, variant, opts, env);
      }
    }),
  );
  return results;
}

async function retryOverBudgetEntries(browser, rootDir, port, budgets, results, demosBySlug, opts, env) {
  const tries = Math.max(1, opts.retries);
  for (let i = 0; i < results.length; i++) {
    const key = budgetKeyForEntry(results[i]);
    const limit = budgets.get(key) ?? budgets.get(results[i].name);
    if (limit === undefined) continue;
    let attempt = 1;
    while (results[i].ratio > limit && attempt < tries) {
      attempt += 1;
      const demo = demosBySlug.get(results[i].slug);
      if (!demo) break;
      results[i] = await measureDemoVariant(browser, rootDir, port, demo, results[i].variant, opts, env);
    }
  }
}

export {
  formatVariantSplitTable,
  runColdLoadBench,
  runDemoHealthSweep,
  runFlagshipWalkBench,
  runHealthGallerySweep,
  runInputLatencyBench,
  runMtParityBench,
  runRepeatVisitBench,
  runWorldWalkBench,
};

export async function runBrowserBench(argv, rootDir = process.cwd()) {
  const opts = parseCliArgs(argv);
  if (opts.mtParity) {
    return runMtParityBench(opts, rootDir, { loadPlaywright });
  }
  if (opts.worldWalk) {
    return runWorldWalkBench(opts, rootDir, { loadPlaywright });
  }
  if (opts.healthGallery) {
    return runHealthGallerySweep(opts, rootDir, { loadPlaywrightFn: loadPlaywright });
  }
  if (opts.latencyDemos.length > 0) {
    return runInputLatencyBench(opts, rootDir, { loadPlaywright });
  }
  if (opts.repeatVisitDemos.length > 0) {
    return runRepeatVisitBench(opts, rootDir, { loadPlaywright });
  }
  if (opts.demoHealth) {
    return runDemoHealthSweep(
      {
        manifest: opts.manifest,
        out: opts.demoHealthOut,
        demos: opts.demos,
        interactionSeconds: opts.interactionSeconds,
        timeoutMs: opts.timeoutMs,
        headed: opts.headed,
        allowSoftware: opts.allowSoftwareWalk,
      },
      rootDir,
      { loadPlaywrightFn: loadPlaywright },
    );
  }
  if (opts.mode === "load") {
    return runColdLoadBench(opts, rootDir, { loadPlaywright });
  }
  if (opts.walkSeconds > 0) {
    return runFlagshipWalkBench(opts, rootDir, { loadPlaywright });
  }
  const manifestPath = path.resolve(rootDir, opts.manifest);
  const featuredPath = path.resolve(rootDir, opts.featured);
  const outPath = path.resolve(rootDir, opts.out);
  const budgetPath = path.resolve(rootDir, opts.budget);

  const demos = loadDemoCatalog(manifestPath, featuredPath, opts.demos);
  const demosBySlug = new Map(demos.map((d) => [d.slug, d]));
  const allBudgets = !opts.noGate && fs.existsSync(budgetPath)
    ? parseMaxRatioBudgets(fs.readFileSync(budgetPath, "utf8"))
    : new Map();
  const isSubsetRun = isSubsetBenchRun(opts);
  const budgets = isSubsetRun
    ? filterBudgetsForSelection(allBudgets, demos, opts.variants)
    : allBudgets;
  const { chromium } = loadPlaywright();
  const results = await withChromiumLock("exclusive", async () => {
    const { port, close } = await startStaticServer(rootDir);
    const browser = await chromium.launch({
      headless: true,
      args: ["--use-gl=angle", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
    });
    const env = {
      browser: `Chromium ${browser.version()}`,
      machine: `${os.type()} ${os.arch()}`,
    };
    const tasks = [];
    for (const variant of opts.variants) {
      for (const demo of demos) tasks.push({ demo, variant });
    }
    try {
      const measured = await measureAllTasks(browser, rootDir, port, tasks, opts, env);
      if (budgets.size > 0) {
        await retryOverBudgetEntries(browser, rootDir, port, budgets, measured, demosBySlug, opts, env);
      }
      return measured;
    } finally {
      await browser.close();
      await close();
    }
  });

  let existing = [];
  if (fs.existsSync(outPath)) {
    try {
      existing = JSON.parse(fs.readFileSync(outPath, "utf8"));
    } catch {
      existing = [];
    }
  }
  const merged = mergeBenchEntries(existing, results, opts.historyLimit);
  fs.mkdirSync(path.dirname(outPath), { recursive: true });
  fs.writeFileSync(outPath, `${JSON.stringify(merged, null, 2)}\n`);

  if (budgets.size > 0) {
    const verdict = checkDemoRatioBudgets(budgets, results);
    if (!verdict.ok) {
      throw new Error(verdict.failures.join("\n"));
    }
  }
  return results;
}

const isEntrypoint = process.argv[1] && path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname);
if (isEntrypoint) {
  runBrowserBench(process.argv.slice(2))
    .then((results) => {
      if (Array.isArray(results) && results.length > 0 && results[0]?.kind === "browser-demo") {
        console.log(formatVariantSplitTable(results));
      }
    })
    .catch((err) => {
      console.error(err?.message ?? err);
      process.exit(1);
    });
}
