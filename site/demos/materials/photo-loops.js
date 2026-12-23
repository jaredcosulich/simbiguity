// photo-loops.js — Manual CPU WASM and full-size WebGPU progressive tracing
// loops extracted from `site/demos/materials/photo-controller.js`.

import { capPhotoDimensions } from "../../js/photo-mode.js";
import { SPECTRAL_PHOTO_HUD, photoProgressText } from "./readouts.js";

/** Width of the CPU fallback progressive reference photo buffer in pixels. */
export const PHOTO_W = 240;
/** Height of the CPU fallback progressive reference photo buffer in pixels. */
export const PHOTO_H = 150;
/** Wall-clock slice budget per tick (ms) so UI controls stay responsive. */
export const FRAME_BUDGET_MS = 8;

/** Copies the CPU progressive photo buffer onto the 2D overlay canvas. */
export function blitCpuPhoto(els, photoCtx, view, isPhotoActive) {
  if (!view || !isPhotoActive()) return;
  if (els.photoCanvas.width !== PHOTO_W || els.photoCanvas.height !== PHOTO_H) {
    els.photoCanvas.width = PHOTO_W;
    els.photoCanvas.height = PHOTO_H;
  }
  const pixels = view.photoPixels();
  photoCtx.putImageData(new ImageData(pixels, PHOTO_W, PHOTO_H), 0, 0);
}

/**
 * Runs the 240×150 CPU WASM progressive photo loop for the materials demo.
 */
export function startCpuPhotoLoop({
  els,
  photoCtx,
  doc,
  view,
  getView,
  isPhotoActive,
  targetSpp,
  waitForTarget,
  scheduleTick,
  onDone,
  onPhotoSample = null,
}) {
  els.photoCanvas.width = PHOTO_W;
  els.photoCanvas.height = PHOTO_H;
  view.photoBegin(PHOTO_W, PHOTO_H);
  if (els.spectralHud) els.spectralHud.textContent = SPECTRAL_PHOTO_HUD;
  if (waitForTarget && doc?.body?.dataset) delete doc.body.dataset.ready;

  function tick() {
    const currentView = getView();
    if (!isPhotoActive() || !currentView) return;
    const t0 = performance.now();
    do {
      currentView.photoStep(1);
    } while (performance.now() - t0 < FRAME_BUDGET_MS && currentView.photoProgress() < targetSpp);

    const prog = currentView.photoProgress();
    blitCpuPhoto(els, photoCtx, currentView, isPhotoActive);
    els.photoProgress.textContent = photoProgressText(prog, targetSpp);
    onPhotoSample?.();

    if (prog < targetSpp) {
      scheduleTick(tick);
    } else {
      onDone();
      if (doc?.body?.dataset) doc.body.dataset.ready = "true";
    }
  }

  if (waitForTarget) {
    tick();
  } else {
    els.photoProgress.textContent = photoProgressText(0, targetSpp);
    scheduleTick(tick);
    if (doc?.body?.dataset) doc.body.dataset.ready = "true";
  }
}

/**
 * Runs the full-size hardware WebGPU progressive photo loop for the materials
 * split-view toggle, falling back to CPU if WebGPU creation or stepping fails.
 */
export async function startWebGpuPhotoLoop({
  els,
  liveCanvas,
  doc,
  view,
  targetSpp,
  allowFallback,
  createSession,
  isCurrent,
  onSession,
  scheduleTick,
  onFallbackToCpu,
  onPhotoSample = null,
  needsReadback = null,
}) {
  const src = liveCanvas || els.photoCanvas;
  const [w, h] = capPhotoDimensions(
    src?.clientWidth || src?.width || 640,
    src?.clientHeight || src?.height || 400,
  );
  els.photoCanvas.width = w;
  els.photoCanvas.height = h;
  if (els.spectralHud) els.spectralHud.textContent = SPECTRAL_PHOTO_HUD;
  const session = await createSession({
    wasmView: view,
    width: w,
    height: h,
    seed: 0,
    allowFallback,
    cpuless: true,
  });
  if (!isCurrent()) {
    session?.destroy?.();
    return false;
  }
  if (!session || session.backend !== "webgpu") {
    session?.destroy?.();
    return false;
  }
  onSession(session);
  const tick = async () => {
    if (!isCurrent()) return;
    const telemetry = await session.step({ passes: 1 });
    if (!isCurrent()) return;
    if (!telemetry || telemetry.backend !== "webgpu" || telemetry.lost) {
      onSession(null);
      session.destroy();
      onFallbackToCpu();
      return;
    }
    await session.presentToCanvas(els.photoCanvas);
    if (
      needsReadback?.() &&
      typeof session.readFloatImage === "function" &&
      typeof view.setPhotoReadback === "function"
    ) {
      const spp = telemetry.passesCompleted;
      if (spp === 1 || spp % 4 === 0 || spp >= targetSpp) {
        const floatImg = await session.readFloatImage();
        if (isCurrent() && floatImg?.rgb) {
          view.setPhotoReadback(floatImg.rgb, floatImg.width, floatImg.height);
        }
      }
    }
    els.photoProgress.textContent = photoProgressText(telemetry.passesCompleted, targetSpp);
    onPhotoSample?.();
    if (telemetry.passesCompleted < targetSpp) {
      scheduleTick(() => { void tick(); });
    }
  };
  els.photoProgress.textContent = photoProgressText(0, targetSpp);
  if (doc?.body?.dataset) doc.body.dataset.ready = "true";
  scheduleTick(() => { void tick(); });
  return true;
}
