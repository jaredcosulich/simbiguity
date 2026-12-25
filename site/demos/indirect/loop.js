// loop.js — pure-of-DOM-globals governor replay, quality-ladder sync,
// frame/trace renderer, and rAF tick controller for the Indirect Light demo.

import {
  settleDemoRtGi,
  settleDemoRtGiProgressive,
  shouldBlockOnGiSettle,
  syncDemoRtGi,
} from "../../js/wgpu-gi-demo.js";
import { canvasSize } from "../circuit-3d/pointer.js";
import { drawOrExplain, drawOrExplainPaced } from "../camera/unsupported.js";
import { effectiveDpr } from "../flagship-room/baked.js";
import { needsQualityRecovery } from "../flagship-room/loop.js";

/** Motion grace window (ms) after the last orbit, zoom, or lamp-slider event. */
export const CAMERA_MOVING_WINDOW_MS = 180;

/** Replays optional `#govWalk=...&govCalm=...&govStill=...` deterministic governor sequences. */
export function replayIndirectGovernor(view, replay) {
  if (!replay) return 0;
  let lastMs = 0;
  if (replay.walk) {
    for (let i = 0; i < replay.walk.frames; i++) {
      view.reportFrameMs(replay.walk.ms, true);
      lastMs = replay.walk.ms;
    }
  }
  if (replay.calm) {
    for (let i = 0; i < replay.calm.frames; i++) {
      view.reportFrameMs(replay.calm.ms, true);
      lastMs = replay.calm.ms;
    }
  }
  if (replay.still) {
    for (let i = 0; i < replay.still.frames; i++) {
      view.reportFrameMs(replay.still.ms, false);
      lastMs = replay.still.ms;
    }
  }
  return lastMs;
}

/** Syncs the active WASM quality-ladder state into `exec` and `view`. */
export function syncIndirectQuality(exec, view, state, forceProbes) {
  const r = view.readouts();
  let rtActive = false;
  if (exec?.backend === "webgpu") {
    exec.setGiQuality?.({ giScale: r.giScale ?? 1.0, giSamples: r.giSamples ?? 1.0 });
    const wantRtGi = Boolean(state.effects.probes && !forceProbes && !r.useProbeGi);
    if (typeof exec.setRtGiEnabled === "function" && Boolean(exec.rtGiEnabled) !== wantRtGi) {
      exec.setRtGiEnabled(wantRtGi);
    }
    rtActive = Boolean(exec.isRtGiFrameActive?.() && wantRtGi);
  }
  view.setRtGiActive?.(rtActive);
  return r;
}

/**
 * Coordinates canvas sizing, paced/sync drawing, coalesced `WGRF` trace refits,
 * and progressive WebGPU ReSTIR GI settling for the Indirect Light demo.
 */
export function createIndirectRenderer({
  canvas,
  exec,
  unsupported = null,
  getView,
  getState,
  isForceProbes = () => false,
  onUiSync = () => {},
  setGiSettled = () => {},
  getDpr = () => (typeof window !== "undefined" ? window.devicePixelRatio : 1),
  now = () => performance.now(),
  locationObj = typeof location !== "undefined" ? location : { search: "", hash: "" },
}) {
  let frameInFlight = false;
  let refitInFlight = false;
  let refitDirty = false;
  let lastFrameMs = 0;
  let settleHandle = null;

  const sizeCanvas = () => {
    const dpr = effectiveDpr(exec, getDpr());
    const [w, h] = canvasSize(canvas.clientWidth, canvas.clientHeight, dpr);
    const resized = canvas.width !== w || canvas.height !== h;
    if (resized) {
      canvas.width = w;
      canvas.height = h;
    }
    return { w, h, resized };
  };

  const cancelSettle = () => {
    settleHandle?.cancel?.();
    settleHandle = null;
  };

  const syncTrace = async (mode = "full") => {
    const view = getView();
    if (!view) return false;
    if (mode === "refit") {
      if (refitInFlight) {
        refitDirty = true;
        return false;
      }
      refitInFlight = true;
      try {
        const ok = await syncDemoRtGi(exec, view, "refit", { enabled: getState().effects.probes });
        onUiSync();
        return ok;
      } finally {
        refitInFlight = false;
      }
    }
    const ok = await syncDemoRtGi(exec, view, "full", { enabled: getState().effects.probes });
    onUiSync();
    return ok;
  };

  const renderSyncFrame = () => {
    const view = getView();
    if (!view) return;
    const { w, h } = sizeCanvas();
    const r = syncIndirectQuality(exec, view, getState(), isForceProbes());
    const t0 = now();
    drawOrExplain(exec, view.frame(w, h), unsupported);
    lastFrameMs = now() - t0;
    onUiSync(r);
  };

  const renderPacedFrame = async () => {
    const view = getView();
    if (!view || frameInFlight) return false;
    frameInFlight = true;
    try {
      const { w, h } = sizeCanvas();
      syncIndirectQuality(exec, view, getState(), isForceProbes());
      const t0 = now();
      const words = view.frame(w, h);
      if (exec.backend === "webgpu" && typeof exec.executePaced === "function") {
        await drawOrExplainPaced(exec, words, unsupported);
      } else {
        drawOrExplain(exec, words, unsupported);
      }
      lastFrameMs = now() - t0;
      onUiSync();
      return true;
    } finally {
      frameInFlight = false;
    }
  };

  const startSettle = async (skipSettle) => {
    if (shouldBlockOnGiSettle(locationObj)) {
      await settleDemoRtGi(exec, renderPacedFrame, {
        skip: skipSettle,
        alreadyRendered: true,
        location: locationObj,
      });
      setGiSettled("true");
      return;
    }
    const willSettle = !skipSettle && Boolean(exec.isRtGiFrameActive?.());
    setGiSettled(willSettle ? "settling" : "true");
    if (willSettle) {
      settleHandle = settleDemoRtGiProgressive(exec, renderPacedFrame, {
        skip: skipSettle,
        alreadyRendered: true,
        location: locationObj,
        onDone: ({ cancelled }) => {
          setGiSettled(cancelled ? "cancelled" : "true");
          settleHandle = null;
        },
      });
    }
  };

  return {
    sizeCanvas,
    cancelSettle,
    syncTrace,
    renderSyncFrame,
    renderPacedFrame,
    startSettle,
    isFrameInFlight: () => frameInFlight,
    isRefitInFlight: () => refitInFlight,
    isRefitDirty: () => refitDirty,
    markRefitDirty: () => { refitDirty = true; },
    clearRefitDirty: () => { refitDirty = false; },
    lastFrameMs: () => lastFrameMs,
    setLastFrameMs: (ms) => { lastFrameMs = ms; },
  };
}

/**
 * Creates the per-frame tick controller for the Indirect Light demo: tracks
 * camera/lamp motion grace windows, chandelier fade refit coalescing, quality
 * recovery, GPU error redraw accounting, and software idle-stop gating.
 */
export function createIndirectLoop({
  getView,
  getState,
  renderer,
  errorRecovery,
  softwareIdleStop = false,
  onCost = () => {},
  now = () => performance.now(),
}) {
  let dirty = true;
  let settleLeft = 0;
  let costMs = null;
  let lastSyncedGlow = 1;
  let cameraMovingUntil = 0;
  let hasGovReplay = false;
  let lightTransitionActive = false;

  const tick = (dt) => {
    const view = getView();
    if (!view || renderer.isFrameInFlight()) return false;
    const state = getState();
    const live = state.t === null;
    const cameraMoving = now() < cameraMovingUntil;
    const currentBefore = view.readouts();
    const targetGlow = state.light ? 1 : 0;
    if (
      lightTransitionActive &&
      Math.abs(currentBefore.glow - targetGlow) < 1e-3 &&
      currentBefore.seconds >= 0.95
    ) {
      lightTransitionActive = false;
    }
    const { resized } = renderer.sizeCanvas();
    const recovering = needsQualityRecovery(currentBefore) && !(hasGovReplay && !live);
    const needsErrorRedraw = errorRecovery.needsRedraw();
    const needsLiveFrame = live && (!softwareIdleStop || lightTransitionActive);
    if (
      !needsLiveFrame &&
      !dirty &&
      !resized &&
      settleLeft <= 0 &&
      !recovering &&
      !needsErrorRedraw &&
      !cameraMoving
    ) {
      return false;
    }
    if (live) {
      const simDt =
        lightTransitionActive && softwareIdleStop
          ? Math.max(dt, 0.25)
          : (dt > 0 ? dt : (lightTransitionActive ? 0.1 : 0));
      if (simDt > 0) {
        const t0 = now();
        view.advance(simDt);
        const ms = now() - t0;
        costMs = costMs === null ? ms : costMs * 0.95 + ms * 0.05;
      }
    }
    onCost(costMs);
    const current = view.readouts();
    if (Math.abs(current.glow - lastSyncedGlow) > 1e-3) {
      lastSyncedGlow = current.glow;
      renderer.markRefitDirty();
    }
    if (dirty || cameraMoving || needsLiveFrame || recovering) {
      errorRecovery.noteActiveFrame();
    } else if (needsErrorRedraw) {
      errorRecovery.consumeRedraw();
    }
    dirty = false;
    if (settleLeft > 0) settleLeft -= 1;
    const frameMs = renderer.lastFrameMs();
    if (frameMs > 0 && !(hasGovReplay && !live)) {
      view.reportFrameMs(frameMs, cameraMoving);
    }
    if (renderer.isRefitDirty() && !renderer.isRefitInFlight()) {
      renderer.clearRefitDirty();
      void renderer.syncTrace("refit");
    }
    void renderer.renderPacedFrame();
    return true;
  };

  return {
    tick,
    markDirty() { dirty = true; },
    noteMotion(windowMs = CAMERA_MOVING_WINDOW_MS) {
      cameraMovingUntil = now() + windowMs;
      dirty = true;
    },
    noteLightToggle(glow) {
      lastSyncedGlow = glow;
      lightTransitionActive = true;
      settleLeft = Math.max(settleLeft, softwareIdleStop ? 4 : 36);
      dirty = true;
    },
    noteEffectsChange() {
      settleLeft = Math.max(settleLeft, 4);
      dirty = true;
    },
    noteLampMove(windowMs = CAMERA_MOVING_WINDOW_MS) {
      cameraMovingUntil = now() + windowMs;
      renderer.markRefitDirty();
      settleLeft = Math.max(settleLeft, 6);
      dirty = true;
    },
    resetAfterRebuild(glow, govReplay) {
      lastSyncedGlow = glow;
      hasGovReplay = Boolean(govReplay);
      costMs = null;
      dirty = false;
    },
  };
}
