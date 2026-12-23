// bench-hook.js — fixed-step benchmark harness installed on `window.__fluidsBench`
// so `scripts/browser-bench/mt-parity.js` can compare single-thread vs multithreaded
// state fingerprints and step timings in the same browser session.

/**
 * Creates the `window.__fluidsBench` controller bound to the active fluids
 * session (dedicated worker or main-thread fallback).
 */
export function createFluidsBenchHook({ runtime, fluids, isWorker, worker, threads, isolated }) {
  return {
    async runFixedSteps({ view = "candle", nx = 64, steps = 200, preconditioner = "multigrid" } = {}) {
      runtime.stopLoops();
      if (!isWorker || !worker) {
        const room = fluids.room(view, { nx, preconditioner });
        const stepSamplesMs = [];
        for (let i = 0; i < steps; i++) {
          const t0 = performance.now();
          room.advance(1);
          stepSamplesMs.push(performance.now() - t0);
        }
        const fp = fluids.w.fluids_fingerprint(room.handle);
        const fingerprintHex = BigInt.asUintN(64, fp).toString(16).padStart(16, "0");
        room.free();
        return { fingerprintHex, threads: 1, crossOriginIsolated: isolated, stepSamplesMs };
      }
      await worker.cmd("create", {
        view,
        buildOpts: { nx, preconditioner },
        width: 320,
        height: 240,
        encode: false,
      });
      const stepSamplesMs = [];
      for (let i = 0; i < steps; i++) {
        const snap = await worker.cmd("advance", { steps: 1, encode: false });
        stepSamplesMs.push(snap.stepMs);
      }
      const fpInfo = await worker.cmd("fingerprint", {});
      return {
        fingerprintHex: fpInfo.fingerprintHex,
        threads: fpInfo.threads ?? threads,
        crossOriginIsolated: isolated,
        stepSamplesMs,
      };
    },
  };
}
