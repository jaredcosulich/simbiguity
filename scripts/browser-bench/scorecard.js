// Pure Flagship Period Room scorecard evaluation, realism-board joining,
// software-adapter detection, and regression checking.

const SOFTWARE_ADAPTER_RE = /swiftshader|llvmpipe|software|warp|subzero|fallback/i;

/** Advisory/target scorecard thresholds and cross-build regression tolerances. */
export const SCORECARD_TARGETS = Object.freeze({
  firstPictureS: 2.5,
  walkFrameP95Ms: 16.7,
  stillRealismFlip: 0.05,
  loadRegressionFactor: 1.25,
  loadRegressionMinDeltaS: 0.5,
  usabilityRegressionFactor: 1.25,
  usabilityRegressionMinDeltaMs: 3.0,
  realismRegressionDelta: 0.01,
});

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

function checkLoadAxis(load, baselineLoad, regressions) {
  const fpS = load?.timeToFirstPictureS;
  const readyS = load?.timeToReadyS;
  if (baselineLoad) {
    const baseFp = baselineLoad.timeToFirstPictureS;
    if (
      Number.isFinite(fpS) &&
      Number.isFinite(baseFp) &&
      fpS > Math.max(baseFp * SCORECARD_TARGETS.loadRegressionFactor, baseFp + SCORECARD_TARGETS.loadRegressionMinDeltaS)
    ) {
      regressions.push(
        `Load regression: time to first picture ${fpS.toFixed(2)}s exceeded baseline ${baseFp.toFixed(2)}s`,
      );
      return "regression";
    }
    const baseReady = baselineLoad.timeToReadyS;
    if (
      Number.isFinite(readyS) &&
      Number.isFinite(baseReady) &&
      readyS > Math.max(baseReady * SCORECARD_TARGETS.loadRegressionFactor, baseReady + 1.0)
    ) {
      regressions.push(
        `Load regression: time to ready ${readyS.toFixed(2)}s exceeded baseline ${baseReady.toFixed(2)}s`,
      );
      return "regression";
    }
  }
  if (Number.isFinite(fpS) && fpS <= SCORECARD_TARGETS.firstPictureS) return "pass";
  return "advisory";
}

function checkUsabilityAxis(usability, baselineUsability, slowMs, regressions) {
  if (!usability) return "advisory";
  const p95 = usability.walkFrameP95Ms;
  const pageMs = usability.pageFrameMs;

  if (baselineUsability) {
    const baseP95 = baselineUsability.walkFrameP95Ms;
    if (
      Number.isFinite(p95) &&
      Number.isFinite(baseP95) &&
      p95 > Math.max(baseP95 * SCORECARD_TARGETS.usabilityRegressionFactor, baseP95 + SCORECARD_TARGETS.usabilityRegressionMinDeltaMs)
    ) {
      regressions.push(
        `Usability regression: walk frame p95 ${p95.toFixed(1)} ms exceeded baseline ${baseP95.toFixed(1)} ms`,
      );
      return "regression";
    }
    const basePage = baselineUsability.pageFrameMs;
    if (
      Number.isFinite(pageMs) &&
      Number.isFinite(basePage) &&
      pageMs > Math.max(basePage * SCORECARD_TARGETS.usabilityRegressionFactor, basePage + 5.0)
    ) {
      regressions.push(
        `Usability regression: page frame readout ${pageMs.toFixed(1)} ms exceeded baseline ${basePage.toFixed(1)} ms`,
      );
      return "regression";
    }
  }

  if (slowMs > 0 && Number.isFinite(p95) && p95 > SCORECARD_TARGETS.walkFrameP95Ms) {
    regressions.push(
      `Usability regression: slowed build (+${slowMs} ms/frame) walk frame p95 ${p95.toFixed(1)} ms exceeded ${SCORECARD_TARGETS.walkFrameP95Ms} ms target`,
    );
    return "regression";
  }

  if (Number.isFinite(p95) && p95 <= SCORECARD_TARGETS.walkFrameP95Ms) return "pass";
  return "advisory";
}

function checkRealismAxis(realism, baselineRealism, regressions) {
  const flip = realism?.flip;
  const floor = realism?.floorFlip;
  if (Number.isFinite(flip) && Number.isFinite(floor) && flip > floor) {
    regressions.push(
      `Realism regression: FLIP ${flip.toFixed(4)} exceeded realism floor ${floor.toFixed(4)}`,
    );
    return "regression";
  }
  if (
    baselineRealism &&
    Number.isFinite(flip) &&
    Number.isFinite(baselineRealism.flip) &&
    flip > baselineRealism.flip + SCORECARD_TARGETS.realismRegressionDelta
  ) {
    regressions.push(
      `Realism regression: FLIP ${flip.toFixed(4)} regressed past baseline ${baselineRealism.flip.toFixed(4)} (+${SCORECARD_TARGETS.realismRegressionDelta})`,
    );
    return "regression";
  }
  if (Number.isFinite(flip) && flip <= SCORECARD_TARGETS.stillRealismFlip) return "pass";
  return "advisory";
}

/**
 * Evaluates all three flagship scorecard axes (`load`, `usability`, `realism`)
 * against their advisory/target thresholds and an optional baseline build.
 */
export function evaluateScorecardAxes({ load, usability, realism, baseline = null, slowMs = 0 }) {
  const regressions = [];
  const loadStatus = checkLoadAxis(load, baseline?.axes?.load ?? null, regressions);
  const usabilityStatus = checkUsabilityAxis(usability, baseline?.axes?.usability ?? null, slowMs, regressions);
  const realismStatus = checkRealismAxis(realism, baseline?.axes?.realism ?? null, regressions);

  let verdict = "advisory";
  if (regressions.length > 0) {
    verdict = "regression";
  } else if (loadStatus === "pass" && usabilityStatus === "pass" && realismStatus === "pass") {
    verdict = "pass";
  }
  return { loadStatus, usabilityStatus, realismStatus, verdict, regressions };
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
  baseline = null,
  previousHistory = [],
  historyLimit = 10,
  slowMs = 0,
}) {
  const evalResult = evaluateScorecardAxes({ load, usability, realism, baseline, slowMs });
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
    pageFrameMs: round(usability?.pageFrameMs, 2),
    sampleCount: usability?.sampleCount ?? 0,
    targetP95Ms: SCORECARD_TARGETS.walkFrameP95Ms,
    governorPeakRung: usability?.governorPeakRung ?? "full",
    governorStillRung: usability?.governorStillRung ?? "full",
    rtGiRestoredWhenStill: Boolean(usability?.rtGiRestoredWhenStill),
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

  const snap = {
    commit,
    recordedAt,
    timeToFirstPictureS: loadAxis.timeToFirstPictureS,
    timeToReadyS: loadAxis.timeToReadyS,
    walkFrameP50Ms: usabilityAxis.walkFrameP50Ms,
    walkFrameP95Ms: usabilityAxis.walkFrameP95Ms,
    flip: realismAxis.flip,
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
    },
    verdict: evalResult.verdict,
    regressions: evalResult.regressions,
    history,
  };
}
