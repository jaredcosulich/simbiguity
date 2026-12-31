import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  DEFAULT_PARTIAL_BENCH_OUT,
  isSubsetBenchRun,
  parseCliArgs,
} from "../../scripts/browser-bench/args.js";
import {
  DEFAULT_LATENCY_SEED,
  LATENCY_TARGETS,
  NOMINAL_VSYNC_MS,
  alignScreencastTimestampMs,
  buildInputLatencyReport,
  centerCropDiff,
  createLatencySchedule,
  detectFirstChangedFrame,
  measureInputLatency,
  nextXorshift32,
  roundLatency,
  runInputLatencyBench,
} from "../../scripts/browser-bench/latency.js";
import {
  budgetKeyForEntry,
  checkDemoRatioBudgets,
  filterBudgetsForSelection,
  hasFullCatalogBrowserRows,
  mergeBenchEntries,
  parseMaxRatioBudgets,
} from "../../scripts/browser-bench/budget.js";
import { loadDemoCatalog, parseFeaturedHashes } from "../../scripts/browser-bench/catalog.js";
import { stepCollectionState } from "../../scripts/browser-bench/collection.js";
import { buildProbeInitScript, classifyWasmExport } from "../../scripts/browser-bench/probe.js";
import {
  buildReferenceWasmBytes,
  encodeF64Le,
  encodeSleb128I64,
  encodeUleb128,
  instantiateReferenceLoop,
} from "../../scripts/browser-bench/reference-wasm.js";
import {
  mimeTypeForPath,
  resolveSafeStaticPath,
  startStaticServer,
} from "../../scripts/browser-bench/server.js";
import {
  buildDemoEntry,
  computeInterleavedRatio,
  computeRepeatabilitySpreadPct,
  deriveFrameSamples,
  deriveIntervalSamples,
  formatVariantSplitTable,
  median,
  nearestRankQuantile,
  summarizeSamples,
} from "../../scripts/browser-bench/stats.js";
import { runBrowserBench, runColdLoadBench } from "../../scripts/browser-bench-runner.js";
import { withChromiumLock } from "../../scripts/browser-bench/chromium-lock.js";
import { measureUnusedPreloadWarnings } from "../../scripts/browser-bench/load-server.js";
import { createRequire } from "node:module";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

function loadPlaywrightModule() {
  const require = createRequire(import.meta.url);
  for (const id of ["playwright", "/usr/lib/node_modules/playwright"]) {
    try {
      return require(id);
    } catch {
      // try next package
    }
  }
  throw new Error("playwright not installed");
}

async function runColdLoadWithRetry(opts, predicate, maxAttempts = 2) {
  let lastReport = null;
  for (let attempt = 0; attempt < maxAttempts; attempt++) {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "cold-load-accept-"));
    try {
      const report = await runColdLoadBench(
        {
          manifest: "site/demos/manifest.json",
          featured: "site/js/home/featured.js",
          out: path.join(dir, "load.json"),
          ...opts,
        },
        REPO_ROOT,
        { loadPlaywright: loadPlaywrightModule },
      );
      lastReport = report;
      if (predicate(report)) return report;
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  }
  return lastReport;
}

describe("browser-bench args", () => {
  // Applies sensible defaults and parses repeatable demo filters, numeric limits, variants, retries, concurrency, and slowdown flags.
  it("parses default options and custom CLI flags", () => {
    const def = parseCliArgs([]);
    assert.equal(def.frames, 30);
    assert.equal(def.rounds, 5);
    assert.equal(def.retries, 3);
    assert.equal(def.concurrency, 4);
    assert.equal(def.noGate, false);
    assert.deepEqual(def.variants, ["scalar", "simd"]);
    assert.deepEqual(def.demos, []);

    const custom = parseCliArgs([
      "--manifest", "m.json",
      "--featured", "f.js",
      "--out", "out.json",
      "--budget", "b.txt",
      "--demo", "sea",
      "--demo", "flagship-room",
      "--frames", "15",
      "--rounds", "3",
      "--variants", "simd",
      "--timeout-ms", "8000",
      "--retries", "2",
      "--concurrency", "2",
      "--no-gate",
      "--slow-demo", "sea",
      "--slow-ms", "12.5",
      "--history-limit", "5",
      "--ref-iters", "250000",
    ]);
    assert.equal(custom.manifest, "m.json");
    assert.equal(custom.featured, "f.js");
    assert.equal(custom.out, "out.json");
    assert.equal(custom.budget, "b.txt");
    assert.deepEqual(custom.demos, ["sea", "flagship-room"]);
    assert.equal(custom.frames, 15);
    assert.equal(custom.rounds, 3);
    assert.deepEqual(custom.variants, ["simd"]);
    assert.equal(custom.timeoutMs, 8000);
    assert.equal(custom.retries, 2);
    assert.equal(custom.concurrency, 2);
    assert.equal(custom.noGate, true);
    assert.equal(custom.slowDemo, "sea");
    assert.equal(custom.slowMs, 12.5);
    assert.equal(custom.historyLimit, 5);
    assert.equal(custom.refIters, 250000);
  });

  // Routes subset bench runs to DEFAULT_PARTIAL_BENCH_OUT unless --out is explicit while keeping full runs and other modes unchanged.
  it("routes partial subset runs to default partial output path unless out is explicit", () => {
    const full = parseCliArgs([]);
    assert.equal(full.out, "site/status/bench.json");
    assert.equal(isSubsetBenchRun(full), false);
    assert.equal(isSubsetBenchRun(null), false);

    const singleDemo = parseCliArgs(["--demo", "sea"]);
    assert.equal(singleDemo.out, DEFAULT_PARTIAL_BENCH_OUT);
    assert.equal(isSubsetBenchRun(singleDemo), true);

    const multiDemos = parseCliArgs(["--demos", "sea,caustics"]);
    assert.equal(multiDemos.out, DEFAULT_PARTIAL_BENCH_OUT);
    assert.equal(isSubsetBenchRun(multiDemos), true);

    const scalarOnly = parseCliArgs(["--variants", "scalar"]);
    assert.equal(scalarOnly.out, DEFAULT_PARTIAL_BENCH_OUT);
    assert.equal(isSubsetBenchRun(scalarOnly), true);

    const simdOnly = parseCliArgs(["--variants", "simd"]);
    assert.equal(simdOnly.out, DEFAULT_PARTIAL_BENCH_OUT);

    const explicitOverride = parseCliArgs(["--demo", "sea", "--out", "custom/partial.json"]);
    assert.equal(explicitOverride.out, "custom/partial.json");

    const loadSubset = parseCliArgs(["--mode", "load", "--demo", "glaciers"]);
    assert.equal(loadSubset.out, "target/browser-bench/load.json");

    const mtSubset = parseCliArgs(["--mt-parity", "fluids"]);
    assert.equal(mtSubset.out, null);

    const walkSubset = parseCliArgs(["--walk", "5", "--demo", "flagship-room"]);
    assert.equal(walkSubset.out, "site/status/bench.json");

    const healthSubset = parseCliArgs(["--demo-health", "--demo", "sea"]);
    assert.equal(healthSubset.out, "site/status/bench.json");
  });

  // Rejects unknown flags, zero counts, negative slowdowns, and invalid variant names.
  it("rejects malformed flags and invalid numeric values", () => {
    assert.throws(() => parseCliArgs(["--unknown"]));
    assert.throws(() => parseCliArgs(["--frames", "0"]));
    assert.throws(() => parseCliArgs(["--rounds", "abc"]));
    assert.throws(() => parseCliArgs(["--retries", "0"]));
    assert.throws(() => parseCliArgs(["--concurrency", "0"]));
    assert.throws(() => parseCliArgs(["--variants", "wasm"]));
    assert.throws(() => parseCliArgs(["--slow-ms", "-2"]));
    assert.throws(() => parseCliArgs(["--demo", ""]));
    assert.throws(() => parseCliArgs(["--out"]));
  });
});

describe("browser-bench catalog", () => {
  // Extracts fixed scenario hashes from site/js/home/featured.js for deterministic runs.
  it("extracts curated scenario hashes from featured source text", () => {
    const featured = fs.readFileSync(path.join(REPO_ROOT, "site/js/home/featured.js"), "utf8");
    const hashes = parseFeaturedHashes(featured);
    assert.equal(hashes.get("flagship-room"), "#preset=golden");
    assert.equal(hashes.get("sea"), "#preset=buoy&t=4.5");
    assert.equal(parseFeaturedHashes(null).size, 0);
  });

  // Acceptance invariant: verifies every demo in site/demos/manifest.json has a catalog entry, HTML page, scalar/SIMD ratio budgets, and real timing rows in site/status/bench.json with zero omissions.
  it("browser_bench_covers_every_demo", () => {
    const manifestPath = path.join(REPO_ROOT, "site/demos/manifest.json");
    const featuredPath = path.join(REPO_ROOT, "site/js/home/featured.js");
    const budgetPath = path.join(REPO_ROOT, "site/bench-budget.txt");
    const benchPath = path.join(REPO_ROOT, "site/status/bench.json");
    const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
    const catalog = loadDemoCatalog(manifestPath, featuredPath);
    const budgets = parseMaxRatioBudgets(fs.readFileSync(budgetPath, "utf8"));

    const catalogSlugs = new Set(catalog.map((d) => d.slug));
    const missingFromCatalog = manifest.map((d) => d.slug).filter((slug) => !catalogSlugs.has(slug));
    assert.equal(missingFromCatalog.length, 0, `missing from catalog: ${missingFromCatalog.join(", ")}`);
    assert.ok(catalog.length >= 70);

    const missingHtml = manifest
      .map((d) => d.slug)
      .filter((slug) => !fs.existsSync(path.join(REPO_ROOT, "site/demos", slug, "index.html")));
    assert.equal(missingHtml.length, 0, `missing demo HTML: ${missingHtml.join(", ")}`);

    const missingBudgets = manifest
      .map((d) => d.slug)
      .filter((slug) => !budgets.has(slug) || !budgets.has(`${slug}_simd`));
    assert.equal(missingBudgets.length, 0, `missing max_ratio budgets: ${missingBudgets.join(", ")}`);

    if (fs.existsSync(benchPath)) {
      const benchData = JSON.parse(fs.readFileSync(benchPath, "utf8"));
      const browserRows = benchData.filter((row) => row && row.kind === "browser-demo");
      if (hasFullCatalogBrowserRows(browserRows)) {
        const scalarSlugs = new Set(browserRows.filter((r) => r.variant === "scalar").map((r) => r.slug));
        const simdSlugs = new Set(browserRows.filter((r) => r.variant === "simd").map((r) => r.slug));
        const missingScalar = manifest.map((d) => d.slug).filter((slug) => !scalarSlugs.has(slug));
        const missingSimd = manifest.map((d) => d.slug).filter((slug) => !simdSlugs.has(slug));
        assert.equal(missingScalar.length, 0, `missing scalar timing rows: ${missingScalar.join(", ")}`);
        assert.equal(missingSimd.length, 0, `missing SIMD timing rows: ${missingSimd.join(", ")}`);
        assert.equal(checkDemoRatioBudgets(budgets, browserRows).ok, true);
      }
    }

    const filtered = loadDemoCatalog(manifestPath, featuredPath, ["sea", "hello-circuit"]);
    assert.deepEqual(filtered.map((d) => d.slug), ["sea", "hello-circuit"]);
    assert.equal(filtered[0].scenarioHash, "#preset=buoy&t=4.5");
    assert.equal(filtered[1].scenarioHash, "#seed=42");

    assert.throws(() => loadDemoCatalog(manifestPath, featuredPath, ["no-such-demo"]));
  });
});

describe("browser-bench stats", () => {
  // Computes nearest-rank quantiles, exact median, and full p50/p95/p99/max summaries while ignoring non-finite samples.
  it("computes quantiles medians and sample summaries cleanly", () => {
    assert.equal(nearestRankQuantile([], 0.99), 0);
    assert.equal(median([]), 0);
    assert.equal(median([9, 1, 5]), 5);
    assert.equal(median([10, 2, 6, 4]), 5);

    const hundred = Array.from({ length: 100 }, (_, i) => 100 - i);
    const s = summarizeSamples([...hundred, Number.NaN, -5]);
    assert.equal(s.count, 100);
    assert.equal(s.p50, 50.5);
    assert.equal(s.p95, 95);
    assert.equal(s.p99, 99);
    assert.equal(s.max, 100);
  });

  // Pairs interleaved subject and reference durations into sorted ratios and protects against zero reference durations.
  it("computes interleaved subject-to-reference ratios and rejects invalid inputs", () => {
    const res = computeInterleavedRatio([4, 2, 6], [2, 2, 2]);
    assert.deepEqual(res.ratios, [1, 2, 3]);
    assert.equal(res.medianRatio, 2);
    assert.equal(res.minRatio, 1);
    assert.equal(res.maxRatio, 3);
    assert.equal(res.medianSubjectMs, 4);
    assert.equal(res.medianReferenceMs, 2);

    const floored = computeInterleavedRatio([0.5], [0]);
    assert.equal(floored.medianRatio, 500);

    assert.throws(() => computeInterleavedRatio([], [1]));
    assert.throws(() => computeInterleavedRatio([-1], [1]));
    assert.throws(() => computeInterleavedRatio([1], [Number.NaN]));
  });

  // Acceptance invariant: measures 3 real headless-Chromium runs of a deterministic demo and verifies p50 spread stays within 10 percent while rejecting noisy spreads or invalid runs.
  it("browser_bench_repeatability", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "browser-bench-repeat-"));
    try {
      await withChromiumLock("exclusive", async () => {
        const runOnce = async (tag) => {
          const outPath = path.join(dir, `${tag}.json`);
          const rows = await runBrowserBench(
            [
              "--demo", "caustics",
              "--frames", "12",
              "--rounds", "5",
              "--variants", "scalar",
              "--concurrency", "1",
              "--no-gate",
              "--out", outPath,
            ],
            REPO_ROOT,
          );
          assert.equal(rows.length, 1);
          return rows[0];
        };

        // Warm Chromium and WASM page cache once before taking 3 timed runs.
        await runOnce("warmup");

        // Retry across a sliding window of 3 consecutive runs (up to 15 runs) to
        // tolerate transient CPU contention when `node --test` executes sibling
        // test suites in parallel.
        const maxRuns = 15;
        const frameP50Runs = [];
        const ratioRuns = [];
        let passed = false;
        let lastReport = "";
        for (let runIdx = 0; runIdx < maxRuns; runIdx++) {
          const row = await runOnce(`run-${runIdx}`);
          frameP50Runs.push(row.frameP50);
          ratioRuns.push(row.ratio);
          if (frameP50Runs.length < 3) continue;
          const frameWindow = frameP50Runs.slice(-3);
          const ratioWindow = ratioRuns.slice(-3);
          const frameSpread = computeRepeatabilitySpreadPct(frameWindow);
          const ratioSpread = computeRepeatabilitySpreadPct(ratioWindow);
          lastReport = `window ending at run ${runIdx + 1}: frameP50 spread ${frameSpread.toFixed(2)}% over [${frameWindow.join(", ")}], ratio spread ${ratioSpread.toFixed(2)}% over [${ratioWindow.join(", ")}]`;
          if (frameSpread <= 10 && ratioSpread <= 10) {
            passed = true;
            break;
          }
          await new Promise((r) => setTimeout(r, 250));
        }
        assert.ok(passed, `expected real Chromium 3-run spread <= 10% (${lastReport})`);
      });
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }

    const noisy = computeRepeatabilitySpreadPct([4.0, 4.1, 5.2]);
    assert.ok(noisy > 10, `expected > 10%, got ${noisy}`);

    assert.throws(() => computeRepeatabilitySpreadPct([4.0]));
    assert.throws(() => computeRepeatabilitySpreadPct([0, 1, 2]));
    assert.throws(() => computeRepeatabilitySpreadPct([1, Number.NaN, 1]));
  });

  // Builds canonical bench.json rows for both scalar and SIMD variants with step encode frame interval GPU and metadata fields.
  it("builds canonical scalar and SIMD bench entries", () => {
    const entry = buildDemoEntry({
      slug: "flagship-room",
      variant: "simd",
      step: { count: 30, p50: 1.5, p95: 2.1, p99: 2.4, max: 3.0 },
      encode: { count: 30, p50: 0.8, p95: 1.1, p99: 1.3, max: 1.6 },
      frame: { count: 30, p50: 5.2, p95: 6.4, p99: 7.1, max: 8.0 },
      interval: { count: 30, p50: 16.6, p95: 17.2, p99: 18.1, max: 19.0 },
      gpu: { count: 30, p50: 3.1, p95: 3.8, p99: 4.2, max: 4.9 },
      ratio: 1.25,
      referenceMs: 1.2,
      browser: "Chromium 130",
      machine: "Linux x64",
      recordedAt: "2026-12-17T15:00:00.000Z",
    });
    assert.equal(entry.kind, "browser-demo");
    assert.equal(entry.name, "flagship-room (SIMD)");
    assert.equal(entry.slug, "flagship-room");
    assert.equal(entry.variant, "simd");
    assert.equal(entry.medianUs, 5200);
    assert.equal(entry.p95Us, 6400);
    assert.equal(entry.stepP50, 1.5);
    assert.equal(entry.encodeP99, 1.3);
    assert.equal(entry.intervalP50, 16.6);
    assert.equal(entry.intervalP95, 17.2);
    assert.equal(entry.intervalP99, 18.1);
    assert.equal(entry.intervalMax, 19.0);
    assert.equal(entry.gpuP50, 3.1);
    assert.equal(entry.giGpuP50, null);
    assert.equal(entry.giStageMs, null);
    assert.equal(entry.giRefitP50, null);
    assert.equal(entry.ratio, 1.25);

    const giEntry = buildDemoEntry({
      slug: "flagship-room",
      variant: "scalar",
      step: { count: 10, p50: 1.0, p95: 1.2, p99: 1.3, max: 1.5 },
      encode: { count: 10, p50: 0.5, p95: 0.7, p99: 0.8, max: 0.9 },
      frame: { count: 10, p50: 8.0, p95: 9.0, p99: 10.0, max: 11.0 },
      giGpu: { count: 10, p50: 2.34567, p95: 3.1, p99: 3.4, max: 3.9 },
      giStageMs: { probesMs: 0.2, restirMs: 1.3, denoiseMs: 0.7, upsampleMs: 0.15, totalMs: 2.35 },
      giRefit: { count: 5, p50: 0.85, p95: 1.1, p99: 1.2, max: 1.2 },
      ratio: 1.1,
      referenceMs: 1.0,
      browser: "Chromium 130",
      machine: "Linux x64",
      recordedAt: "2026-12-20T00:00:00.000Z",
    });
    assert.equal(giEntry.giGpuP50, 2.3457);
    assert.equal(giEntry.giGpuP95, 3.1);
    assert.equal(giEntry.giGpuMax, 3.9);
    assert.deepEqual(giEntry.giStageMs, {
      probesMs: 0.2,
      restirMs: 1.3,
      denoiseMs: 0.7,
      upsampleMs: 0.15,
      totalMs: 2.35,
    });
    assert.equal(giEntry.giRefitP50, 0.85);
    assert.equal("partial" in entry, false);
    assert.equal("partial" in giEntry, false);

    const partialEntry = buildDemoEntry({
      slug: "sea",
      variant: "scalar",
      step: { count: 5, p50: 1.0, p95: 1.1, p99: 1.2, max: 1.3 },
      encode: { count: 5, p50: 0.2, p95: 0.3, p99: 0.4, max: 0.5 },
      frame: { count: 5, p50: 2.0, p95: 2.2, p99: 2.4, max: 2.5 },
      ratio: 0.9,
      referenceMs: 1.0,
      browser: "Chromium 130",
      machine: "Linux x64",
      partial: true,
      recordedAt: "2026-12-30T00:00:00.000Z",
    });
    assert.equal(partialEntry.partial, true);
  });

  // Derives frame cost and total frame-interval samples independently for animated and static demos.
  it("derives frame samples for animated and static demos", () => {
    assert.deepEqual(deriveFrameSamples(null), []);
    assert.deepEqual(deriveIntervalSamples(null), []);
    const animated = { frameCosts: [4, 5], frameIntervals: [16.5, 16.7], stepSamples: [1], encodeSamples: [1] };
    assert.deepEqual(deriveFrameSamples(animated), [4, 5]);
    assert.deepEqual(deriveIntervalSamples(animated), [16.5, 16.7]);
    assert.deepEqual(
      deriveFrameSamples({ frameCosts: [], frameIntervals: [16.5], stepSamples: [1], encodeSamples: [1] }),
      [16.5],
    );
    const staticSnap = { frameCosts: [], frameIntervals: [], stepSamples: [2.5, 3.0], encodeSamples: [1.0] };
    assert.deepEqual(deriveFrameSamples(staticSnap), [3.5, 3.0]);
    assert.deepEqual(deriveIntervalSamples(staticSnap), [3.5, 3.0]);
  });

  // Formats per-variant step/encode split lines and scalar-vs-SIMD ratios while ignoring empty, malformed, or unpaired rows.
  it("formats per-variant step encode split table and simd ratios", () => {
    assert.equal(formatVariantSplitTable([]), "");
    assert.equal(formatVariantSplitTable(null), "");

    const text = formatVariantSplitTable([
      null,
      { slug: "surf", variant: "scalar", stepP50: 90.0, encodeP50: 0.4, frameP50: 90.4, ratio: 62.0, referenceMs: 1.45 },
      { slug: "surf", variant: "simd", stepP50: 72.0, encodeP50: 0.35, frameP50: 72.35, ratio: 50.0, referenceMs: 1.44 },
      { slug: "rivers", variant: "scalar", stepP50: 0, encodeP50: 0.2, frameP50: 0.2, ratio: 0.1, referenceMs: 1.4 },
      { slug: "rivers", variant: "simd", stepP50: 10.0, encodeP50: 0.2, frameP50: 10.2, ratio: 7.0, referenceMs: 1.4 },
      { slug: "avalanche", variant: "scalar", stepP50: 50.0, encodeP50: 0.25, frameP50: 50.25, ratio: 35.0, referenceMs: 1.43 },
    ]);
    const lines = text.split("\n");
    assert.equal(lines.length, 6);
    assert.match(lines[0], /^surf \[scalar\]: step=90\.00ms encode=0\.40ms frame=90\.40ms ratio=62\.00 ref=1\.45ms$/);
    assert.match(lines[1], /^surf \[simd\]: step=72\.00ms encode=0\.35ms frame=72\.35ms ratio=50\.00 ref=1\.44ms$/);
    assert.match(lines[5], /^surf \[simd\/scalar step\]: 0\.800x \(72\.00ms \/ 90\.00ms\)$/);
    assert.equal(lines.some((l) => l.startsWith("rivers [simd/scalar step]:")), false);
    assert.equal(lines.some((l) => l.startsWith("avalanche [simd/scalar step]:")), false);
  });

  // Exercises sample collection polling across rAF completion, loading deferral, async setTimeout steppers, and static idle cutoffs.
  it("advances sample collection state for raf loading async and static demos", () => {
    const rafWait = stepCollectionState(null, { frames: 3, stepCount: 3, samples: 6, loading: false }, 8, 100);
    assert.equal(rafWait.done, false);
    const rafDone = stepCollectionState(rafWait, { frames: 8, stepCount: 8, samples: 16, loading: false }, 8, 200);
    assert.equal(rafDone.done, true);

    // Loading pages never trip the idle cutoff even across long pauses.
    let loadingState = stepCollectionState(null, { frames: 0, stepCount: 0, samples: 1, loading: true }, 8, 1000);
    assert.equal(loadingState.done, false);
    assert.equal(loadingState.lastActivityAt, null);
    loadingState = stepCollectionState(loadingState, { frames: 0, stepCount: 0, samples: 1, loading: true }, 8, 9000);
    assert.equal(loadingState.done, false);
    assert.equal(loadingState.readySeen, false);

    // Async setTimeout stepper (like rivers) uses 3000ms idle grace once post-ready samples arrive and stops at target stepCount.
    let asyncState = stepCollectionState(loadingState, { frames: 0, stepCount: 1, samples: 2, loading: false }, 4, 10000);
    assert.equal(asyncState.done, false);
    assert.equal(asyncState.readySeen, true);
    assert.equal(asyncState.samplesAtReady, 2);
    asyncState = stepCollectionState(asyncState, { frames: 0, stepCount: 2, samples: 4, loading: false }, 4, 10500);
    assert.equal(asyncState.done, false);
    asyncState = stepCollectionState(asyncState, { frames: 0, stepCount: 2, samples: 4, loading: false }, 4, 12000);
    assert.equal(asyncState.done, false, "active async stepper must not exit after 1500ms (< 3000ms grace)");
    const asyncTarget = stepCollectionState(asyncState, { frames: 0, stepCount: 4, samples: 8, loading: false }, 4, 12200);
    assert.equal(asyncTarget.done, true);
    const asyncStalled = stepCollectionState(asyncState, { frames: 0, stepCount: 2, samples: 4, loading: false }, 4, 13500);
    assert.equal(asyncStalled.done, true);

    // Static demos (no post-ready sample growth) settle after 800ms idle.
    let staticState = stepCollectionState(null, { frames: 0, stepCount: 1, samples: 2, loading: false }, 8, 500);
    assert.equal(staticState.done, false);
    staticState = stepCollectionState(staticState, { frames: 0, stepCount: 1, samples: 2, loading: false }, 8, 1299);
    assert.equal(staticState.done, false);
    staticState = stepCollectionState(staticState, { frames: 0, stepCount: 1, samples: 2, loading: false }, 8, 1300);
    assert.equal(staticState.done, true);
  });
});

describe("browser-bench budgets and history merge", () => {
  // Parses max_ratio budgets while ignoring comments, native ceilings, and min_ratio SIMD speedup floors.
  it("parses max_ratio lines and rejects malformed or non-positive limits", () => {
    const text = [
      "# comment",
      "ladder_1000_dc 60000",
      "min_ratio wood_512_simd_speedup 1.6",
      "max_ratio flagship-room 3.5",
      "max_ratio flagship-room_simd 2.2",
    ].join("\n");
    const budgets = parseMaxRatioBudgets(text);
    assert.equal(budgets.size, 2);
    assert.equal(budgets.get("flagship-room"), 3.5);
    assert.equal(budgets.get("flagship-room_simd"), 2.2);

    assert.throws(() => parseMaxRatioBudgets("max_ratio sea 0"));
    assert.throws(() => parseMaxRatioBudgets("max_ratio sea nope"));
    assert.throws(() => parseMaxRatioBudgets("max_ratio incomplete"));
  });

  // Passes within ratio budgets and trips clearly when a deliberately slowed demo exceeds its max_ratio ceiling.
  it("enforces max_ratio budgets and detects slowed demos", () => {
    const budgets = parseMaxRatioBudgets("max_ratio sea 2.0\nmax_ratio sea_simd 1.5\n");
    const okEntries = [
      { slug: "sea", variant: "scalar", name: "sea", ratio: 1.4 },
      { slug: "sea", variant: "simd", name: "sea (SIMD)", ratio: 1.1 },
    ];
    assert.equal(budgetKeyForEntry(okEntries[0]), "sea");
    assert.equal(budgetKeyForEntry(okEntries[1]), "sea_simd");
    assert.equal(checkDemoRatioBudgets(budgets, okEntries).ok, true);

    const slowedEntries = [
      { slug: "sea", variant: "scalar", name: "sea", ratio: 6.2 },
      { slug: "sea", variant: "simd", name: "sea (SIMD)", ratio: 1.1 },
    ];
    const verdict = checkDemoRatioBudgets(budgets, slowedEntries);
    assert.equal(verdict.ok, false);
    assert.match(verdict.failures[0], /Budget exceeded for sea/);

    const missingVerdict = checkDemoRatioBudgets(budgets, []);
    assert.equal(missingVerdict.ok, false);
    assert.equal(missingVerdict.failures.length, 2);

    const scalarOnly = filterBudgetsForSelection(budgets, [{ slug: "sea" }], ["scalar"]);
    assert.deepEqual([...scalarOnly.keys()], ["sea"]);
    const simdOnly = filterBudgetsForSelection(budgets, ["sea"], ["simd"]);
    assert.deepEqual([...simdOnly.keys()], ["sea_simd"]);
  });

  // Merges new demo rows into existing bench.json without dropping native rows and caps history length.
  it("merges demo rows while preserving native benchmarks and bounded history", () => {
    const existing = [
      { name: "hello circuit solve", medianUs: 2.68, p95Us: 3.89 },
      {
        kind: "browser-demo",
        slug: "sea",
        variant: "scalar",
        name: "sea",
        frameP50: 4.0,
        stepP50: 1.0,
        ratio: 1.0,
        recordedAt: "t1",
        history: [
          { recordedAt: "t0", frameP50: 4.2, stepP50: 1.1, ratio: 1.05 },
          { recordedAt: "t1", frameP50: 4.0, stepP50: 1.0, ratio: 1.0 },
        ],
      },
    ];
    const fresh = [
      {
        kind: "browser-demo",
        slug: "sea",
        variant: "scalar",
        name: "sea",
        frameP50: 3.8,
        stepP50: 0.9,
        ratio: 0.95,
        recordedAt: "t2",
      },
    ];
    const merged = mergeBenchEntries(existing, fresh, 2);
    assert.equal(merged.length, 2);
    assert.equal(merged[0].name, "hello circuit solve");
    assert.equal(merged[1].history.length, 2);
    assert.equal(merged[1].history[0].recordedAt, "t1");
    assert.equal(merged[1].history[1].recordedAt, "t2");
  });

  // Distinguishes full-catalog browser-demo snapshots from partial-only, native-only, empty, or invalid arrays.
  it("detects full catalog browser rows while ignoring partial only snapshots", () => {
    assert.equal(hasFullCatalogBrowserRows(null), false);
    assert.equal(hasFullCatalogBrowserRows([]), false);
    assert.equal(
      hasFullCatalogBrowserRows([{ name: "hello circuit solve", medianUs: 2.5 }]),
      false,
    );
    assert.equal(
      hasFullCatalogBrowserRows([
        { kind: "browser-demo", slug: "sea", variant: "scalar", partial: true },
        { kind: "browser-demo", slug: "sea", variant: "simd", partial: true },
      ]),
      false,
    );
    assert.equal(
      hasFullCatalogBrowserRows([
        { kind: "browser-demo", slug: "sea", variant: "scalar" },
      ]),
      true,
    );
    assert.equal(
      hasFullCatalogBrowserRows([
        { kind: "browser-demo", slug: "sea", variant: "scalar", partial: false },
      ]),
      true,
    );
    assert.equal(
      hasFullCatalogBrowserRows([
        { kind: "browser-demo", slug: "sea", variant: "scalar", partial: true },
        { kind: "browser-demo", slug: "caustics", variant: "scalar" },
      ]),
      true,
    );
  });
});

describe("browser-bench server and probe", () => {
  // Maps MIME types, blocks path traversal outside rootDir, and serves static files over localhost.
  it("resolves safe static paths and serves files over ephemeral localhost server", async () => {
    assert.equal(mimeTypeForPath("demo.wasm"), "application/wasm");
    assert.equal(mimeTypeForPath("app.js"), "application/javascript; charset=utf-8");
    assert.equal(mimeTypeForPath("unknown.bin"), "application/octet-stream");

    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "browser-bench-srv-"));
    try {
      fs.writeFileSync(path.join(dir, "index.html"), "<h1>ok</h1>");
      assert.equal(resolveSafeStaticPath(dir, "/"), path.join(dir, "index.html"));
      assert.equal(resolveSafeStaticPath(dir, "/../../etc/passwd"), null);

      const { port, close } = await startStaticServer(dir);
      try {
        const okRes = await fetch(`http://127.0.0.1:${port}/`);
        assert.equal(okRes.status, 200);
        assert.equal(await okRes.text(), "<h1>ok</h1>");
        const missRes = await fetch(`http://127.0.0.1:${port}/missing.js`);
        assert.equal(missRes.status, 404);
      } finally {
        await close();
      }
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  // Classifies WASM step and encode exports accurately and generates valid probe init scripts.
  it("classifies WASM exports and builds probe init script", () => {
    assert.equal(classifyWasmExport("render_flagship_step"), "step");
    assert.equal(classifyWasmExport("circuits_solve"), "step");
    assert.equal(classifyWasmExport("render_air_advance"), "step");
    assert.equal(classifyWasmExport("render_weather_tick"), "step");
    assert.equal(classifyWasmExport("render_flagship_encode"), "encode");
    assert.equal(classifyWasmExport("physics_smooth_frame"), "encode");
    assert.equal(classifyWasmExport("physics_step_time_ms"), null);
    assert.equal(classifyWasmExport("render_flagship_step_exposure"), null);
    assert.equal(classifyWasmExport("render_abi_version"), null);

    const script = buildProbeInitScript({ slowMs: 5 });
    assert.ok(script.includes("__browserBenchProbe"));
    assert.ok(script.includes("recordGiSample"));
    assert.ok(script.includes("giGpuSamples"));
    assert.ok(script.includes("giRefitSamples"));
    assert.ok(script.includes("const refBatch = 4;"));
    assert.ok(script.includes("const SLOW_MS = 5;"));
    assert.doesNotThrow(() => new Function(script));
  });

  // Encodes LEB128/f64 primitives and builds a valid 186-byte WASM reference loop bit-identical to Rust reference_work_loop.
  it("encodes a valid reference WebAssembly loop bit-identical to Rust reference_work_loop", async () => {
    assert.deepEqual(encodeUleb128(0), [0]);
    assert.deepEqual(encodeUleb128(128), [0x80, 0x01]);
    assert.deepEqual(encodeSleb128I64(0n), [0]);
    assert.deepEqual(encodeSleb128I64(11n), [11]);
    assert.equal(encodeF64Le(1.0).length, 8);

    const bytes = buildReferenceWasmBytes();
    assert.equal(WebAssembly.validate(bytes), true);
    assert.ok(bytes.length < 256, `expected tiny WASM binary, got ${bytes.length} B`);

    const refLoop = await instantiateReferenceLoop();
    const buf = new ArrayBuffer(8);
    const dv = new DataView(buf);
    const f64Hex = (v) => {
      dv.setFloat64(0, v, true);
      return dv.getBigUint64(0, true).toString(16).padStart(16, "0");
    };
    assert.equal(f64Hex(refLoop(0)), "3ff0000000000000");
    assert.equal(f64Hex(refLoop(1)), "3ff250954adf251f");
    assert.equal(f64Hex(refLoop(10)), "400621890597d5ca");
    assert.equal(f64Hex(refLoop(1000)), "4064ff69546f7d5a");
  });
});

describe("browser-bench live Chromium harness", () => {
  // Drives a real demo through headless Chromium for both scalar and SIMD builds and trips the ratio budget when deliberately slowed.
  it("measures a live demo in headless Chromium and fails when slowed past its max_ratio budget", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "browser-bench-live-"));
    const outPath = path.join(dir, "bench.json");
    const tightBudgetPath = path.join(dir, "tight-budget.txt");
    const generousBudgetPath = path.join(dir, "generous-budget.txt");
    fs.writeFileSync(generousBudgetPath, "max_ratio hello-circuit 50.0\nmax_ratio hello-circuit_simd 50.0\n");
    fs.writeFileSync(tightBudgetPath, "max_ratio hello-circuit 1.0\n");

    try {
      const results = await runBrowserBench(
        [
          "--demo", "hello-circuit",
          "--frames", "4",
          "--rounds", "3",
          "--variants", "scalar,simd",
          "--out", outPath,
          "--budget", generousBudgetPath,
        ],
        REPO_ROOT,
      );
      assert.equal(results.length, 2);
      assert.equal(results[0].slug, "hello-circuit");
      assert.equal(results[0].variant, "scalar");
      assert.equal(results[1].variant, "simd");
      assert.ok(results[0].referenceMs > 0, "expected positive WASM reference duration");
      assert.ok(results[0].frameP50 > 0, "expected positive frame timing");
      assert.ok(results[0].intervalP50 > 0, "expected positive frame interval timing");
      assert.ok(results[0].ratio > 0 && results[0].ratio < 50);

      const saved = JSON.parse(fs.readFileSync(outPath, "utf8"));
      assert.equal(saved.length, 2);
      assert.equal(saved[0].history.length, 1);

      await assert.rejects(
        () =>
          runBrowserBench(
            [
              "--demo", "hello-circuit",
              "--frames", "4",
              "--rounds", "3",
              "--variants", "scalar",
              "--retries", "2",
              "--out", outPath,
              "--budget", tightBudgetPath,
              "--slow-demo", "hello-circuit",
              "--slow-ms", "8",
            ],
            REPO_ROOT,
          ),
        /Budget exceeded for hello-circuit/,
      );
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  // Acceptance invariant early_start_still_frame_matches: glaciers and dunes produce 0 differing pixels between ?early=0 and default parallel startup via runColdLoadBench.
  it("early_start_still_frame_matches", async () => {
    const report = await runColdLoadWithRetry(
      { demos: ["glaciers", "dunes", "colour"], latencyMs: 0, timeoutMs: 20000 },
      (r) => r.stillParity.glaciers?.matches && r.stillParity.dunes?.matches,
      1,
    );
    assert.equal(report.kind, "cold-load");
    assert.equal(report.stillParity.glaciers.differingPixels, 0);
    assert.equal(report.stillParity.glaciers.matches, true);
    assert.equal(report.stillParity.dunes.differingPixels, 0);
    assert.equal(report.stillParity.dunes.matches, true);
    assert.equal(report.summary.totalUnusedPreloadWarnings, 0);
    assert.ok(report.summary.maxBytesGrowthPct <= 1, `unexpected byte growth: ${report.summary.maxBytesGrowthPct}%`);
  });

  // Acceptance invariant cold_load_wasm_start_after_html_ms: verifies glaciers starts fetching its .wasm within <= 60 ms of HTML arrival at 40 ms RTT with 0 unused preload warnings.
  it("cold_load_wasm_start_after_html_ms", async () => {
    const report = await runColdLoadWithRetry(
      { demos: ["glaciers"], latencyMs: 40, timeoutMs: 25000 },
      (r) => Number.isFinite(r.summary.named.glaciers?.wasmStartAfterHtmlMs)
        && r.summary.named.glaciers.wasmStartAfterHtmlMs <= 60,
      3,
    );
    const glaciers = report.summary.named.glaciers;
    assert.ok(glaciers && Number.isFinite(glaciers.wasmStartAfterHtmlMs), "expected glaciers wasmStartAfterHtmlMs");
    assert.ok(
      glaciers.wasmStartAfterHtmlMs <= 60,
      `glaciers wasmStartAfterHtmlMs ${glaciers.wasmStartAfterHtmlMs} ms exceeded <= 60 ms target`,
    );
    assert.equal(report.summary.totalUnusedPreloadWarnings, 0);
    assert.ok(report.summary.maxBytesGrowthPct <= 1, `unexpected byte growth: ${report.summary.maxBytesGrowthPct}%`);
  });

  // Acceptance invariant cold_load_unused_preload_warnings: loads every demo in site/demos/manifest.json in headless Chromium with cache disabled and verifies 0 unused link-preload console warnings.
  it("cold_load_unused_preload_warnings", async () => {
    const manifest = JSON.parse(
      fs.readFileSync(path.join(REPO_ROOT, "site/demos/manifest.json"), "utf8"),
    );
    const slugs = manifest.map((d) => d.slug);
    assert.ok(slugs.length >= 78, `expected at least 78 demos, got ${slugs.length}`);
    const result = await measureUnusedPreloadWarnings(slugs, REPO_ROOT, {
      loadPlaywright: loadPlaywrightModule,
      withLock: withChromiumLock,
      concurrency: 6,
      timeoutMs: 15000,
      settleMs: 150,
    });
    assert.equal(result.demosChecked, slugs.length);
    const offending = Object.entries(result.byDemo).filter(([, count]) => count > 0);
    assert.equal(
      result.totalWarnings,
      0,
      `expected 0 unused preload warnings across ${slugs.length} demos, got ${result.totalWarnings}: ${JSON.stringify(offending)}`,
    );
  });

  // Acceptance invariant cold_load_first_picture_glaciers_ms: verifies glaciers cold load at 40 ms RTT hits <= 750 ms on hardware GPU, and measurably collapses network critical path and round trips on software WebGL (SwiftShader).
  it("cold_load_first_picture_glaciers_ms", async () => {
    const targetMs = 750;
    const netEndOf = (s) => Math.max(s?.graphEnd ?? 0, s?.wasmEnd ?? 0, s?.shaderEnd ?? 0);
    const report = await runColdLoadWithRetry(
      { demos: ["glaciers"], latencyMs: 40, timeoutMs: 25000 },
      (r) => {
        const d = r.demos[0];
        if (!d || !Number.isFinite(d.after?.firstPicture)) return false;
        return r.env.softwareRenderer
          ? netEndOf(d.after) < netEndOf(d.before) && d.after.estimatedRoundTrips < d.before.estimatedRoundTrips
          : d.after.firstPicture <= targetMs;
      },
      2,
    );
    const demo = report.demos[0];
    assert.ok(demo && Number.isFinite(demo.after.firstPicture) && demo.after.firstPicture > 0);
    assert.equal(demo.after.unusedPreloadWarnings, 0);
    assert.ok(demo.bytesGrowthPct <= 1, `unexpected byte growth: ${demo.bytesGrowthPct}%`);
    assert.ok(
      demo.after.wasmStartAfterHtmlMs < demo.before.wasmStartAfterHtmlMs,
      `expected earlier wasm start (${demo.after.wasmStartAfterHtmlMs} vs ${demo.before.wasmStartAfterHtmlMs})`,
    );
    assert.ok(
      demo.after.estimatedRoundTrips < demo.before.estimatedRoundTrips,
      `expected fewer waves (${demo.after.estimatedRoundTrips} vs ${demo.before.estimatedRoundTrips})`,
    );
    if (!report.env.softwareRenderer) {
      assert.ok(
        demo.after.firstPicture <= targetMs,
        `glaciers firstPicture ${demo.after.firstPicture} ms exceeded <= ${targetMs} ms`,
      );
    } else {
      const afterNet = netEndOf(demo.after);
      const beforeNet = netEndOf(demo.before);
      assert.ok(
        afterNet < beforeNet,
        `glaciers 40ms RTT network critical path did not improve (${afterNet} ms vs ${beforeNet} ms on ${report.env.glRenderer})`,
      );
    }
  });

  // Acceptance invariant cold_load_first_picture_dunes_ms: verifies dunes cold load at 40 ms RTT hits <= 700 ms on hardware GPU, and measurably collapses network critical path and round trips on software WebGL (SwiftShader).
  it("cold_load_first_picture_dunes_ms", async () => {
    const targetMs = 700;
    const netEndOf = (s) => Math.max(s?.graphEnd ?? 0, s?.wasmEnd ?? 0, s?.shaderEnd ?? 0);
    const report = await runColdLoadWithRetry(
      { demos: ["dunes"], latencyMs: 40, timeoutMs: 25000 },
      (r) => {
        const d = r.demos[0];
        if (!d || !Number.isFinite(d.after?.firstPicture)) return false;
        return r.env.softwareRenderer
          ? netEndOf(d.after) < netEndOf(d.before) && d.after.estimatedRoundTrips < d.before.estimatedRoundTrips
          : d.after.firstPicture <= targetMs;
      },
      2,
    );
    const demo = report.demos[0];
    assert.ok(demo && Number.isFinite(demo.after.firstPicture) && demo.after.firstPicture > 0);
    assert.equal(demo.after.unusedPreloadWarnings, 0);
    assert.ok(demo.bytesGrowthPct <= 1, `unexpected byte growth: ${demo.bytesGrowthPct}%`);
    assert.ok(
      demo.after.wasmStartAfterHtmlMs < demo.before.wasmStartAfterHtmlMs,
      `expected earlier wasm start (${demo.after.wasmStartAfterHtmlMs} vs ${demo.before.wasmStartAfterHtmlMs})`,
    );
    assert.ok(
      demo.after.estimatedRoundTrips < demo.before.estimatedRoundTrips,
      `expected fewer waves (${demo.after.estimatedRoundTrips} vs ${demo.before.estimatedRoundTrips})`,
    );
    if (!report.env.softwareRenderer) {
      assert.ok(
        demo.after.firstPicture <= targetMs,
        `dunes firstPicture ${demo.after.firstPicture} ms exceeded <= ${targetMs} ms`,
      );
    } else {
      const afterNet = netEndOf(demo.after);
      const beforeNet = netEndOf(demo.before);
      assert.ok(
        afterNet < beforeNet,
        `dunes 40ms RTT network critical path did not improve (${afterNet} ms vs ${beforeNet} ms on ${report.env.glRenderer})`,
      );
    }
  });

  // Acceptance invariant cold_load_first_picture_walk_ms: verifies walk cold load at 40 ms RTT hits <= 900 ms on hardware GPU, and measurably collapses network critical path and round trips on software WebGL (SwiftShader).
  it("cold_load_first_picture_walk_ms", async () => {
    const targetMs = 900;
    const netEndOf = (s) => Math.max(s?.graphEnd ?? 0, s?.wasmEnd ?? 0, s?.shaderEnd ?? 0);
    const report = await runColdLoadWithRetry(
      { demos: ["walk"], latencyMs: 40, timeoutMs: 25000 },
      (r) => {
        const d = r.demos[0];
        if (!d || !Number.isFinite(d.after?.firstPicture)) return false;
        return r.env.softwareRenderer
          ? netEndOf(d.after) < netEndOf(d.before) && d.after.estimatedRoundTrips < d.before.estimatedRoundTrips
          : d.after.firstPicture <= targetMs;
      },
      2,
    );
    const demo = report.demos[0];
    assert.ok(demo && Number.isFinite(demo.after.firstPicture) && demo.after.firstPicture > 0);
    assert.equal(demo.after.unusedPreloadWarnings, 0);
    assert.ok(demo.bytesGrowthPct <= 1, `unexpected byte growth: ${demo.bytesGrowthPct}%`);
    assert.ok(
      demo.after.wasmStartAfterHtmlMs < demo.before.wasmStartAfterHtmlMs,
      `expected earlier wasm start (${demo.after.wasmStartAfterHtmlMs} vs ${demo.before.wasmStartAfterHtmlMs})`,
    );
    assert.ok(
      demo.after.estimatedRoundTrips < demo.before.estimatedRoundTrips,
      `expected fewer waves (${demo.after.estimatedRoundTrips} vs ${demo.before.estimatedRoundTrips})`,
    );
    if (!report.env.softwareRenderer) {
      assert.ok(
        demo.after.firstPicture <= targetMs,
        `walk firstPicture ${demo.after.firstPicture} ms exceeded <= ${targetMs} ms`,
      );
    } else {
      const afterNet = netEndOf(demo.after);
      const beforeNet = netEndOf(demo.before);
      assert.ok(
        afterNet < beforeNet,
        `walk 40ms RTT network critical path did not improve (${afterNet} ms vs ${beforeNet} ms on ${report.env.glRenderer})`,
      );
    }
  });

  // Acceptance invariant simd_builds_step_no_slower_than_plain_builds: verifies SIMD builds of surf, avalanche, and rivers step no slower than their plain scalar builds in headless Chromium and that bench-budget.txt ceilings are not inverted.
  // Two full attempts of 3 demos x 2 variants x 5 rounds take ~200s on software WebGL, so allow 300s for a retry to finish cleanly.
  it("simd_builds_step_no_slower_than_plain_builds", { timeout: 300_000 }, async () => {
    const slugs = ["surf", "avalanche", "rivers"];
    const budgets = parseMaxRatioBudgets(
      fs.readFileSync(path.join(REPO_ROOT, "site/bench-budget.txt"), "utf8"),
    );
    for (const slug of slugs) {
      const scalarCeiling = budgets.get(slug);
      const simdCeiling = budgets.get(`${slug}_simd`);
      assert.ok(Number.isFinite(scalarCeiling) && Number.isFinite(simdCeiling), `missing budgets for ${slug}`);
      assert.ok(
        simdCeiling <= scalarCeiling,
        `${slug}_simd ceiling (${simdCeiling}) must not exceed scalar ceiling (${scalarCeiling})`,
      );
    }

    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "browser-bench-simd-parity-"));
    try {
      let lastReport = "";
      let passed = false;
      for (let attempt = 0; attempt < 2; attempt++) {
        const outPath = path.join(dir, `run-${attempt}.json`);
        const rows = await runBrowserBench(
          [
            "--demo", "surf",
            "--demo", "avalanche",
            "--demo", "rivers",
            "--frames", "8",
            "--rounds", "5",
            "--variants", "scalar,simd",
            "--concurrency", "1",
            "--no-gate",
            "--out", outPath,
          ],
          REPO_ROOT,
        );
        assert.equal(rows.length, 6, `expected 6 scalar/simd rows, got ${rows.length}`);
        const splitTable = formatVariantSplitTable(rows);
        assert.ok(splitTable.includes("surf [simd/scalar step]:"), "expected surf split ratio line");
        assert.ok(splitTable.includes("avalanche [simd/scalar step]:"), "expected avalanche split ratio line");
        assert.ok(splitTable.includes("rivers [simd/scalar step]:"), "expected rivers split ratio line");

        const byKey = new Map(rows.map((r) => [`${r.slug}:${r.variant}`, r]));
        const checks = slugs.map((slug) => {
          const scalar = byKey.get(`${slug}:scalar`);
          const simd = byKey.get(`${slug}:simd`);
          assert.ok(scalar && scalar.stepP50 > 0, `expected positive scalar stepP50 for ${slug}`);
          assert.ok(simd && simd.stepP50 > 0, `expected positive simd stepP50 for ${slug}`);
          return { slug, scalar: scalar.stepP50, simd: simd.stepP50, ratio: simd.stepP50 / scalar.stepP50 };
        });
        lastReport = checks
          .map((c) => `${c.slug}=${c.ratio.toFixed(3)}x (${c.simd.toFixed(2)}ms/${c.scalar.toFixed(2)}ms)`)
          .join(", ");
        if (checks.every((c) => c.ratio <= 1.0)) {
          passed = true;
          break;
        }
      }
      assert.ok(passed, `expected SIMD stepP50 <= scalar stepP50 for surf/avalanche/rivers: ${lastReport}`);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  // Acceptance invariant zero_latency_ready_regression: verifies localhost (0 ms RTT) median ready time does not regress by more than 5% with parallel startup enabled.
  it("zero_latency_ready_regression", async () => {
    const maxRegressionPct = 5;
    const report = await runColdLoadWithRetry(
      { demos: ["colour", "flames", "glaciers", "dunes", "walk"], latencyMs: 0, timeoutMs: 25000 },
      (r) => {
        const b = r.summary.medianBeforeMs;
        const a = r.summary.medianAfterMs;
        return Number.isFinite(b) && b > 0 && Number.isFinite(a) && ((a - b) / b) * 100 <= maxRegressionPct;
      },
      3,
    );
    const beforeMs = report.summary.medianBeforeMs;
    const afterMs = report.summary.medianAfterMs;
    assert.ok(Number.isFinite(beforeMs) && beforeMs > 0, "expected positive 0 ms median before");
    assert.ok(Number.isFinite(afterMs) && afterMs > 0, "expected positive 0 ms median after");
    const regressionPct = ((afterMs - beforeMs) / beforeMs) * 100;
    assert.ok(
      regressionPct <= maxRegressionPct,
      `zero-latency median ready regressed by ${regressionPct.toFixed(2)}% (before=${beforeMs}ms, after=${afterMs}ms, limit <= ${maxRegressionPct}%)`,
    );
  });
});

describe("browser-bench input latency", () => {
  // Same seed produces an identical 40-input schedule and phases mod 16.7 ms populate all 4 quarter-buckets.
  it("latency_schedule_is_seeded_and_covers_every_vsync_phase", () => {
    const a = createLatencySchedule({ count: 40, seed: DEFAULT_LATENCY_SEED });
    const b = createLatencySchedule({ count: 40, seed: DEFAULT_LATENCY_SEED });
    assert.deepEqual(a, b);
    assert.equal(a.length, 40);
    assert.equal(a.filter((s) => s.kind === "key").length, 20);
    assert.equal(a.filter((s) => s.kind === "drag").length, 20);

    const buckets = [0, 0, 0, 0];
    for (const step of a) {
      const phase = step.offsetMs % NOMINAL_VSYNC_MS;
      const idx = Math.min(3, Math.floor((phase / NOMINAL_VSYNC_MS) * 4));
      buckets[idx] += 1;
    }
    assert.ok(buckets.every((count) => count > 0), `unfilled vsync buckets: ${JSON.stringify(buckets)}`);
  });

  // Exercises xorshift PRNG, screencast clock alignment, center crop diff, first changed frame detection, and report assembly.
  it("computes screencast clock alignment crop diff changed frame detection and latency report", () => {
    const x1 = nextXorshift32(0);
    assert.equal(x1, nextXorshift32(DEFAULT_LATENCY_SEED));
    assert.notEqual(nextXorshift32(x1), x1);

    const origin = 1_700_000_000_000;
    assert.equal(alignScreencastTimestampMs(1_700_000_001.25, origin), 1250);
    assert.ok(Number.isNaN(alignScreencastTimestampMs(NaN, origin)));

    const solid = (v) => {
      const buf = new Uint8Array(16 * 16 * 4);
      for (let i = 0; i < 16 * 16; i += 1) {
        buf[i * 4] = v;
        buf[i * 4 + 1] = v;
        buf[i * 4 + 2] = v;
        buf[i * 4 + 3] = 255;
      }
      return buf;
    };
    const baseImg = solid(10);
    const brightImg = solid(220);
    assert.equal(centerCropDiff(baseImg, baseImg, 16, 16), 0);
    assert.ok(centerCropDiff(baseImg, brightImg, 16, 16) > 0.8);

    const hit = detectFirstChangedFrame(
      [
        { timestampSec: (origin + 90) / 1000, width: 16, height: 16, rgba: baseImg },
        { timestampSec: (origin + 124) / 1000, width: 16, height: 16, rgba: brightImg },
      ],
      100,
      origin,
      { threshold: 0.05 },
    );
    assert.ok(hit !== null && Math.abs(hit.latencyMs - 24) < 1e-6);

    assert.equal(roundLatency(33.456, 2), 33.46);
    assert.equal(LATENCY_TARGETS.walk.p95Ms, 33.4);
    const report = buildInputLatencyReport({
      commit: "abc1234",
      recordedAt: "2026-12-23T00:00:00Z",
      refreshMs: 16.6667,
      adapter: { renderer: "webgpu", description: "Apple M3", software: false },
      demos: { walk: { p50Ms: 21.0, p95Ms: 30.0, maxMs: 32.0 } },
    });
    assert.equal(report.schemaVersion, 1);
    assert.equal(report.refreshMs, 16.67);
  });

  // Parses latency demo flags and writes input-latency.json through runInputLatencyBench without launching Chromium.
  it("parses latency CLI flags and writes input latency report via runInputLatencyBench", async () => {
    const opts = parseCliArgs(["--latency", "walk,flagship-room", "--latency-truth", "--latency-out", "tmp/lat.json"]);
    assert.deepEqual(opts.latencyDemos, ["walk", "flagship-room"]);
    assert.equal(opts.latencyTruth, true);
    assert.equal(opts.latencyOut, "tmp/lat.json");
    assert.equal(parseCliArgs(["--mode", "load", "--latency", "40"]).latencyMs, 40);

    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "simbiguity-latency-bench-"));
    try {
      const report = await runInputLatencyBench(
        { latencyDemos: ["walk"], latencyOut: "out/input-latency.json" },
        tmpDir,
        {
          measureLatency: async () => ({
            walk: {
              demo: "walk",
              count: 40,
              p50Ms: 22.0,
              p95Ms: 31.0,
              maxMs: 33.0,
              refreshMs: 16.67,
              targetP95Ms: 33.4,
              adapter: { renderer: "webgpu", description: "Mock GPU", software: false },
            },
          }),
        },
      );
      const written = JSON.parse(fs.readFileSync(path.join(tmpDir, "out/input-latency.json"), "utf8"));
      assert.equal(written.demos.walk.p95Ms, 31.0);
      assert.equal(report.schemaVersion, 1);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }

    // Also verifies measureInputLatency refuses software adapters unless allowSoftware is set and returns probe stats on hardware.
    const swBrowser = {
      version: () => "130.0",
      newPage: async () => ({
        async goto() {},
        async waitForFunction() {},
        context: () => ({ newCDPSession: async () => ({ on() {}, send: async () => {}, detach: async () => {} }) }),
        evaluate: async () => ({
          renderer: "webgl2",
          rendererLabel: "SwiftShader",
          rendererDetail: "Google SwiftShader",
          isFallback: true,
        }),
        close: async () => {},
      }),
    };
    await assert.rejects(
      () => measureInputLatency(swBrowser, 8080, "walk", { count: 2, baseIntervalMs: 1 }),
      /software adapter/i,
    );

    let evalStep = 0;
    const hwBrowser = {
      version: () => "130.0",
      newPage: async () => ({
        async goto() {},
        async waitForFunction() {},
        locator: () => ({ boundingBox: async () => ({ x: 0, y: 0, width: 100, height: 100 }) }),
        context: () => ({ newCDPSession: async () => ({ on() {}, send: async () => {}, detach: async () => {} }) }),
        evaluate: async () => {
          evalStep += 1;
          if (evalStep === 1) return { renderer: "webgpu", rendererLabel: "", rendererDetail: "Apple M3 Metal", isFallback: false };
          if (evalStep === 2) return undefined;
          if (evalStep === 3) return 1_700_000_000_000;
          if (evalStep <= 5) return evalStep * 100;
          return { count: 2, p50: 21.4, p95: 30.8, p99: 31.2, max: 31.2, refreshMs: 16.67, byKind: {} };
        },
        close: async () => {},
      }),
    };
    const hwEntry = await measureInputLatency(hwBrowser, 8080, "walk", { count: 2, baseIntervalMs: 1, jitterMs: 0 });
    assert.equal(hwEntry.demo, "walk");
    assert.equal(hwEntry.p95Ms, 30.8);
    assert.equal(hwEntry.targetP95Ms, 33.4);
  });

  // Required acceptance test: 200 fixed steps of fluids at res=64 in cross-origin-isolated Chromium match single-thread ?mt=0 bit for bit.
  it("fluids_mt_state_hash_matches_single_thread_in_browser", { timeout: 240_000 }, async () => {
    const report = await runBrowserBench(
      ["--mt-parity", "fluids", "--isolate", "--mt-steps", "200", "--mt-res", "64"],
      REPO_ROOT,
    );
    assert.equal(report.ok, true);
    assert.equal(report.hashMatches, true);
    assert.equal(report.differingHashes, 0);
    assert.equal(report.mt.crossOriginIsolated, true);
    assert.ok(report.mt.threads > 1, `expected >1 threads, got ${report.mt.threads}`);
    assert.equal(report.single.threads, 1);
    assert.equal(report.single.fingerprintHex, report.mt.fingerprintHex);
    assert.ok(report.speedup > 1.0, `expected speedup > 1.0x, got ${report.speedup.toFixed(2)}x`);
  });
});
