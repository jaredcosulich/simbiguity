// Pure axis threshold evaluators and regression checks for the four
// Flagship Period Room scorecard axes (load, usability, realism, picture).

/** Advisory/target scorecard thresholds and cross-build regression tolerances. */
export const SCORECARD_TARGETS = Object.freeze({
  firstPictureS: 2.5,
  walkFrameP95Ms: 16.7,
  stillRealismFlip: 0.05,
  pictureMaxBlackFrames: 0,
  pictureMaxFrozenFrames: 0,
  pictureMinSharpnessRatio: 0.5,
  pictureMaxSpeckleFraction: 0.01,
  pictureMaxUncapturedErrors: 0,
  loadRegressionFactor: 1.25,
  loadRegressionMinDeltaS: 0.5,
  usabilityRegressionFactor: 1.25,
  usabilityRegressionMinDeltaMs: 3.0,
  realismRegressionDelta: 0.01,
  pictureSharpnessRegressionDelta: 0.15,
});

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

function checkPictureAxis(picture, baselinePicture, regressions) {
  if (!picture || typeof picture !== "object") return "advisory";
  const black = picture.blackFrameCount;
  const frozen = picture.frozenFrameCount;
  const errors = picture.uncapturedErrorCount;
  const ratio = picture.sharpnessRatio;
  const speckle = picture.maxSpeckleFraction;
  let regressed = false;

  if (Number.isFinite(black) && black > SCORECARD_TARGETS.pictureMaxBlackFrames) {
    regressions.push(
      `Picture regression: ${black} black frame(s) detected (mean luminance < 5%)`,
    );
    regressed = true;
  }
  if (Number.isFinite(frozen) && frozen > SCORECARD_TARGETS.pictureMaxFrozenFrames) {
    regressions.push(
      `Picture regression: ${frozen} frozen frame(s) detected while camera moved`,
    );
    regressed = true;
  }
  if (Number.isFinite(errors) && errors > SCORECARD_TARGETS.pictureMaxUncapturedErrors) {
    regressions.push(
      `Picture regression: ${errors} WebGPU uncapturederror event(s) during walk`,
    );
    regressed = true;
  }
  if (baselinePicture) {
    const baseRatio = baselinePicture.sharpnessRatio;
    if (
      Number.isFinite(ratio) &&
      Number.isFinite(baseRatio) &&
      ratio < baseRatio - SCORECARD_TARGETS.pictureSharpnessRegressionDelta &&
      ratio < SCORECARD_TARGETS.pictureMinSharpnessRatio
    ) {
      regressions.push(
        `Picture regression: sharpness ratio ${ratio.toFixed(2)} dropped below baseline ${baseRatio.toFixed(2)}`,
      );
      regressed = true;
    }
    const baseSpeckle = baselinePicture.maxSpeckleFraction;
    if (
      Number.isFinite(speckle) &&
      Number.isFinite(baseSpeckle) &&
      speckle > SCORECARD_TARGETS.pictureMaxSpeckleFraction &&
      speckle > baseSpeckle * 2
    ) {
      regressions.push(
        `Picture regression: speckle fraction ${(speckle * 100).toFixed(2)}% exceeded baseline ${(baseSpeckle * 100).toFixed(2)}%`,
      );
      regressed = true;
    }
  }
  if (regressed) return "regression";

  const hasFrameMetrics =
    Number.isFinite(black) &&
    Number.isFinite(frozen) &&
    Number.isFinite(errors) &&
    Number.isFinite(ratio) &&
    Number.isFinite(speckle);
  if (
    hasFrameMetrics &&
    black <= SCORECARD_TARGETS.pictureMaxBlackFrames &&
    frozen <= SCORECARD_TARGETS.pictureMaxFrozenFrames &&
    errors <= SCORECARD_TARGETS.pictureMaxUncapturedErrors &&
    ratio >= SCORECARD_TARGETS.pictureMinSharpnessRatio &&
    speckle <= SCORECARD_TARGETS.pictureMaxSpeckleFraction
  ) {
    return "pass";
  }
  return "advisory";
}

/**
 * Evaluates all four flagship scorecard axes (`load`, `usability`, `realism`, `picture`)
 * against their advisory/target thresholds and an optional baseline build.
 */
export function evaluateScorecardAxes({
  load,
  usability,
  realism,
  picture = null,
  baseline = null,
  slowMs = 0,
}) {
  const regressions = [];
  const loadStatus = checkLoadAxis(load, baseline?.axes?.load ?? null, regressions);
  const usabilityStatus = checkUsabilityAxis(usability, baseline?.axes?.usability ?? null, slowMs, regressions);
  const realismStatus = checkRealismAxis(realism, baseline?.axes?.realism ?? null, regressions);
  const pictureStatus = checkPictureAxis(picture, baseline?.axes?.picture ?? null, regressions);

  const pictureSatisfied = !picture || pictureStatus === "pass";
  let verdict = "advisory";
  if (regressions.length > 0) {
    verdict = "regression";
  } else if (
    loadStatus === "pass" &&
    usabilityStatus === "pass" &&
    realismStatus === "pass" &&
    pictureSatisfied
  ) {
    verdict = "pass";
  }
  return { loadStatus, usabilityStatus, realismStatus, pictureStatus, verdict, regressions };
}
