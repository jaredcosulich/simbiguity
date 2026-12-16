// soil-panel.js — 2D cut-away soil moisture heatmap and root architecture renderer.
// Draws the coupled simbiguity-moisture Richards grid and simbiguity-plants
// RootSystem segments below the 3D garden canvas, with watering-can pointer input.

import {
  drawRootSegments,
  drawSoilAxes,
  drawSoilBadges,
  drawTurfAndCollars,
} from "./soil-overlays.js";

const SOIL_HALF_W_M = 1.2;
const SOIL_DEPTH_M = 1.5;
const PAD_LEFT = 46;
const PAD_RIGHT = 14;
const PAD_TOP = 24;
const PAD_BOTTOM = 24;

/** Maps volumetric soil water content `theta` (m³/m³) to an earthy RGB colour. */
export function moistureToRgb(theta) {
  const t = Math.max(0, Math.min(1, (theta - 0.12) / 0.28));
  if (t < 0.45) {
    const u = t / 0.45;
    return [
      Math.round(202 + (134 - 202) * u),
      Math.round(166 + (98 - 166) * u),
      Math.round(122 + (66 - 122) * u),
    ];
  }
  const u = (t - 0.45) / 0.55;
  return [
    Math.round(134 + (44 - 134) * u),
    Math.round(98 + (84 - 98) * u),
    Math.round(66 + (118 - 66) * u),
  ];
}

/** Converts soil metric `(xM, yM)` (`yM <= 0`) to canvas pixels inside `plot`. */
export function soilToCanvas(xM, yM, plot) {
  const fx = (xM + SOIL_HALF_W_M) / (2 * SOIL_HALF_W_M);
  const fy = Math.max(0, Math.min(1, -yM / SOIL_DEPTH_M));
  return [plot.x + fx * plot.w, plot.y + fy * plot.h];
}

/** Computes the plot rectangle inside a soil canvas of pixel dimensions `(width, height)`. */
export function computePlotRect(width, height) {
  const dpr = Math.max(1, width / 680);
  const left = Math.round(PAD_LEFT * dpr);
  const right = Math.round(PAD_RIGHT * dpr);
  const top = Math.round(PAD_TOP * dpr);
  const bottom = Math.round(PAD_BOTTOM * dpr);
  return {
    x: left,
    y: top,
    w: Math.max(10, width - left - right),
    h: Math.max(10, height - top - bottom),
    dpr,
  };
}

/** Converts a pointer client event on `canvas` into normalized `(xFrac, depthFrac)` in `[0, 1]²`. */
export function pointerToSoilFrac(canvas, clientX, clientY) {
  const rect = canvas.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return null;
  const px = (clientX - rect.left) * (canvas.width / rect.width);
  const py = (clientY - rect.top) * (canvas.height / rect.height);
  const plot = computePlotRect(canvas.width, canvas.height);
  const xFrac = (px - plot.x) / plot.w;
  const depthFrac = (py - plot.y) / plot.h;
  if (xFrac < 0 || xFrac > 1 || depthFrac < 0 || depthFrac > 1) return null;
  return { xFrac, depthFrac };
}

/** Binds click-and-drag watering-can pointer events on the cut-away soil canvas. */
export function bindSoilWatering(soilCanvas, onWaterSoil) {
  if (!soilCanvas) return;
  let pouring = false;
  const pourAtEvent = (e) => {
    const hit = pointerToSoilFrac(soilCanvas, e.clientX, e.clientY);
    if (hit) onWaterSoil(hit.xFrac, hit.depthFrac, 1.1);
  };
  soilCanvas.addEventListener("pointerdown", (e) => {
    pouring = true;
    soilCanvas.setPointerCapture?.(e.pointerId);
    pourAtEvent(e);
  });
  soilCanvas.addEventListener("pointermove", (e) => {
    if (pouring) pourAtEvent(e);
  });
  const stopPour = () => { pouring = false; };
  soilCanvas.addEventListener("pointerup", stopPour);
  soilCanvas.addEventListener("pointercancel", stopPour);
}

let offscreenCanvas = null;

function drawSoilHeatmap(ctx, plot, soil) {
  if (!soil || soil.nx <= 0 || soil.ny <= 0 || soil.moisture.length < soil.nx * soil.ny) return;
  if (!offscreenCanvas) offscreenCanvas = document.createElement("canvas");
  if (offscreenCanvas.width !== soil.nx) offscreenCanvas.width = soil.nx;
  if (offscreenCanvas.height !== soil.ny) offscreenCanvas.height = soil.ny;
  const octx = offscreenCanvas.getContext("2d");
  const img = octx.createImageData(soil.nx, soil.ny);
  const data = img.data;
  for (let i = 0; i < soil.nx * soil.ny; i++) {
    const [r, g, b] = moistureToRgb(soil.moisture[i]);
    const p = i * 4;
    data[p] = r;
    data[p + 1] = g;
    data[p + 2] = b;
    data[p + 3] = 255;
  }
  octx.putImageData(img, 0, 0);
  ctx.save();
  ctx.imageSmoothingEnabled = true;
  ctx.drawImage(offscreenCanvas, plot.x, plot.y, plot.w, plot.h);
  ctx.restore();
}

/** Renders the cut-away soil moisture field, root architecture, and annotations. */
export function drawSoilPanel(canvas, soil, segments, readouts) {
  if (!canvas) return;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const dpr = Math.min(2, (typeof window !== "undefined" && window.devicePixelRatio) || 1);
  const cw = Math.max(320, Math.round((canvas.clientWidth || 680) * dpr));
  const ch = Math.max(160, Math.round((canvas.clientHeight || 240) * dpr));
  if (canvas.width !== cw || canvas.height !== ch) {
    canvas.width = cw;
    canvas.height = ch;
  }

  const plot = computePlotRect(cw, ch);
  ctx.clearRect(0, 0, cw, ch);
  ctx.fillStyle = "#f4f1ea";
  ctx.fillRect(0, 0, cw, ch);

  drawSoilHeatmap(ctx, plot, soil);
  drawTurfAndCollars(ctx, plot, readouts, soilToCanvas);
  drawSoilAxes(ctx, plot, soilToCanvas);
  drawRootSegments(ctx, plot, segments, soilToCanvas);

  ctx.strokeStyle = "#cbc5b8";
  ctx.lineWidth = Math.max(1, plot.dpr);
  ctx.strokeRect(plot.x, plot.y, plot.w, plot.h);

  drawSoilBadges(ctx, plot, readouts);
}
