// Pure readout, interaction-spec, and report-building metrics for the
// real-GPU per-demo health sweep (`scripts/browser-bench/demo-health.js`).

import {
  DEMO_HEALTH_THRESHOLDS,
  classifyDemoEntry,
  computeHitchRatio,
  countLongFrames,
  normalizeDemoEntry,
  resolveLongFrameCount,
  round,
} from "./demo-health-entry.js";
import { WALK_VIEWPORT } from "./walk.js";

export {
  DEMO_HEALTH_THRESHOLDS,
  classifyDemoEntry,
  computeHitchRatio,
  countLongFrames,
  normalizeDemoEntry,
  resolveLongFrameCount,
};

/** Parses a manifest `interaction` string (`orbit`, `walk`, `slider:<id>`, `click:<selector>`). */
export function parseInteractionSpec(spec) {
  const raw = typeof spec === "string" ? spec.trim() : "";
  if (!raw || raw === "orbit") return { type: "orbit", raw: "orbit" };
  if (raw === "walk") return { type: "walk", raw: "walk" };
  if (raw.startsWith("slider:")) {
    const id = raw.slice("slider:".length).trim();
    if (id) return { type: "slider", id, raw };
  }
  if (raw.startsWith("click:")) {
    const selector = raw.slice("click:".length).trim();
    if (selector) return { type: "click", selector, raw };
  }
  return { type: "orbit", raw: raw || "orbit" };
}

/** Extracts a numeric millisecond reading from a demo's own frame/step readout text. */
export function parseDemoReadoutMs(text) {
  if (typeof text !== "string") return null;
  const m = text.match(/(\d+(?:\.\d+)?)\s*ms\b/i);
  if (!m) return null;
  const val = Number(m[1]);
  return Number.isFinite(val) && val >= 0 ? val : null;
}

function summarizeNormalizedDemos(normalized, p95AdvisoryMs) {
  let readyCount = 0;
  let skippedCount = 0;
  let demosWithoutReadySignal = 0;
  let blankCanvasCount = 0;
  let blackCanvasCount = 0;
  let brokenReadoutCount = 0;
  let overBudgetCount = 0;
  let worstInteractionP95Ms = null;
  let worstInteractionSlug = null;
  let worstHitchRatio = null;
  let worstHitchSlug = null;
  let slowestLoadS = null;
  let slowestLoadSlug = null;
  const regressions = [];

  for (const d of normalized) {
    if (d.status === "skipped") {
      skippedCount += 1;
      continue;
    }
    if (d.ready) readyCount += 1;
    else demosWithoutReadySignal += 1;
    if ((d.picture?.blankFrameCount ?? 0) > 0) blankCanvasCount += 1;
    if ((d.picture?.blackFrameCount ?? 0) > 0) blackCanvasCount += 1;
    if (d.brokenReadouts.length > 0) brokenReadoutCount += 1;
    if (typeof d.interactionP95Ms === "number" && Number.isFinite(d.interactionP95Ms)) {
      if (d.interactionP95Ms > p95AdvisoryMs) overBudgetCount += 1;
      if (worstInteractionP95Ms === null || d.interactionP95Ms > worstInteractionP95Ms) {
        worstInteractionP95Ms = d.interactionP95Ms;
        worstInteractionSlug = d.slug;
      }
    }
    if (typeof d.hitchRatio === "number" && Number.isFinite(d.hitchRatio)) {
      if (worstHitchRatio === null || d.hitchRatio > worstHitchRatio) {
        worstHitchRatio = d.hitchRatio;
        worstHitchSlug = d.slug;
      }
    }
    if (typeof d.loadS === "number" && Number.isFinite(d.loadS)) {
      if (slowestLoadS === null || d.loadS > slowestLoadS) {
        slowestLoadS = d.loadS;
        slowestLoadSlug = d.slug;
      }
    }
    if (d.status === "fail") {
      regressions.push(`${d.slug}: ${d.issues.join("; ")}`);
    }
  }

  return {
    regressions,
    worstInteractionP95Ms,
    summary: {
      totalDemos: normalized.length,
      readyCount,
      skippedCount,
      demosWithoutReadySignal,
      blankCanvasCount,
      blackCanvasCount,
      brokenReadoutCount,
      overBudgetCount,
      worstInteractionP95Ms: round(worstInteractionP95Ms, 1),
      worstInteractionSlug,
      worstHitchRatio: round(worstHitchRatio, 2),
      worstHitchSlug,
      slowestLoadS: round(slowestLoadS, 2),
      slowestLoadSlug,
      targetDemosWithoutReadySignal: 0,
      advisoryInteractionP95Ms: p95AdvisoryMs,
    },
  };
}

/** Assembles the canonical `site/status/demo-health.json` document from per-demo measurements. */
export function buildDemoHealthReport({
  commit = null,
  recordedAt = new Date().toISOString(),
  adapter,
  gpuMode = null,
  config = {},
  demos = [],
  thresholds = DEMO_HEALTH_THRESHOLDS,
}) {
  const p95AdvisoryMs =
    thresholds.interactionP95AdvisoryMs ?? DEMO_HEALTH_THRESHOLDS.interactionP95AdvisoryMs;

  const normalized = demos.map((raw) => normalizeDemoEntry(raw, thresholds));
  const { summary, regressions, worstInteractionP95Ms } = summarizeNormalizedDemos(
    normalized,
    p95AdvisoryMs,
  );

  const hasAdvisory =
    (worstInteractionP95Ms !== null && worstInteractionP95Ms > p95AdvisoryMs) ||
    normalized.some((d) => d.status === "advisory");

  const verdict =
    regressions.length > 0
      ? "fail"
      : hasAdvisory
        ? "advisory"
        : "pass";

  const resolvedGpuMode = gpuMode || (adapter?.software ? "software" : "hardware");

  return {
    schemaVersion: 1,
    commit,
    recordedAt,
    gpuMode: resolvedGpuMode,
    diagnostic: resolvedGpuMode === "software",
    adapter: {
      renderer: adapter?.renderer ?? "unknown",
      description: adapter?.description ?? "unknown",
      software: Boolean(adapter?.software),
      machine: adapter?.machine ?? "",
      browser: adapter?.browser ?? "",
    },
    config: {
      viewport: config.viewport ?? { ...WALK_VIEWPORT },
      interactionSeconds: config.interactionSeconds ?? DEMO_HEALTH_THRESHOLDS.interactionSeconds,
      interactionP95AdvisoryMs: p95AdvisoryMs,
    },
    summary,
    verdict,
    regressions,
    demos: normalized,
  };
}

/**
 * Validates that an existing demo-health report can be merged with a live adapter.
 * Throws if the existing report or live adapter is malformed or their `adapter.software` flags differ.
 */
export function assertMergeCompatibleReport(existingReport, adapter) {
  if (!existingReport || typeof existingReport !== "object" || !Array.isArray(existingReport.demos)) {
    throw new Error("Cannot merge demo-health report: existing report is missing a demos array.");
  }
  if (!existingReport.adapter || typeof existingReport.adapter !== "object") {
    throw new Error("Cannot merge demo-health report: existing report is missing adapter metadata.");
  }
  if (!adapter || typeof adapter !== "object") {
    throw new Error("Cannot merge demo-health report: live adapter metadata is missing.");
  }
  const existingSoftware = Boolean(existingReport.adapter.software);
  const liveSoftware = Boolean(adapter.software);
  if (existingSoftware !== liveSoftware) {
    throw new Error(
      `Refusing to merge demo-health report: adapter software mismatch (existing software=${existingSoftware}, live software=${liveSoftware}).`,
    );
  }
}

function orderMergedDemoItems(existingDemos, measuredDemos, manifestSlugs) {
  const existingBySlug = new Map();
  for (const entry of existingDemos) {
    if (entry && typeof entry.slug === "string") {
      existingBySlug.set(entry.slug, entry);
    }
  }
  const measuredBySlug = new Map();
  for (const raw of measuredDemos) {
    if (raw && typeof raw.slug === "string") {
      measuredBySlug.set(raw.slug, raw);
    }
  }

  const orderedItems = [];
  const seen = new Set();
  const pushSlug = (slug) => {
    if (seen.has(slug)) return;
    if (measuredBySlug.has(slug)) {
      orderedItems.push({ entry: measuredBySlug.get(slug), measured: true });
      seen.add(slug);
    } else if (existingBySlug.has(slug)) {
      orderedItems.push({ entry: existingBySlug.get(slug), measured: false });
      seen.add(slug);
    }
  };

  if (Array.isArray(manifestSlugs)) {
    for (const slug of manifestSlugs) pushSlug(slug);
  }
  for (const entry of existingDemos) {
    if (entry && typeof entry.slug === "string") pushSlug(entry.slug);
  }
  for (const slug of measuredBySlug.keys()) pushSlug(slug);
  return orderedItems;
}

/**
 * Merges newly measured demo entries into an existing demo-health report in manifest order,
 * preserving unmeasured entries byte-for-byte and rebuilding summary/verdict/regressions
 * through `buildDemoHealthReport`.
 */
export function mergeDemoHealthReport(
  existingReport,
  {
    commit = null,
    recordedAt = new Date().toISOString(),
    adapter,
    gpuMode = null,
    config = {},
    measuredDemos = [],
    manifestSlugs = null,
    thresholds = DEMO_HEALTH_THRESHOLDS,
  },
) {
  assertMergeCompatibleReport(existingReport, adapter);
  const orderedItems = orderMergedDemoItems(existingReport.demos, measuredDemos, manifestSlugs);
  const report = buildDemoHealthReport({
    commit,
    recordedAt,
    adapter,
    gpuMode,
    config,
    demos: orderedItems.map((item) => item.entry),
    thresholds,
  });
  report.demos = orderedItems.map((item, idx) =>
    item.measured ? report.demos[idx] : structuredClone(item.entry),
  );
  return report;
}
