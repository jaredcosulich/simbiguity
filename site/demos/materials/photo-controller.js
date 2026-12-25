// photo-controller.js — progressive path-traced photo loop and live/photo split
// divider controller for the materials demo (WebGPU full-size session on
// hardware adapters, CPU WASM fallback otherwise, plus automatic still mode).

import { createAutoPhotoMode, formatPhotoHud } from "../../js/photo-mode.js";
import { supportsHardwareWebGpu } from "../../js/webgpu-photo-layout.js";
import { createPhotoRendererSession } from "../../js/webgpu-photo-session.js";
import {
  FRAME_BUDGET_MS,
  PHOTO_H,
  PHOTO_W,
  startCpuPhotoLoop,
  startWebGpuPhotoLoop,
} from "./photo-loops.js";
import { SPECTRAL_PHOTO_HUD } from "./readouts.js";
import { DEFAULT_MAX_SPP } from "./state.js";

export { FRAME_BUDGET_MS, PHOTO_H, PHOTO_W };

/**
 * Pure layout values for the live/photo split overlay.
 * @param {number} split divider fraction in `0..=1`
 * @param {boolean} active whether photo mode is enabled
 */
export function splitLayout(split, active) {
  const clamped = Number.isFinite(split) ? Math.min(1, Math.max(0, split)) : 0.5;
  const pct = Math.round(clamped * 100);
  return {
    pct,
    label: `${pct}%`,
    clipPath: `inset(0 0 0 ${pct}%)`,
    lineLeft: `${pct}%`,
    lineHidden: !active || pct <= 0 || pct >= 100,
    liveHidden: !active || pct <= 5,
    photoHidden: !active || pct >= 95,
  };
}

function applySplitDom(els, split, active) {
  const layout = splitLayout(split, active);
  els.photoSplit.value = String(layout.pct);
  els.photoSplitValue.textContent = layout.label;
  els.photoCanvas.style.clipPath = layout.clipPath;
  els.splitLine.style.left = layout.lineLeft;
  els.splitLine.hidden = layout.lineHidden;
  els.labelLive.hidden = layout.liveHidden;
  els.labelPhoto.hidden = layout.photoHidden;
}

function resetInactiveChrome(els) {
  els.photoCanvas.hidden = true;
  els.photoControls.hidden = true;
  els.splitLine.hidden = true;
  els.labelLive.hidden = true;
  els.labelPhoto.hidden = true;
  els.viewport.classList.remove("frozen");
  els.viewHint.textContent = "Drag to orbit, scroll to zoom.";
}

/**
 * Creates the progressive photo-mode controller wired to the demo's DOM nodes.
 * Uses the shared WebGPU session at full overlay CSS size when hardware WebGPU
 * is available and falls back to the 240×150 CPU path otherwise.
 * @param {object} els DOM elements for the photo overlay and controls
 * @param {() => object | null} getView returns the active `Materials` view
 * @param {() => { photo: boolean, split: number, spp: number | null }} getPhotoState
 * @param {object} [opts] optional auto-photo & test overrides
 */
export function createPhotoController(els, getView, getPhotoState, opts = {}) {
  const photoCtx = els.photoCanvas.getContext("2d");
  els.photoCanvas.width = PHOTO_W;
  els.photoCanvas.height = PHOTO_H;

  const {
    auto = false,
    liveCanvas = null,
    doc = typeof document !== "undefined" ? document : null,
    allowFallback = false,
    forceUnavailable = false,
    probeGpu = supportsHardwareWebGpu,
    createSession = createPhotoRendererSession,
    onPhotoSample = null,
    needsReadback = null,
  } = opts;

  let photoRaf = 0;
  let photoTimer = 0;
  let gpuSession = null;
  let runToken = 0;
  let autoOverlayVisible = false;

  const isPhotoActive = () => Boolean(getPhotoState().photo);
  const applySplit = (forceActive = null) => {
    const st = getPhotoState();
    applySplitDom(els, st.split, forceActive !== null ? Boolean(forceActive) : (st.photo || autoOverlayVisible));
  };

  const autoMode = auto
    ? createAutoPhotoMode({
        getView,
        photoCanvas: els.photoCanvas,
        liveCanvas,
        doc,
        hudId: "r-photo",
        probeGpu,
        createSession,
        allowFallback,
        forceUnavailable,
        onStateChange: (next) => {
          if (isPhotoActive()) return;
          const visible = next.status === "refining" || next.status === "done";
          autoOverlayVisible = visible;
          els.photoControls.hidden = !visible;
          if (visible) {
            els.photoProgress.textContent = formatPhotoHud(next);
            if (els.spectralHud) els.spectralHud.textContent = SPECTRAL_PHOTO_HUD;
            onPhotoSample?.();
          }
          applySplit(visible);
        },
      })
    : null;

  const scheduleTick = (tick) => {
    photoTimer = setTimeout(() => {
      photoTimer = 0;
      photoRaf = requestAnimationFrame(tick);
    }, 0);
  };

  function stopManual() {
    runToken += 1;
    if (photoTimer) { clearTimeout(photoTimer); photoTimer = 0; }
    if (photoRaf) { cancelAnimationFrame(photoRaf); photoRaf = 0; }
    if (gpuSession) { gpuSession.destroy(); gpuSession = null; }
  }

  const runCpu = (view, targetSpp, waitForTarget) =>
    startCpuPhotoLoop({
      els, photoCtx, doc, view, getView, isPhotoActive, targetSpp, waitForTarget, scheduleTick,
      onDone: () => { photoRaf = 0; },
      onPhotoSample,
    });

  function start(waitForTarget) {
    stopManual();
    autoMode?.setEnabled(false);
    const token = ++runToken;
    const view = getView();
    const targetSpp = getPhotoState().spp ?? DEFAULT_MAX_SPP;
    els.photoCanvas.hidden = false;
    if (els.photoCanvas.style) els.photoCanvas.style.opacity = "1";
    els.photoControls.hidden = false;
    els.viewport.classList.add("frozen");
    els.viewHint.textContent = "Camera frozen for reference photo — toggle Photo off to orbit.";
    applySplit(true);

    if (waitForTarget || forceUnavailable || typeof view.packTraceScene !== "function") {
      return runCpu(view, targetSpp, waitForTarget);
    }
    const isCurrent = () => token === runToken && isPhotoActive();
    void Promise.resolve(probeGpu({ allowFallback }))
      .then((res) => {
        if (!isCurrent()) return;
        if (!res?.supported) return runCpu(view, targetSpp, false);
        return startWebGpuPhotoLoop({
          els, liveCanvas, doc, view, targetSpp, allowFallback, createSession, isCurrent,
          onSession: (s) => { gpuSession = s; },
          scheduleTick,
          onFallbackToCpu: () => runCpu(getView(), targetSpp, false),
          onPhotoSample,
          needsReadback,
        }).then((ok) => {
          if (!ok && isCurrent()) runCpu(view, targetSpp, false);
        });
      })
      .catch(() => { if (isCurrent()) runCpu(view, targetSpp, false); });
  }

  function updateChrome() {
    const active = isPhotoActive();
    els.photoToggle.setAttribute("aria-pressed", String(active));
    if (!active) {
      stopManual();
      autoOverlayVisible = false;
      resetInactiveChrome(els);
      autoMode?.setEnabled(true);
    } else {
      autoMode?.setEnabled(false);
    }
  }

  return {
    stop: () => { stopManual(); autoOverlayVisible = false; autoMode?.cancel(); },
    notifyMotion: () => { if (!isPhotoActive()) { autoOverlayVisible = false; autoMode?.notifyMotion(); } },
    applySplit,
    start,
    updateChrome,
  };
}
