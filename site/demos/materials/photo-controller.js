// photo-controller.js — progressive path-traced photo loop and live/photo split
// divider controller for the materials demo.

import { photoProgressText } from "./readouts.js";
import { DEFAULT_MAX_SPP } from "./state.js";

/** Width of the progressive reference photo buffer in pixels. */
export const PHOTO_W = 240;
/** Height of the progressive reference photo buffer in pixels. */
export const PHOTO_H = 150;
/** Wall-clock slice budget per tick (ms) so UI controls stay responsive. */
export const FRAME_BUDGET_MS = 8;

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

/**
 * Creates the progressive photo-mode controller wired to the demo's DOM nodes.
 * @param {object} els DOM elements for the photo overlay and controls
 * @param {() => object | null} getView returns the active `Materials` view
 * @param {() => { photo: boolean, split: number, spp: number | null }} getPhotoState
 */
export function createPhotoController(els, getView, getPhotoState) {
  const photoCtx = els.photoCanvas.getContext("2d");
  els.photoCanvas.width = PHOTO_W;
  els.photoCanvas.height = PHOTO_H;

  let photoRaf = 0;
  let photoTimer = 0;

  function stop() {
    if (photoTimer) {
      clearTimeout(photoTimer);
      photoTimer = 0;
    }
    if (photoRaf) {
      cancelAnimationFrame(photoRaf);
      photoRaf = 0;
    }
  }

  function applySplit() {
    const photoState = getPhotoState();
    const layout = splitLayout(photoState.split, photoState.photo);
    els.photoSplit.value = String(layout.pct);
    els.photoSplitValue.textContent = layout.label;
    els.photoCanvas.style.clipPath = layout.clipPath;
    els.splitLine.style.left = layout.lineLeft;
    els.splitLine.hidden = layout.lineHidden;
    els.labelLive.hidden = layout.liveHidden;
    els.labelPhoto.hidden = layout.photoHidden;
  }

  function blit() {
    const view = getView();
    if (!view || !getPhotoState().photo) return;
    const pixels = view.photoPixels();
    photoCtx.putImageData(new ImageData(pixels, PHOTO_W, PHOTO_H), 0, 0);
  }

  function scheduleTick(tick) {
    photoTimer = setTimeout(() => {
      photoTimer = 0;
      photoRaf = requestAnimationFrame(tick);
    }, 0);
  }

  function start(waitForTarget) {
    stop();
    const view = getView();
    const photoState = getPhotoState();
    const targetSpp = photoState.spp ?? DEFAULT_MAX_SPP;
    view.photoBegin(PHOTO_W, PHOTO_H);
    els.photoCanvas.hidden = false;
    els.photoControls.hidden = false;
    els.viewport.classList.add("frozen");
    els.viewHint.textContent = "Camera frozen for reference photo — toggle Photo off to orbit.";
    applySplit();

    if (waitForTarget) delete document.body.dataset.ready;

    function tick() {
      const currentView = getView();
      if (!getPhotoState().photo || !currentView) return;
      const t0 = performance.now();
      do {
        currentView.photoStep(1);
      } while (performance.now() - t0 < FRAME_BUDGET_MS && currentView.photoProgress() < targetSpp);

      const prog = currentView.photoProgress();
      blit();
      els.photoProgress.textContent = photoProgressText(prog, targetSpp);

      if (prog < targetSpp) {
        scheduleTick(tick);
      } else {
        photoRaf = 0;
        document.body.dataset.ready = "true";
      }
    }

    if (waitForTarget) {
      tick();
    } else {
      els.photoProgress.textContent = photoProgressText(0, targetSpp);
      scheduleTick(tick);
      document.body.dataset.ready = "true";
    }
  }

  function updateChrome() {
    const active = getPhotoState().photo;
    els.photoToggle.setAttribute("aria-pressed", String(active));
    if (!active) {
      stop();
      els.photoCanvas.hidden = true;
      els.photoControls.hidden = true;
      els.splitLine.hidden = true;
      els.labelLive.hidden = true;
      els.labelPhoto.hidden = true;
      els.viewport.classList.remove("frozen");
      els.viewHint.textContent = "Drag to orbit, scroll to zoom.";
    }
  }

  return { stop, applySplit, start, updateChrome };
}
