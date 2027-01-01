// Pure sample-collection poll state machine for headless browser benchmarks.

const DEFAULT_IDLE_GRACE_MS = 800;
const ACTIVE_STEPPER_IDLE_GRACE_MS = 3000;

/**
 * Advances the browser-bench sample-collection state machine by one poll tick
 * and returns `{ done, lastSamples, lastActivityAt, readySeen, samplesAtReady }`.
 * Handles rAF-driven demos (`frames >= targetFrames`), async `setTimeout`-paced
 * demos (`stepCount >= targetFrames` with extended idle grace once post-ready
 * samples arrive), loading deferral (`document.body.dataset.ready === "false"`),
 * and static/settled demos (800 ms idle cutoff).
 */
export function stepCollectionState(state, progress, targetFrames, nowMs) {
  let lastSamples = state?.lastSamples ?? 0;
  let lastActivityAt = state?.lastActivityAt ?? null;
  let readySeen = Boolean(state?.readySeen);
  let samplesAtReady = state?.samplesAtReady ?? 0;

  const frames = Number(progress?.frames ?? 0);
  const stepCount = Number(progress?.stepCount ?? 0);
  const samples = Number(progress?.samples ?? 0);
  const loading = Boolean(progress?.loading);
  const target = Math.max(1, Number(targetFrames ?? 1));

  if (frames >= target) {
    return { done: true, lastSamples, lastActivityAt, readySeen, samplesAtReady };
  }

  let done = false;
  if (frames === 0) {
    if (loading) {
      lastSamples = samples;
      lastActivityAt = null;
    } else {
      if (!readySeen) {
        readySeen = true;
        samplesAtReady = samples;
      }
      if (stepCount >= target) {
        done = true;
      } else {
        const activeStepper = samples > samplesAtReady;
        const idleGraceMs = activeStepper ? ACTIVE_STEPPER_IDLE_GRACE_MS : DEFAULT_IDLE_GRACE_MS;
        if (samples > 0) {
          if (samples !== lastSamples || lastActivityAt === null) {
            lastSamples = samples;
            lastActivityAt = nowMs;
          } else if (nowMs - lastActivityAt >= idleGraceMs) {
            done = true;
          }
        }
      }
    }
  }

  return { done, lastSamples, lastActivityAt, readySeen, samplesAtReady };
}
