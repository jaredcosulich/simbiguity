// render-scale.js — pure temporal-upscaler presets, native-vs-internal
// viewport sizing, scale lock normalization, and frame-cost scale stepping.

/** FSR 2-style Performance temporal upscale render scale (50 % per axis). */
export const UPSCALER_MIN_SCALE = 0.5;

/** FSR 2-style Balanced temporal upscale render scale (~59 % per axis). */
export const UPSCALER_BALANCED_SCALE = 0.59;

/** FSR 2-style Quality temporal upscale render scale (67 % per axis). */
export const UPSCALER_QUALITY_SCALE = 0.67;

/** FSR 2-style Ultra Quality temporal upscale render scale (77 % per axis). */
export const UPSCALER_ULTRA_QUALITY_SCALE = 0.77;

/** Native full-resolution render scale (100 % per axis). */
export const NATIVE_SCALE = 1.0;

/**
 * Computes native display output dimensions and dynamically scaled internal
 * render dimensions for temporal upscaling. Output (`displayWidth × displayHeight`)
 * is ALWAYS at native canvas resolution; only internal shading scales with `renderScale`.
 */
export function resolveViewportDimensions(
  clientWidth,
  clientHeight,
  dpr = 1,
  renderScale = NATIVE_SCALE,
  minScale = UPSCALER_MIN_SCALE,
) {
  const safeDpr = typeof dpr === "number" && Number.isFinite(dpr) && dpr > 0 ? dpr : 1;
  const cw = typeof clientWidth === "number" && Number.isFinite(clientWidth) && clientWidth > 0 ? clientWidth : 1;
  const ch = typeof clientHeight === "number" && Number.isFinite(clientHeight) && clientHeight > 0 ? clientHeight : 1;
  const displayWidth = Math.max(1, Math.round(cw * safeDpr));
  const displayHeight = Math.max(1, Math.round(ch * safeDpr));
  const floor = typeof minScale === "number" && Number.isFinite(minScale)
    ? Math.max(0.25, Math.min(1, minScale))
    : UPSCALER_MIN_SCALE;
  const scale = typeof renderScale === "number" && Number.isFinite(renderScale)
    ? Math.max(floor, Math.min(1, renderScale))
    : NATIVE_SCALE;
  const renderWidth = Math.max(1, Math.min(displayWidth, Math.round(displayWidth * scale)));
  const renderHeight = Math.max(1, Math.min(displayHeight, Math.round(displayHeight * scale)));
  return {
    displayWidth,
    displayHeight,
    renderWidth,
    renderHeight,
    scale,
    upscaling: scale < 0.999,
  };
}

/**
 * Normalizes a requested render-scale lock into either `null` (auto) or a
 * clamped numeric scale inside `[minScale, 1]`.
 */
export function normalizeScaleLock(scale, minScale = UPSCALER_MIN_SCALE) {
  if (scale === null || scale === undefined || scale === "auto") {
    return null;
  }
  const num = Number(scale);
  if (!Number.isFinite(num)) {
    return null;
  }
  const floor = typeof minScale === "number" && Number.isFinite(minScale)
    ? Math.max(0.25, Math.min(1, minScale))
    : UPSCALER_MIN_SCALE;
  return Math.max(floor, Math.min(1, num));
}

/**
 * Computes the next dynamic render scale and calm streak from the measured
 * frame load (`load`), respecting any active `scaleLock`.
 */
export function stepRenderScale({
  scale,
  scaleLock,
  calm,
  minScale,
  maxScale = NATIVE_SCALE,
  budgetMs,
  calmFrames,
  recover,
  load,
}) {
  const cap = typeof maxScale === "number" && Number.isFinite(maxScale)
    ? Math.max(minScale, Math.min(NATIVE_SCALE, maxScale))
    : NATIVE_SCALE;
  if (scaleLock !== null) {
    return { scale: scaleLock, calm: 0 };
  }
  if (load > 0.85 * budgetMs) {
    // Pixel work scales with area: aim the next frame at 70 % of budget.
    const shrink = Math.sqrt((0.7 * budgetMs) / load);
    return { scale: Math.min(cap, Math.max(minScale, scale * shrink)), calm: 0 };
  }
  if (load < 0.5 * budgetMs) {
    const nextCalm = calm + 1;
    const nextScale = nextCalm >= calmFrames ? Math.min(cap, scale + recover) : Math.min(cap, scale);
    return { scale: nextScale, calm: nextCalm };
  }
  return { scale: Math.min(cap, scale), calm: 0 };
}
