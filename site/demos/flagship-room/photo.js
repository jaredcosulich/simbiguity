// photo.js — Interactive WebGPU / CPU-fallback Photo Mode controller and
// automatic still-camera photo mode wrapper for the Flagship Period Room demo.

import {
  createAutoPhotoMode,
  formatPhotoHud,
} from "../../js/photo-mode.js";
import { createPhotoRendererSession } from "../../js/webgpu-photo.js";

/** Formats Photo Mode backend, sample count, and GPU/wall timing readouts. */
export function formatPhotoTelemetry(telemetry, active) {
  if (!active || !telemetry) {
    return {
      "r-photo-backend": "Live",
      "r-photo-spp": "–",
      "r-photo-time": "–",
    };
  }
  const backendLabel =
    telemetry.backend === "webgpu"
      ? telemetry.adapter?.description
        ? `WebGPU (${telemetry.adapter.description})`
        : "WebGPU (GPU)"
      : "CPU WASM fallback";
  const spp =
    telemetry.backend === "webgpu"
      ? `${telemetry.passesCompleted} spp`
      : `${Number(telemetry.passesCompleted || 0).toFixed(2)} spp`;
  let timeStr = `${(telemetry.wallTimeMsTotal / 1000).toFixed(2)} s`;
  if (telemetry.backend === "webgpu" && telemetry.lastPassGpuMs != null) {
    timeStr = `${telemetry.lastPassGpuMs.toFixed(1)} ms/pass GPU (${(telemetry.wallTimeMsTotal / 1000).toFixed(1)} s)`;
  } else if (telemetry.lastPassWallMs > 0) {
    timeStr = `${telemetry.lastPassWallMs.toFixed(0)} ms/step (${(telemetry.wallTimeMsTotal / 1000).toFixed(1)} s)`;
  }
  return {
    "r-photo-backend": backendLabel,
    "r-photo-spp": spp,
    "r-photo-time": timeStr,
  };
}

/** Writes formatted Photo Mode telemetry strings into the side-panel `<dd>` elements. */
export function writePhotoReadouts(doc, telemetry, active) {
  const texts = formatPhotoTelemetry(telemetry, active);
  for (const [id, text] of Object.entries(texts)) {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  }
}

/** Writes automatic still-camera Photo Mode state into the flagship HUD elements. */
export function writeAutoPhotoReadouts(doc, state) {
  if (!doc || !state) return;
  const backendEl = doc.getElementById("r-photo-backend");
  const sppEl = doc.getElementById("r-photo-spp");
  const timeEl = doc.getElementById("r-photo-time");
  if (backendEl) backendEl.textContent = formatPhotoHud(state);
  if (sppEl) {
    sppEl.textContent = state.spp > 0 ? `${Math.round(state.spp)} spp` : "–";
  }
  if (timeEl) {
    if (typeof state.lastPassMs === "number" && Number.isFinite(state.lastPassMs) && state.elapsedSec != null) {
      timeEl.textContent = `${state.lastPassMs.toFixed(1)} ms/pass (${state.elapsedSec.toFixed(1)} s)`;
    } else if (typeof state.elapsedSec === "number" && Number.isFinite(state.elapsedSec) && state.spp > 0) {
      timeEl.textContent = `${state.elapsedSec.toFixed(1)} s`;
    } else {
      timeEl.textContent = "–";
    }
  }
}

/**
 * Manages both automatic still-camera WebGPU Photo Mode (`createAutoPhotoMode`)
 * and the manual "Photo Mode" override button (CPU fallback allowed) on
 * `#photo-view` without disturbing the live renderer.
 */
export function createFlagshipPhotoController({
  doc,
  photoCanvas,
  liveCanvas = null,
  getView,
  getCanvasSize,
  targetSpp = 128,
  createSession = createPhotoRendererSession,
  raf = (cb) => requestAnimationFrame(cb),
  cancelRaf = (id) => cancelAnimationFrame(id),
  auto = false,
  isSceneAnimating = null,
  probeGpu = undefined,
  allowFallback = false,
  forceUnavailable = false,
  onPauseLive = null,
  onResumeLive = null,
}) {
  let manualActive = false;
  let session = null;
  let rafId = 0;
  let runToken = 0;

  const autoMode = auto
    ? createAutoPhotoMode({
        getView,
        photoCanvas,
        liveCanvas,
        doc,
        hudId: "r-photo-backend",
        raf,
        cancelRaf,
        createSession,
        ...(probeGpu ? { probeGpu } : {}),
        allowFallback,
        forceUnavailable,
        isSceneAnimating,
        onPauseLive,
        onResumeLive,
        onStateChange: (next) => {
          if (!manualActive) writeAutoPhotoReadouts(doc, next);
        },
      })
    : null;

  const setToggleState = (pressed) => {
    const btn = doc.getElementById("photo-toggle");
    btn?.setAttribute("aria-pressed", String(Boolean(pressed)));
    if (photoCanvas) {
      if (pressed && photoCanvas.style) {
        photoCanvas.style.opacity = "1";
      }
      photoCanvas.hidden = !pressed;
    }
  };

  function stopManual() {
    runToken += 1;
    manualActive = false;
    if (rafId) {
      cancelRaf(rafId);
      rafId = 0;
    }
    if (session) {
      session.destroy();
      session = null;
    }
    setToggleState(false);
    writePhotoReadouts(doc, null, false);
    if (autoMode) {
      autoMode.setEnabled(true);
    }
  }

  function stop() {
    stopManual();
    autoMode?.cancel();
  }

  function notifyMotion() {
    if (manualActive) {
      stopManual();
    }
    autoMode?.notifyMotion();
  }

  async function start() {
    autoMode?.setEnabled(false);
    stopManual();
    autoMode?.setEnabled(false);
    const token = ++runToken;
    manualActive = true;
    setToggleState(true);
    const [rawW, rawH] = getCanvasSize();
    const width = Math.max(64, Math.min(rawW | 0, 2560));
    const height = Math.max(40, Math.min(rawH | 0, 1440));
    if (photoCanvas) {
      photoCanvas.width = width;
      photoCanvas.height = height;
    }

    session = await createSession({
      wasmView: getView(),
      width,
      height,
      seed: 0,
      allowFallback,
    });
    if (token !== runToken || !manualActive) {
      session?.destroy();
      session = null;
      return;
    }

    const tick = async () => {
      if (token !== runToken || !manualActive || !session) return;
      const telemetry = await session.step({ passes: 1, cpuBudgetMs: 28 });
      if (token !== runToken || !manualActive || !session) return;
      await session.presentToCanvas(photoCanvas);
      writePhotoReadouts(doc, telemetry, true);
      if (telemetry.passesCompleted < targetSpp) {
        rafId = raf(() => {
          void tick();
        });
      }
    };
    void tick();
  }

  function toggle() {
    if (manualActive) {
      stopManual();
      return false;
    }
    void start();
    return true;
  }

  return {
    isActive: () => manualActive,
    isLivePaused: () => Boolean(autoMode?.isLivePaused?.()),
    getAutoState: () => autoMode?.getState?.() ?? null,
    start,
    stop,
    notifyMotion,
    toggle,
  };
}
