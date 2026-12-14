// spatial-map.js — renders the 2D reaction-diffusion landscape RGBA buffer
// from simbiguity-life-wasm onto an interactive canvas and maps pointer events
// to normalized landscape coordinates (u, v) where v = 1 is north.

/**
 * Converts a pointer event's client coordinates over `rect` into normalized
 * landscape coordinates `{ u, v }` in `[0, 1]²` (`v = 0` south, `v = 1` north).
 * Returns `null` when `rect` has zero width or height. Pure.
 * @param {number} clientX
 * @param {number} clientY
 * @param {{ left: number, top: number, width: number, height: number }} rect
 */
export function clientToLandscapeUv(clientX, clientY, rect) {
  if (!rect || rect.width <= 0 || rect.height <= 0) return null;
  const u = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
  // Canvas Y increases downward, while simulation Z increases northward (upward).
  const v = Math.max(0, Math.min(1, 1 - (clientY - rect.top) / rect.height));
  return { u, v };
}

/**
 * Returns contextual secondary chart titles and legend labels for each spatial
 * preset slug (`invasion`, `spirals`, `refuge`, `migration`). Pure.
 * @param {string} preset
 */
export function spatialChartMeta(preset) {
  if (preset === "invasion") {
    return {
      secondaryPlotTitle: "Wave front profile u(r)",
      secondaryPlotCaption: "Fisher–KPP front",
      secondaryLegendA: "Rabbit density along diagonal",
      secondaryLegendB: "",
    };
  }
  if (preset === "migration") {
    return {
      secondaryPlotTitle: "Herd vs grazing latitude",
      secondaryPlotCaption: "north–south z(t)",
      secondaryLegendA: "Herd center of mass z",
      secondaryLegendB: "Peak seasonal grazing z",
    };
  }
  return {
    secondaryPlotTitle: "Phase plane (prey, pred)",
    secondaryPlotCaption: "spatial vs point",
    secondaryLegendA: "Spatial landscape mean",
    secondaryLegendB: "Well-mixed point model",
  };
}

let offscreenCanvas = null;

/**
 * Blits the `nx × nz` RGBA landscape buffer onto `canvas` and draws compact
 * compass / grazing telemetry overlays.
 * @param {HTMLCanvasElement} canvas
 * @param {Uint8ClampedArray} rgba
 * @param {Record<string, any>} r
 */
export function drawSpatialMap(canvas, rgba, r) {
  if (!canvas || !rgba || rgba.length === 0) return;
  const nx = Math.max(1, Math.round(Number(r?.grid_nx ?? 64)));
  const nz = Math.max(1, Math.round(Number(r?.grid_nz ?? 64)));
  if (rgba.length < nx * nz * 4) return;

  const ctx = canvas.getContext("2d");
  if (!ctx) return;

  const dpr = Math.min((typeof window !== "undefined" && window.devicePixelRatio) || 1, 2);
  const cssW = canvas.clientWidth || 320;
  const cssH = canvas.clientHeight || 280;
  const pxW = Math.max(1, Math.round(cssW * dpr));
  const pxH = Math.max(1, Math.round(cssH * dpr));
  if (canvas.width !== pxW || canvas.height !== pxH) {
    canvas.width = pxW;
    canvas.height = pxH;
  }

  if (!offscreenCanvas || offscreenCanvas.width !== nx || offscreenCanvas.height !== nz) {
    offscreenCanvas = document.createElement("canvas");
    offscreenCanvas.width = nx;
    offscreenCanvas.height = nz;
  }
  const offCtx = offscreenCanvas.getContext("2d");
  if (!offCtx) return;
  const img = new ImageData(new Uint8ClampedArray(rgba), nx, nz);
  offCtx.putImageData(img, 0, 0);

  ctx.save();
  ctx.scale(dpr, dpr);
  ctx.imageSmoothingEnabled = true;
  ctx.clearRect(0, 0, cssW, cssH);
  ctx.drawImage(offscreenCanvas, 0, 0, cssW, cssH);

  // Draw seasonal grazing peak band indicator in migration preset.
  if (r?.preset === "migration" && Number.isFinite(Number(r.grazing_z))) {
    const depth = nz * 0.5;
    const peakY = cssH * (1 - Math.max(0, Math.min(1, Number(r.grazing_z) / depth)));
    ctx.strokeStyle = "rgba(255, 255, 255, 0.72)";
    ctx.setLineDash([5, 4]);
    ctx.lineWidth = 1.4;
    ctx.beginPath();
    ctx.moveTo(0, peakY);
    ctx.lineTo(cssW, peakY);
    ctx.stroke();
    ctx.setLineDash([]);
  }

  // Subtle corner telemetry pill
  ctx.fillStyle = "rgba(20, 24, 32, 0.72)";
  ctx.fillRect(8, 8, 128, 22);
  ctx.fillStyle = "#f7f5ef";
  ctx.font = "600 11px system-ui, -apple-system, sans-serif";
  ctx.fillText(`t = ${Number(r?.time ?? 0).toFixed(1)}  ·  ${nx}×${nz}`, 14, 23);

  ctx.fillStyle = "rgba(20, 24, 32, 0.65)";
  ctx.fillRect(cssW - 26, 8, 18, 20);
  ctx.fillStyle = "#f7f5ef";
  ctx.textAlign = "center";
  ctx.fillText("N", cssW - 17, 22);
  ctx.textAlign = "left";
  ctx.restore();
}
