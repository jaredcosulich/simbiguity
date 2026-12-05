// codeyam-generated — DO NOT EDIT.
// codeyam-editor: 0.1.7  protocol: 1  build: dc66171758a855274591780b01f7bc52da48ad83  source-sha256: 947b6530e713ee857258271dd2c1f83a84a6c0dd11ffe3ceb63d8ef260efcee1
// npm/scenario-canvas-backing.js — whether a `<canvas>` target's backing store
// matches the size the browser says it should have, and the part of its box a
// mismatched canvas can actually receive pointer input in. A canvas app that
// sizes its store in CSS pixels under a 2× device scale draws its screen over
// the whole box but maps input 1:1 from CSS pixels, so only its top-left
// quarter hears a click. Stack-agnostic: it reads only the canvas element.
// Split out of scenario-targeting.js, which measures where a pointer step lands.
"use strict";

// The CSS size of the part of `box` an app can receive pointer input in. A
// canvas whose backing store is smaller than its CSS box × devicePixelRatio
// lays its screen out over the whole box but maps input 1:1 from CSS pixels,
// so only the top-left `backingScale` fraction reaches it.
function receivableSize(box, backingScale) {
  const scale = typeof backingScale === "number" && backingScale < 1 ? backingScale : 1;
  return { width: box.width * scale, height: box.height * scale };
}

// How a `<canvas>` target's backing store compares with the size the browser
// says it should have: `canvas.width / (cssWidth × devicePixelRatio)`. 1 is
// healthy; 0.5 is a store sized in CSS pixels under a 2× device scale. `null`
// for a non-canvas target, a healthy one (within a pixel on both axes), or a
// frame that cannot answer — so only a real mismatch is ever reported.
async function canvasBackingScaleOf(locator) {
  if (typeof locator.evaluate !== "function") return null;
  try {
    const scale = await locator.evaluate((el) => {
      if (!(el instanceof HTMLCanvasElement)) return null;
      const rect = el.getBoundingClientRect();
      const dpr = window.devicePixelRatio || 1;
      const expectedW = Math.round(rect.width * dpr);
      const expectedH = Math.round(rect.height * dpr);
      if (expectedW <= 0 || expectedH <= 0) return null;
      if (Math.abs(el.width - expectedW) <= 1 && Math.abs(el.height - expectedH) <= 1) {
        return null;
      }
      return el.width / expectedW;
    });
    return typeof scale === "number" && scale > 0 ? Math.round(scale * 1000) / 1000 : null;
  } catch (_) {
    return null;
  }
}

// The step-line note for a mismatched canvas, naming the area input can reach.
function canvasBackingScaleNote(box, backingScale) {
  const { width, height } = receivableSize(box, backingScale);
  const reach =
    backingScale < 1
      ? `input reaches only the top-left ${Math.round(width)}×${Math.round(height)} CSS px`
      : "the app draws at a higher resolution than the device";
  return `canvas backing store is ${backingScale}× device size — ${reach}`;
}

module.exports = {
  receivableSize,
  canvasBackingScaleOf,
  canvasBackingScaleNote,
};

// Diagnostic script: only this number feeds the capture pipeline id. Bump it
// for a change that alters what a capture reports.
const CAPTURE_VISUAL_CONTRACT = 1;
module.exports.CAPTURE_VISUAL_CONTRACT = CAPTURE_VISUAL_CONTRACT;
