// bench-hook.js — fixed-step benchmark harness installed on `window.__seaBench`
// so `scripts/browser-bench/mt-parity.js` can compare single-thread vs
// multithreaded ocean state fingerprints and step timings in the same session.

/**
 * Creates the `window.__seaBench` controller bound to the active sea demo
 * session (dedicated worker or main-thread fallback).
 */
export function createSeaBenchHook({ ctrl, waves, threads, isolated, nowMs = () => performance.now() }) {
  return {
    async runFixedSteps({
      steps = 30,
      dt = 1 / 60,
      windSpeed = 9.0,
      depth = 80.0,
      fetch = 250000.0,
      hour = 18.85,
      seed = 42,
    } = {}) {
      ctrl.stopLoop();
      const sampleOcean = waves.ocean({ windSpeed, depth, fetch, hour, seed });
      const stepSamplesMs = [];
      let fingerprintHex = "0000000000000000";
      let activeThreads = threads;
      try {
        if (sampleOcean.isWorker) {
          await sampleOcean.stopLoop();
          await sampleOcean.init({ encode: false });
          for (let i = 0; i < steps; i++) {
            const snap = await sampleOcean.step(dt, { encode: false });
            if (snap?.stepMs > 0) stepSamplesMs.push(snap.stepMs);
            if (snap?.fingerprintHex) fingerprintHex = snap.fingerprintHex;
            if (snap?.threads) activeThreads = snap.threads;
          }
        } else {
          for (let i = 0; i < steps; i++) {
            const t0 = nowMs();
            sampleOcean.step(dt);
            stepSamplesMs.push(Math.max(0.01, nowMs() - t0));
          }
          const fp = BigInt.asUintN(64, BigInt(sampleOcean.fingerprint()));
          fingerprintHex = fp.toString(16).padStart(16, "0");
          activeThreads = waves.threads?.() ?? 1;
        }
      } finally {
        sampleOcean.free();
      }
      return {
        threads: activeThreads,
        crossOriginIsolated: isolated,
        fingerprintHex,
        stepSamplesMs,
      };
    },
  };
}
