// photo-mode.js — Shared automatic WebGPU Photo Mode controller.
//
// Polls Rust's deterministic `photoStill()` phase (`0` moving, `1` settling,
// `2` ready) once per animation frame. When ready on hardware WebGPU, spins up
// a `cpuless` `WebGpuPhotoExecutor` session at capped CSS resolution, adapts
// passes per frame to keep each trace slice <= 12 ms, reads back linear HDR
// buffers at power-of-two checkpoints (8, 16, 32, ...) for Rust's doubling
// noise estimator, and stops once noise <= target or max spp is reached.
// Motion cancels and hides the overlay within one frame.

import {
  PHOTO_CROSSFADE_MS,
  PHOTO_MAX_CSS_HEIGHT,
  PHOTO_MAX_CSS_WIDTH,
  PHOTO_NOISE_MIN_SPP,
  PHOTO_SLICE_HIGH_MS,
  PHOTO_SLICE_LOW_MS,
  adaptPassesPerFrame,
  capPhotoDimensions,
  clampPassesToCheckpoint,
  formatPhotoHud,
  isPowerOfTwoAtLeast,
  readPhotoUrlFlags,
  writePhotoHud,
} from "./photo-mode-hud.js";
import {
  probePhotoGpu,
  startPhotoSession,
  stepPhotoSession,
  unavailablePhotoState,
} from "./photo-mode-runner.js";
import { supportsHardwareWebGpu } from "./webgpu-photo-layout.js";
import { createPhotoRendererSession } from "./webgpu-photo-session.js";

export {
  PHOTO_CROSSFADE_MS,
  PHOTO_MAX_CSS_HEIGHT,
  PHOTO_MAX_CSS_WIDTH,
  PHOTO_NOISE_MIN_SPP,
  PHOTO_SLICE_HIGH_MS,
  PHOTO_SLICE_LOW_MS,
  adaptPassesPerFrame,
  capPhotoDimensions,
  clampPassesToCheckpoint,
  formatPhotoHud,
  isPowerOfTwoAtLeast,
  readPhotoUrlFlags,
};

function setOverlayVisible(photoCanvas, visible) {
  if (!photoCanvas || Boolean(photoCanvas.hidden) === !visible) return;
  if (visible) {
    if (photoCanvas.style) {
      photoCanvas.style.transition = `opacity ${PHOTO_CROSSFADE_MS}ms ease`;
    }
    photoCanvas.hidden = false;
    if (photoCanvas.style) photoCanvas.style.opacity = "1";
  } else {
    if (photoCanvas.style) photoCanvas.style.opacity = "0";
    photoCanvas.hidden = true;
  }
}

async function runReadySlice(ctx, activeView, token) {
  const isStale = () => token !== ctx.runToken || !ctx.enabled;
  if (!ctx.session) {
    if (!(await ctx.ensureGpuProbe()) || isStale()) {
      if (!ctx.gpuSupported) ctx.resumeLive();
      return;
    }
    const res = await startPhotoSession({
      activeView,
      liveCanvas: ctx.liveCanvas,
      photoCanvas: ctx.photoCanvas,
      maxWidth: ctx.maxWidth,
      maxHeight: ctx.maxHeight,
      createSession: ctx.createSession,
      gpu: ctx.gpu,
      allowFallback: ctx.allowFallback,
      isStale,
      onPauseLive: ctx.pauseLive,
    });
    if (res.cancelled) {
      ctx.resumeLive();
      return;
    }
    if (res.unavailable) {
      ctx.markUnavailable();
      return;
    }
    ctx.session = res.session;
    ctx.noiseTarget = res.noiseTarget;
    ctx.maxSpp = res.maxSpp;
    ctx.passesPerFrame = 1;
    ctx.prevSnapshot = null;
    ctx.traceStartMs = ctx.now();
    ctx.emitState({
      status: "refining",
      spp: 0,
      noise: null,
      elapsedSec: 0,
      lastPassMs: null,
      adapter: ctx.session.adapterInfo ?? null,
    });
    return;
  }

  const res = await stepPhotoSession({
    session: ctx.session,
    activeView,
    photoCanvas: ctx.photoCanvas,
    state: ctx.state,
    passesPerFrame: ctx.passesPerFrame,
    maxSpp: ctx.maxSpp,
    noiseTarget: ctx.noiseTarget,
    traceStartMs: ctx.traceStartMs,
    prevSnapshot: ctx.prevSnapshot,
    now: ctx.now,
    isStale: () => isStale() || !ctx.session,
    onShowOverlay: () => setOverlayVisible(ctx.photoCanvas, true),
    onPresent: ctx.onPresent,
  });
  if (res.noop || res.cancelled) return;
  if (res.lost) {
    ctx.markUnavailable();
    return;
  }
  ctx.passesPerFrame = res.nextPassesPerFrame;
  ctx.prevSnapshot = res.nextSnapshot;
  if (res.converged) ctx.destroySession();
  ctx.emitState(res.nextState);
}

function handleStillPhase(ctx, activeView, phase) {
  if (!ctx.enabled) return;
  if (phase === 0) return ctx.cancelToLive();
  if (phase === 1) {
    if (ctx.session || ctx.state.status === "refining" || ctx.state.status === "done") {
      return ctx.cancelToLive();
    }
    if (ctx.gpuSupported === false && ctx.state.status !== "unavailable") {
      return ctx.emitState(unavailablePhotoState());
    }
    if (ctx.gpuSupported !== false && ctx.state.status !== "live") {
      ctx.emitState({ ...ctx.state, status: "live", spp: 0, noise: null, elapsedSec: null });
    }
    return;
  }
  if (phase !== 2) return;
  if (ctx.gpuSupported === false) {
    if (ctx.state.status !== "unavailable") ctx.emitState(unavailablePhotoState());
    return;
  }
  if (ctx.state.status === "done" || ctx.inFlight) return;
  const token = ctx.runToken;
  ctx.inFlight = true;
  Promise.resolve(runReadySlice(ctx, activeView, token)).finally(() => {
    if (token === ctx.runToken) ctx.inFlight = false;
  });
}

function createPhotoContext({
  photoCanvas,
  liveCanvas,
  doc,
  hudId,
  now,
  createSession,
  probeGpu,
  gpu,
  allowFallback,
  forceUnavailable,
  isSceneAnimating,
  onPauseLive,
  onResumeLive,
  onStateChange,
  onPresent,
  maxWidth,
  maxHeight,
}) {
  let gpuProbePromise = null;
  const ctx = {
    enabled: true,
    runToken: 0,
    session: null,
    inFlight: false,
    livePaused: false,
    gpuSupported: forceUnavailable ? false : null,
    passesPerFrame: 1,
    traceStartMs: 0,
    prevSnapshot: null,
    noiseTarget: 0.02,
    maxSpp: 256,
    liveCanvas,
    photoCanvas,
    maxWidth,
    maxHeight,
    createSession,
    gpu,
    allowFallback,
    now,
    onPresent,
    state: forceUnavailable
      ? unavailablePhotoState()
      : { status: "live", spp: 0, noise: null, elapsedSec: null, lastPassMs: null, adapter: null },
    emitState(next) {
      ctx.state = next;
      writePhotoHud(doc, hudId, ctx.state);
      onStateChange?.(ctx.state);
    },
    destroySession() {
      if (ctx.session) {
        const old = ctx.session;
        ctx.session = null;
        old.destroy?.();
      }
      ctx.prevSnapshot = null;
    },
    pauseLive() {
      if (!ctx.livePaused) {
        ctx.livePaused = true;
        onPauseLive?.();
      }
    },
    resumeLive() {
      if (!ctx.livePaused) return;
      ctx.livePaused = false;
      onResumeLive?.();
    },
    markUnavailable() {
      ctx.destroySession();
      setOverlayVisible(photoCanvas, false);
      ctx.resumeLive();
      ctx.gpuSupported = false;
      ctx.emitState(unavailablePhotoState());
    },
    cancelToLive(status = null) {
      ctx.runToken += 1;
      ctx.inFlight = false;
      ctx.passesPerFrame = 1;
      ctx.destroySession();
      setOverlayVisible(photoCanvas, false);
      ctx.resumeLive();
      const resolved = status ?? (ctx.gpuSupported === false ? "unavailable" : isSceneAnimating?.() ? "waiting" : "live");
      if (ctx.state.status !== resolved || ctx.state.spp !== 0 || ctx.state.noise !== null) {
        ctx.emitState({ status: resolved, spp: 0, noise: null, elapsedSec: null, lastPassMs: null, adapter: ctx.state.adapter });
      }
    },
    async ensureGpuProbe() {
      if (forceUnavailable) {
        ctx.gpuSupported = false;
        return false;
      }
      if (ctx.gpuSupported !== null) return ctx.gpuSupported;
      if (!gpuProbePromise) {
        gpuProbePromise = probePhotoGpu({ probeGpu, gpu, allowFallback }).then((ok) => {
          ctx.gpuSupported = ok;
          if (!ok) ctx.emitState(unavailablePhotoState());
          return ok;
        });
      }
      return gpuProbePromise;
    },
  };
  return ctx;
}

/**
 * Shared automatic WebGPU Photo Mode controller.
 *
 * Polls `view.photoStill()` once per animation frame (`0` moving, `1` settling,
 * `2` ready). On `2`, creates a hardware-only WebGPU compute session, refines
 * progressively with adaptive slice timing (<= 12 ms/frame) and doubling noise
 * estimation, and stops cleanly when converged or cancelled by motion.
 */
export function createAutoPhotoMode({
  view = null,
  getView = null,
  photoCanvas = null,
  liveCanvas = null,
  doc = null,
  hudId = null,
  raf = (cb) => requestAnimationFrame(cb),
  cancelRaf = (id) => cancelAnimationFrame(id),
  now = () => performance.now(),
  createSession = createPhotoRendererSession,
  probeGpu = supportsHardwareWebGpu,
  gpu = undefined,
  allowFallback = false,
  forceUnavailable = false,
  isSceneAnimating = null,
  onPauseLive = null,
  onResumeLive = null,
  onStateChange = null,
  onPresent = null,
  autoStart = true,
  maxWidth = PHOTO_MAX_CSS_WIDTH,
  maxHeight = PHOTO_MAX_CSS_HEIGHT,
} = {}) {
  const resolveView = () => (typeof getView === "function" ? getView() : view);
  let running = false;
  let rafId = 0;
  let pollingStill = false;

  const ctx = createPhotoContext({
    photoCanvas, liveCanvas, doc, hudId, now, createSession, probeGpu, gpu,
    allowFallback, forceUnavailable, isSceneAnimating, onPauseLive, onResumeLive,
    onStateChange, onPresent, maxWidth, maxHeight,
  });

  function stepFrame() {
    if (!ctx.enabled || pollingStill) return;
    const activeView = resolveView();
    if (!activeView || typeof activeView.photoStill !== "function") return;
    const res = activeView.photoStill();
    if (typeof res === "number") return handleStillPhase(ctx, activeView, res);
    if (res && typeof res.then === "function") {
      pollingStill = true;
      const token = ctx.runToken;
      res.then(
        (phase) => {
          pollingStill = false;
          if (token === ctx.runToken && typeof phase === "number") handleStillPhase(ctx, activeView, phase);
        },
        () => { pollingStill = false; },
      );
    }
  }

  const loopTick = () => {
    if (!running) return;
    stepFrame();
    if (running) rafId = raf(loopTick);
  };
  const start = () => {
    if (running) return;
    running = true;
    void ctx.ensureGpuProbe();
    rafId = raf(loopTick);
  };
  const stop = () => {
    running = false;
    if (rafId) {
      cancelRaf(rafId);
      rafId = 0;
    }
    ctx.cancelToLive("live");
  };
  const setEnabled = (next) => {
    const flag = Boolean(next);
    if (flag === ctx.enabled) return;
    ctx.enabled = flag;
    if (!ctx.enabled) ctx.cancelToLive("live");
  };

  writePhotoHud(doc, hudId, ctx.state);
  if (autoStart) start();

  return {
    start,
    stop,
    cancel: () => ctx.cancelToLive(),
    notifyMotion: () => ctx.cancelToLive(),
    setEnabled,
    stepFrame,
    isLivePaused: () => ctx.livePaused,
    getState: () => ({ ...ctx.state }),
    getPassesPerFrame: () => ctx.passesPerFrame,
  };
}
