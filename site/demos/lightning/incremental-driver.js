// incremental-driver.js — Drives incremental DBM stepped-leader growth across
// animation frames via `stepGrowth(n)` without blocking the main thread.

/** Default DBM cells grown per 60 fps animation frame during incremental leader descent. */
export const DEFAULT_GROWTH_STEPS_PER_FRAME = 16;

/**
 * Creates a generation-guarded animation-frame driver that advances incremental
 * leader growth via `stepGrowth(steps)` one frame at a time and invokes
 * `onFinish(scene, result)` upon contact.
 */
export function createIncrementalLeaderDriver({
  requestFrame = (cb) => requestAnimationFrame(cb),
  cancelFrame = (id) => cancelAnimationFrame(id),
  onStatus = () => {},
} = {}) {
  let rafId = 0;
  let gen = 0;
  let frames = 0;

  function stop() {
    gen += 1;
    if (rafId) {
      cancelFrame(rafId);
      rafId = 0;
    }
  }

  function start(
    scene,
    {
      stepGrowth,
      onProgress = () => {},
      onComplete = () => {},
      onFinish = () => {},
      stepsPerFrame = DEFAULT_GROWTH_STEPS_PER_FRAME,
    },
  ) {
    stop();
    const myGen = gen;
    frames = 0;
    onStatus("Stepped leader growing incrementally from cloud base…");

    let inFlight = false;
    const pump = () => {
      rafId = 0;
      if (myGen !== gen) return;
      if (inFlight) {
        rafId = requestFrame(pump);
        return;
      }
      inFlight = true;
      Promise.resolve(stepGrowth(stepsPerFrame)).then(
        (res) => {
          inFlight = false;
          if (myGen !== gen) return;
          frames += 1;
          onProgress(res);
          if (res?.done) {
            onComplete(res);
            onFinish(scene, res);
          } else {
            rafId = requestFrame(pump);
          }
        },
        () => {
          inFlight = false;
        },
      );
    };

    rafId = requestFrame(pump);
  }

  return {
    start,
    stop,
    isActive: () => rafId !== 0,
    lastGrowthFrames: () => frames,
  };
}
