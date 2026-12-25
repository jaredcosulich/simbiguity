// Pure Flagship Period Room scorecard document assembly, realism-board
// joining, and software-adapter detection.

import { SCORECARD_TARGETS, evaluateScorecardAxes } from "./scorecard-axes.js";

export { SCORECARD_TARGETS, evaluateScorecardAxes };

const SOFTWARE_ADAPTER_RE = /swiftshader|llvmpipe|software|warp|subzero|fallback/i;

function round(n, decimals = 3) {
  if (typeof n !== "number" || !Number.isFinite(n)) return null;
  const f = 10 ** decimals;
  return Math.round(n * f) / f;
}

/** Reports whether an adapter description or label indicates a software rasteriser. */
export function isSoftwareAdapterDescription(description = "", rendererLabel = "", isFallback = false) {
  if (isFallback) return true;
  const joined = `${description || ""} ${rendererLabel || ""}`.trim();
  return SOFTWARE_ADAPTER_RE.test(joined);
}

/** Parses `flagship-room flip <max>` from `site/realism-floor.txt`, or `null` if absent. */
export function parseFlagshipRealismFloor(text) {
  if (typeof text !== "string") return null;
  for (const rawLine of text.split(/\r?\n/)) {
    const trimmed = rawLine.trim();
    if (!trimmed || trimmed.startsWith("#")) continue;
    const parts = trimmed.split(/\s+/);
    if (parts[0] === "flagship-room" && parts[1] === "flip" && parts.length >= 3) {
      const value = Number(parts[2]);
      if (Number.isFinite(value) && value > 0) return value;
    }
  }
  return null;
}

/** Extracts the `flagship-room` realism entry from a status `report.json` payload. */
export function extractFlagshipRealism(report) {
  if (!report || !Array.isArray(report.realism)) return null;
  const entry = report.realism.find((e) => e && e.slug === "flagship-room" && Number.isFinite(e.flip));
  if (!entry) return null;
  return {
    flip: round(entry.flip, 4),
    floorFlip: Number.isFinite(entry.floorFlip) ? round(entry.floorFlip, 4) : null,
    passed: Boolean(entry.passed),
    commit: typeof report.commit === "string" ? report.commit : null,
    source: "realism-board",
  };
}

/** Maximum permitted idle p95 ratio for wear-on vs `?wear=0` in the same session. */
export const WEAR_IDLE_P95_MAX_RATIO = 1.03;

/**
 * Summarises same-session idle frame p95 measurements with lived-in wear
 * enabled (default) vs disabled (`?wear=0`) for both `house` and `flagship-room`.
 */
export function summarizeWearIdleBench({
  houseWearOnP95Ms = null,
  houseWearOffP95Ms = null,
  flagshipWearOnP95Ms = null,
  flagshipWearOffP95Ms = null,
} = {}) {
  const ratio = (onMs, offMs) => (
    typeof onMs === "number" && Number.isFinite(onMs) && onMs >= 0
    && typeof offMs === "number" && Number.isFinite(offMs) && offMs > 0
      ? round(onMs / offMs, 4)
      : null
  );
  const houseRatio = ratio(houseWearOnP95Ms, houseWearOffP95Ms);
  const flagshipRatio = ratio(flagshipWearOnP95Ms, flagshipWearOffP95Ms);
  return {
    house: {
      wearOnP95Ms: round(houseWearOnP95Ms, 2),
      wearOffP95Ms: round(houseWearOffP95Ms, 2),
      ratio: houseRatio,
      targetMaxRatio: WEAR_IDLE_P95_MAX_RATIO,
      passed: houseRatio !== null ? houseRatio <= WEAR_IDLE_P95_MAX_RATIO : null,
    },
    flagship: {
      wearOnP95Ms: round(flagshipWearOnP95Ms, 2),
      wearOffP95Ms: round(flagshipWearOffP95Ms, 2),
      ratio: flagshipRatio,
      targetMaxRatio: WEAR_IDLE_P95_MAX_RATIO,
      passed: flagshipRatio !== null ? flagshipRatio <= WEAR_IDLE_P95_MAX_RATIO : null,
    },
  };
}

/** Builds a canonical `site/status/flagship-scorecard.json` document with bounded history. */
export function buildFlagshipScorecard({
  commit = null,
  recordedAt = new Date().toISOString(),
  adapter,
  config,
  load,
  usability,
  realism,
  picture = null,
  wearIdle = null,
  baseline = null,
  previousHistory = [],
  historyLimit = 10,
  slowMs = 0,
}) {
  const evalResult = evaluateScorecardAxes({ load, usability, realism, picture, baseline, slowMs });
  const loadAxis = {
    timeToFirstPictureMs: round(load?.timeToFirstPictureMs, 1),
    timeToFirstPictureS: round(load?.timeToFirstPictureS, 3),
    timeToReadyMs: round(load?.timeToReadyMs, 1),
    timeToReadyS: round(load?.timeToReadyS, 3),
    targetFirstPictureS: SCORECARD_TARGETS.firstPictureS,
    status: evalResult.loadStatus,
    note: load?.note ?? null,
  };
  const usabilityAxis = {
    walkFrameP50Ms: round(usability?.walkFrameP50Ms, 2),
    walkFrameP95Ms: round(usability?.walkFrameP95Ms, 2),
    walkFrameP99Ms: round(usability?.walkFrameP99Ms, 2),
    maxHitchMs: round(usability?.maxHitchMs, 2),
    walkFps: round(usability?.walkFps, 1),
    walkRenderScaleP50: round(usability?.walkRenderScaleP50, 3),
    walkRenderScaleMin: round(usability?.walkRenderScaleMin, 3),
    pageFrameMs: round(usability?.pageFrameMs, 2),
    sampleCount: usability?.sampleCount ?? 0,
    targetP95Ms: SCORECARD_TARGETS.walkFrameP95Ms,
    governorPeakRung: usability?.governorPeakRung ?? "full",
    governorStillRung: usability?.governorStillRung ?? "full",
    rtGiRestoredWhenStill: Boolean(usability?.rtGiRestoredWhenStill),
    ...(usability?.giGpuP50Ms != null ? { giGpuP50Ms: round(usability.giGpuP50Ms, 2) } : {}),
    ...(usability?.giGpuP95Ms != null ? { giGpuP95Ms: round(usability.giGpuP95Ms, 2) } : {}),
    ...(usability?.giPerPassMs ? { giPerPassMs: usability.giPerPassMs } : {}),
    ...(usability?.stillGiGpuMs != null ? { stillGiGpuMs: round(usability.stillGiGpuMs, 2) } : {}),
    ...(usability?.stillGiPerPassMs ? { stillGiPerPassMs: usability.stillGiPerPassMs } : {}),
    ...(usability?.walkSpeckleFraction != null
      ? { walkSpeckleFraction: round(usability.walkSpeckleFraction, 6) }
      : {}),
    probesReference: usability?.probesReference ?? null,
    status: evalResult.usabilityStatus,
    note: usability?.note ?? null,
  };
  const realismAxis = {
    flip: round(realism?.flip, 4),
    floorFlip: round(realism?.floorFlip, 4),
    targetFlip: SCORECARD_TARGETS.stillRealismFlip,
    stillConverged: realism?.stillConverged ?? true,
    source: realism?.source ?? "realism-floor",
    commit: realism?.commit ?? commit,
    status: evalResult.realismStatus,
    note: realism?.note ?? null,
  };
  const pictureAxis = {
    frameCount: picture?.frameCount ?? 0,
    blackFrameCount: Number.isFinite(picture?.blackFrameCount) ? Math.round(picture.blackFrameCount) : null,
    frozenFrameCount: Number.isFinite(picture?.frozenFrameCount) ? Math.round(picture.frozenFrameCount) : null,
    minMeanLuminance: round(picture?.minMeanLuminance, 4),
    stillSharpness: round(picture?.stillSharpness, 6),
    walkSharpness: round(picture?.walkSharpness, 6),
    sharpnessRatio: round(picture?.sharpnessRatio, 3),
    maxSpeckleFraction: round(picture?.maxSpeckleFraction, 5),
    uncapturedErrorCount: Number.isFinite(picture?.uncapturedErrorCount)
      ? Math.round(picture.uncapturedErrorCount)
      : null,
    targetBlackFrames: SCORECARD_TARGETS.pictureMaxBlackFrames,
    targetFrozenFrames: SCORECARD_TARGETS.pictureMaxFrozenFrames,
    targetMinSharpnessRatio: SCORECARD_TARGETS.pictureMinSharpnessRatio,
    targetMaxSpeckleFraction: SCORECARD_TARGETS.pictureMaxSpeckleFraction,
    targetUncapturedErrors: SCORECARD_TARGETS.pictureMaxUncapturedErrors,
    phases: Array.isArray(picture?.phases) ? [...picture.phases] : [],
    status: evalResult.pictureStatus,
    note: picture?.note ?? null,
  };

  const snap = {
    commit,
    recordedAt,
    timeToFirstPictureS: loadAxis.timeToFirstPictureS,
    timeToReadyS: loadAxis.timeToReadyS,
    walkFrameP50Ms: usabilityAxis.walkFrameP50Ms,
    walkFrameP95Ms: usabilityAxis.walkFrameP95Ms,
    flip: realismAxis.flip,
    blackFrameCount: pictureAxis.blackFrameCount,
    sharpnessRatio: pictureAxis.sharpnessRatio,
    verdict: evalResult.verdict,
  };
  const cap = Math.max(1, historyLimit);
  const history = [...(Array.isArray(previousHistory) ? previousHistory : []), snap].slice(-cap);

  return {
    schemaVersion: 1,
    demo: "flagship-room",
    commit,
    recordedAt,
    adapter: {
      renderer: adapter?.renderer ?? "unknown",
      description: adapter?.description ?? "unknown",
      software: Boolean(adapter?.software),
      machine: adapter?.machine ?? "",
      browser: adapter?.browser ?? "",
    },
    config: {
      viewport: config?.viewport ?? { width: 1440, height: 900, dpr: 2 },
      walkSeconds: config?.walkSeconds ?? 10,
      breezeOn: config?.breezeOn ?? true,
      query: config?.query ?? "",
      slowMs: slowMs > 0 ? slowMs : 0,
    },
    axes: {
      load: loadAxis,
      usability: usabilityAxis,
      realism: realismAxis,
      picture: pictureAxis,
    },
    ...(wearIdle ? { wearIdle: summarizeWearIdleBench(wearIdle) } : {}),
    verdict: evalResult.verdict,
    regressions: evalResult.regressions,
    history,
  };
}
