// worker-playback.js — worker-mode display loop, paced frame submission, and
// simulation-thread/fingerprint metadata sync for the 3D Forest demo.

import { startFrameLoop } from "../../js/frame-pacer.js";
import { flushAndAwaitFence } from "../../js/gl-pace.js";
import { setElementText, syncControlsUi } from "./controls.js";

const POST_FRAME_FENCE_TIMEOUT_MS = 90_000;

/** Waits non-blockingly for queued WebGL2 draws to finish so slow software GPUs never pile frames. */
async function awaitGlFrameComplete(exec) {
  const gl = exec?.gl;
  if (!gl || typeof gl.fenceSync !== "function" || typeof gl.clientWaitSync !== "function") return;
  await flushAndAwaitFence(gl, { timeoutMs: POST_FRAME_FENCE_TIMEOUT_MS, pollMs: 50 });
}

/** Formats a 64-bit BigInt or numeric stand fingerprint as lowercase hex. */
export function formatFpHex(fp) {
  if (typeof fp === "bigint") return BigInt.asUintN(64, fp).toString(16).padStart(16, "0");
  if (typeof fp === "number" && Number.isFinite(fp)) return (fp >>> 0).toString(16).padStart(8, "0");
  return "–";
}

/** Publishes simulation thread, fingerprint hash, and debug handle to DOM/window. */
export function syncForestThreadMeta(ctrl, pacer, lastFingerprintHex) {
  const isWorker = Boolean(ctrl.stand?.isWorker);
  const fpHex = isWorker
    ? (ctrl.stand.fingerprintHex() || lastFingerprintHex)
    : (typeof ctrl.stand?.fingerprint === "function" ? formatFpHex(ctrl.stand.fingerprint()) : "–");
  setElementText("r-sim-thread", isWorker ? "Worker (ping-pong)" : "Main thread");
  setElementText("r-fingerprint", fpHex);
  if (document.body?.dataset) {
    document.body.dataset.simThread = isWorker ? "worker" : "main";
    document.body.dataset.fingerprint = fpHex;
  }
  if (typeof window !== "undefined") {
    window.__forestDebug = {
      mode: isWorker ? "worker" : "main",
      fingerprintHex: fpHex,
      year: ctrl.lastReadouts?.year ?? ctrl.state.year,
      pacer,
      play: () => { if (!ctrl.isPlaying()) ctrl.togglePlay(); },
      stop: () => ctrl.stopPlay(),
      orbit: (dYaw, dPitch) => ctrl.orbitCamera(dYaw, dPitch),
      stats: () => ({
        pacer: pacer.stats(),
        pool: ctrl.stand?.client?.lastPoolStats ?? null,
        stepMs: ctrl.stand?.client?.lastStepMs ?? 0,
        encodeMs: ctrl.stand?.client?.lastEncodeMs ?? 0,
      }),
    };
  }
  return fpHex;
}

/**
 * Coordinates worker-mode paced WebGL2 frame submission, 2-state display-rate
 * interpolation loop, and state/completion listeners for the 3D Forest stand.
 */
export function createForestWorkerPlayback({
  exec,
  pacer,
  yodaCard,
  getCtrl,
  isPlaying,
  sizeCanvas,
  drawChartsAndReadouts,
  setFingerprintHex,
}) {
  let frameLoop = null;
  let drawInFlight = false;
  let drawQueued = false;
  let gpuIdlePromise = Promise.resolve();
  let lastRenderedSeq = -1;
  let lastChartSeq = -1;
  let lastAlpha = 1;
  let unsubState = null;
  let unsubDone = null;

  const syncReadouts = (entry) => {
    if (!entry?.readouts) return;
    const ctrl = getCtrl();
    ctrl.lastReadouts = entry.readouts;
    if (entry.buffers?.instances) ctrl.lastInstances = entry.buffers.instances;
    ctrl.state.year = entry.readouts.year;
    if (entry.fingerprintHex) setFingerprintHex(entry.fingerprintHex);
    syncControlsUi(ctrl.state, isPlaying(), yodaCard);
    drawChartsAndReadouts();
  };

  const releaseDrawWhenGpuIdle = () => {
    gpuIdlePromise = awaitGlFrameComplete(exec).finally(() => {
      drawInFlight = false;
      const ctrl = getCtrl();
      if (drawQueued && !isPlaying() && ctrl.stand?.isWorker) {
        drawQueued = false;
        const latest = ctrl.stand.sample(performance.now(), { interpolate: false });
        if (latest?.commands?.length) submitFrame(latest.commands, { paced: true });
      }
    });
    return gpuIdlePromise;
  };

  const submitFrame = (cmds, { paced = true } = {}) => {
    const ctrl = getCtrl();
    if (!ctrl.stand?.isWorker || !cmds || cmds.length === 0) return false;
    ctrl.stand.flushGpuAssets(exec);
    if (paced && typeof exec.executePaced === "function") {
      if (drawInFlight) {
        drawQueued = true;
        return false;
      }
      drawInFlight = true;
      void exec.executePaced(cmds).finally(releaseDrawWhenGpuIdle);
      return true;
    }
    exec.execute(cmds);
    return true;
  };

  const stopDisplayLoop = () => {
    if (frameLoop) {
      frameLoop.stop();
      frameLoop = null;
    }
  };

  const startDisplayLoop = () => {
    stopDisplayLoop();
    pacer.reset();
    lastRenderedSeq = -1;
    lastChartSeq = -1;
    lastAlpha = 1;
    frameLoop = startFrameLoop((_dt, _scale, timing) => {
      const ctrl = getCtrl();
      if (!isPlaying() || !ctrl.stand?.isWorker) return false;
      const sample = ctrl.stand.sample(performance.now(), { interpolate: true });
      if (!sample?.commands?.length) return false;
      if (sample.curr?.readouts && sample.seq !== lastChartSeq) {
        lastChartSeq = sample.seq;
        const snapshot = sample.curr;
        setTimeout(() => { if (ctrl.stand?.isWorker) syncReadouts(snapshot); }, 0);
      }
      if (sample.seq === lastRenderedSeq && Math.abs(sample.alpha - lastAlpha) <= 0.01) return false;
      if (sample.curr?.stepMs > 0) timing.stepMs = sample.curr.stepMs;
      if (sample.curr?.encodeMs > 0) timing.encodeMs = sample.curr.encodeMs;
      if (!submitFrame(sample.commands, { paced: true })) return false;
      lastRenderedSeq = sample.seq;
      lastAlpha = sample.alpha;
      return true;
    }, pacer);
  };

  const detachListeners = () => {
    if (unsubState) { unsubState(); unsubState = null; }
    if (unsubDone) { unsubDone(); unsubDone = null; }
  };

  const initWorkerStand = async (camera) => {
    const ctrl = getCtrl();
    const [width, height] = sizeCanvas();
    const snap = await ctrl.stand.init({
      year: ctrl.state.year,
      hillside: Boolean(ctrl.state.hillside),
      sunHour: ctrl.state.sunHour,
      doy: ctrl.state.doy,
      tempC: ctrl.state.tempC,
      camera,
      width,
      height,
    });
    unsubState = ctrl.stand.onState((entry) => {
      if (!isPlaying() && entry?.commands?.length) {
        submitFrame(entry.commands, { paced: true });
        if (entry.readouts) syncReadouts(entry);
      }
    });
    unsubDone = ctrl.stand.onLoopDone(() => {
      const latest = ctrl.stand?.latest?.()
        ?? ctrl.stand?.client?.latest?.()
        ?? ctrl.stand?.sample?.(performance.now(), { interpolate: false })?.curr;
      if (latest?.readouts) syncReadouts(latest);
      if (isPlaying()) ctrl.stopPlay();
    });
    ctrl.lastReadouts = snap.readouts;
    ctrl.lastInstances = snap.buffers?.instances ?? new Float32Array(0);
    ctrl.state.year = snap.readouts.year;
    setFingerprintHex(snap.fingerprintHex || "–");
    syncControlsUi(ctrl.state, isPlaying(), yodaCard);
    ctrl.stand.flushGpuAssets(exec);
    if (snap.commands?.length) {
      await exec.executePaced(snap.commands);
      drawInFlight = true;
      releaseDrawWhenGpuIdle();
    }
    drawChartsAndReadouts();
  };

  return {
    syncReadouts,
    submitFrame,
    waitForGpuIdle: () => gpuIdlePromise,
    startDisplayLoop,
    stopDisplayLoop,
    detachListeners,
    initWorkerStand,
  };
}
