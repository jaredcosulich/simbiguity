// Pure pixel, readout, interaction-spec, and report-building metrics for the
// real-GPU per-demo health sweep (`scripts/browser-bench/demo-health.js`).

import { WALK_VIEWPORT } from "./walk.js";

/** Default thresholds for the per-demo health sweep. */
export const DEMO_HEALTH_THRESHOLDS = Object.freeze({
  blankMinLuminanceVariance: 1e-4,
  blackMeanLuminance: 0.05,
  frozenMaxMeanAbsDiff: 0.0005,
  speckleMaxFraction: 0.02,
  interactionP95AdvisoryMs: 33,
  interactionSeconds: 3,
});

function round(n, decimals = 2) {
  if (typeof n !== "number" || !Number.isFinite(n)) return null;
  const f = 10 ** decimals;
  return Math.round(n * f) / f;
}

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

function classifyDemoEntry(entry, thresholds) {
  if (entry.skipped) {
    return {
      status: "skipped",
      issues: [entry.skipReason || "skipped: no adapter"],
    };
  }
  const issues = [];
  const p95Target =
    thresholds.interactionP95AdvisoryMs ?? DEMO_HEALTH_THRESHOLDS.interactionP95AdvisoryMs;

  if (!entry.ready) {
    issues.push("never signaled document.body.dataset.ready");
  }
  if (entry.error) {
    issues.push(entry.error);
  }
  if (entry.picture) {
    if (entry.picture.frameCount === 0) {
      issues.push("no visual canvas captured");
    }
    if (entry.picture.blankFrameCount > 0) {
      issues.push(`${entry.picture.blankFrameCount} blank frame(s) (near-zero variance)`);
    }
    if (entry.picture.blackFrameCount > 0) {
      issues.push(`${entry.picture.blackFrameCount} black frame(s) (luminance < 5%)`);
    }
    if (entry.picture.uncapturedErrorCount > 0) {
      issues.push(`${entry.picture.uncapturedErrorCount} WebGPU uncapturederror(s)`);
    }
  }
  if (Array.isArray(entry.brokenReadouts) && entry.brokenReadouts.length > 0) {
    const tokens = [...new Set(entry.brokenReadouts.map((b) => b.token))].join(", ");
    issues.push(`broken readout (${tokens})`);
  }

  if (issues.length > 0) {
    return { status: "fail", issues };
  }
  if (
    typeof entry.interactionP95Ms === "number" &&
    Number.isFinite(entry.interactionP95Ms) &&
    entry.interactionP95Ms > p95Target
  ) {
    return {
      status: "advisory",
      issues: [`interaction p95 ${entry.interactionP95Ms.toFixed(1)} ms > ${p95Target} ms advisory`],
    };
  }
  return { status: "pass", issues: [] };
}

function normalizeDemoEntry(raw, thresholds) {
  const picture = raw.picture ?? {
    frameCount: 0,
    blankFrameCount: 0,
    blackFrameCount: 0,
    frozenFrameCount: 0,
    minMeanLuminance: null,
    minLuminanceVariance: null,
    maxSpeckleFraction: null,
    uncapturedErrorCount: 0,
    ok: false,
  };
  const brokenReadouts = Array.isArray(raw.brokenReadouts) ? raw.brokenReadouts : [];
  const loadMs = round(raw.loadMs, 1);
  const interactionP50Ms = round(raw.interactionP50Ms, 2);
  const interactionP95Ms = round(raw.interactionP95Ms, 2);
  const interactionP99Ms = round(raw.interactionP99Ms, 2);
  const interactionMaxMs = round(raw.interactionMaxMs, 2);
  const interactionFps =
    typeof raw.interactionFps === "number" && Number.isFinite(raw.interactionFps)
      ? round(raw.interactionFps, 1)
      : interactionP50Ms && interactionP50Ms > 0
        ? round(1000 / interactionP50Ms, 1)
        : null;

  const base = {
    slug: raw.slug,
    title: raw.title || raw.slug,
    interaction: raw.interaction || "orbit",
    skipped: Boolean(raw.skipped),
    skipReason: raw.skipReason ?? null,
    ready: Boolean(raw.ready),
    loadMs,
    loadS: loadMs !== null ? round(loadMs / 1000, 3) : null,
    interactionP50Ms,
    interactionP95Ms,
    interactionP99Ms,
    interactionMaxMs,
    interactionFps,
    sampleCount: Number.isFinite(raw.sampleCount) ? Math.round(raw.sampleCount) : 0,
    pageFrameMs: round(raw.pageFrameMs, 2),
    pageStepMs: round(raw.pageStepMs, 2),
    picture,
    brokenReadouts,
    error: raw.error ?? null,
  };
  const { status, issues } = classifyDemoEntry(base, thresholds);
  return { ...base, status, issues };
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

  let readyCount = 0;
  let skippedCount = 0;
  let demosWithoutReadySignal = 0;
  let blankCanvasCount = 0;
  let blackCanvasCount = 0;
  let brokenReadoutCount = 0;
  let overBudgetCount = 0;
  let worstInteractionP95Ms = null;
  let worstInteractionSlug = null;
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

  const verdict =
    regressions.length > 0
      ? "fail"
      : worstInteractionP95Ms !== null && worstInteractionP95Ms > p95AdvisoryMs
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
      slowestLoadS: round(slowestLoadS, 2),
      slowestLoadSlug,
      targetDemosWithoutReadySignal: 0,
      advisoryInteractionP95Ms: p95AdvisoryMs,
    },
    verdict,
    regressions,
    demos: normalized,
  };
}
