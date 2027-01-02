// diagram.js — strokes the Rust-computed optical ray diagram onto a 2D canvas,
// blits RGBA "what the eye sees" buffers, and maps pointer drag coordinates.

import { OBJECT_MAX_M, OBJECT_MIN_M } from "./state.js";

export const MARGINAL_RAY_KIND = 10;

export const COLORS = Object.freeze({
  0: "#8c96a6", // optical axis / table
  1: "#2563eb", // converging lens / shiny cylinder wall
  2: "#16a34a", // object / table smear band
  3: "#dc2626", // real image
  4: "#9333ea", // virtual image
  5: "#d97706", // principal ray 1 (amber)
  6: "#0284c7", // principal ray 2 (sky)
  7: "#059669", // principal ray 3 (emerald)
  8: "#9333ea", // dashed virtual extension
  9: "#475569", // eye / cornea / cylinder body
  10: "#e11d48", // exact marginal / edge ray (Snell trace)
  11: "#dc2626", // raindrop red ray (656 nm, n = 1.331)
  12: "#16a34a", // raindrop green ray (546 nm, n = 1.335)
  13: "#2563eb", // raindrop blue ray (450 nm, n = 1.340)
  14: "#d97706", // incoming white sunlight ray
  15: "#10b981", // magnifier sharp-focus zone [u_near, F]
});

/** Maps a pointer horizontal coordinate on the diagram to a clamped object distance `u` (m). */
export function objectDistanceFromPointer(clientX, rect, bounds) {
  const frac = (clientX - rect.left) / Math.max(1, rect.width);
  const wx = bounds.xMin + frac * (bounds.xMax - bounds.xMin);
  return Math.min(OBJECT_MAX_M, Math.max(OBJECT_MIN_M, Math.round(-wx * 1000) / 1000));
}

/** Maps a vertical pointer drag over the magnifying glass to a clamped object distance `u` (m). */
export function objectDistanceFromEyeDrag(startU, deltaY, pxPerCm = 36) {
  const deltaM = (-deltaY / Math.max(1, pxPerCm)) * 0.01;
  return Math.min(OBJECT_MAX_M, Math.max(OBJECT_MIN_M, Math.round((startU + deltaM) * 1000) / 1000));
}

/** Draws a filled triangular arrowhead at `(x2, y2)` aligned along `(x1, y1) -> (x2, y2)`. */
export function drawArrowHead(ctx, x1, y1, x2, y2, size = 8) {
  const ang = Math.atan2(y2 - y1, x2 - x1);
  ctx.beginPath();
  ctx.moveTo(x2, y2);
  ctx.lineTo(x2 - size * Math.cos(ang - 0.42), y2 - size * Math.sin(ang - 0.42));
  ctx.lineTo(x2 - size * Math.cos(ang + 0.42), y2 - size * Math.sin(ang + 0.42));
  ctx.closePath();
  ctx.fill();
}

/** Renders one element or focus marker onto `ctx`. */
function drawMarker(ctx, m, result, { mapX, mapY, h, scale, labelColor, showEdgeRays }) {
  const mx = mapX(m.x);
  const my = mapY(m.y);
  if (m.kind === 0 || m.kind === 1) {
    ctx.fillStyle = "#2563eb";
    ctx.beginPath();
    ctx.arc(mx, my, 4 * scale, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = labelColor;
    ctx.fillText(m.kind === 0 ? "F" : "F′", mx, my + 17 * scale);
  } else if (m.kind === 2) {
    ctx.fillStyle = labelColor;
    const lbl =
      result.bench === "anamorphic"
        ? result.anamorphicMirror === "cone"
          ? "Cone"
          : "Cylinder"
        : result.bench === "spectacles"
          ? "Glasses"
          : result.bench === "raindrop"
            ? "Raindrop"
            : "Lens";
    ctx.fillText(lbl, mx, h - 7 * scale);
  } else if (m.kind === 3) {
    ctx.fillStyle = "#16a34a";
    if (result.bench === "magnifier") {
      ctx.fillText("Object", mx, Math.max(15 * scale, my - 10 * scale));
    } else {
      const axisY = mapY(0);
      ctx.fillText("Object", mx, Math.min(h - 7 * scale, axisY + 17 * scale));
    }
  } else if (m.kind === 4) {
    ctx.fillStyle = m.value > 0.5 ? "#dc2626" : "#9333ea";
    const offset = my < h * 0.5 ? -9 * scale : 16 * scale;
    ctx.fillText(
      m.value > 0.5 ? "Real image" : "Virtual image",
      mx,
      Math.min(h - 7 * scale, Math.max(15 * scale, my + offset)),
    );
  } else if (m.kind === 5) {
    ctx.fillStyle = labelColor;
    ctx.beginPath();
    ctx.arc(mx, my, 4 * scale, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillText(result.bench === "anamorphic" ? "Eye" : "Retina", mx, Math.max(15 * scale, my - 10 * scale));
  } else if (m.kind === 6) {
    ctx.fillStyle = m.value > 0.5 ? "#16a34a" : "#dc2626";
    ctx.beginPath();
    ctx.arc(mx, my, 5 * scale, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillText(m.value > 0.5 ? "Sharp focus" : "Out of focus", mx, my + 18 * scale);
  } else if (m.kind === 7) {
    ctx.fillStyle = "#16a34a";
    ctx.fillText("Table smear", mx, my + 16 * scale);
  } else if (m.kind === 8 && showEdgeRays) {
    ctx.fillStyle = COLORS[MARGINAL_RAY_KIND];
    ctx.beginPath();
    ctx.arc(mx, my, 4 * scale, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillText("Marginal", mx, Math.max(15 * scale, my - 10 * scale));
  } else if (m.kind === 9) {
    ctx.fillStyle = labelColor;
    const bow = result.internalReflections === 2 ? "Secondary" : "Primary";
    ctx.fillText(`${bow} ${m.value.toFixed(1)}°`, mx, Math.min(h - 7 * scale, Math.max(15 * scale, my)));
  } else if (m.kind === 10) {
    ctx.fillStyle = "#059669";
    ctx.fillText("Focus zone", mx, Math.min(h - 7 * scale, my + 32 * scale));
  }
}

/** Strokes all Rust-computed ray segments and element markers onto `canvas`. */
export function drawDiagram(canvas, result, { dpr = 1, dark = false, edgeRays } = {}) {
  const showEdgeRays = edgeRays ?? (result.edgeRays !== false);
  const scale = Math.min(dpr || 1, 2);
  const w = Math.max(320, Math.round((canvas.clientWidth || 320) * scale));
  const h = Math.max(200, Math.round((canvas.clientHeight || 200) * scale));
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  const ctx = canvas.getContext("2d");
  ctx.fillStyle = dark ? "#14171f" : "#faf9f6";
  ctx.fillRect(0, 0, w, h);

  const padX = 28 * scale;
  const padY = 24 * scale;
  const { xMin, xMax, yMin, yMax } = result.bounds;
  const mapX = (x) => padX + ((x - xMin) / (xMax - xMin)) * (w - 2 * padX);
  const mapY = (y) => h - padY - ((y - yMin) / (yMax - yMin)) * (h - 2 * padY);

  for (const s of result.segments) {
    if (s.kind === MARGINAL_RAY_KIND && !showEdgeRays) continue;
    const x1 = mapX(s.x1);
    const y1 = mapY(s.y1);
    const x2 = mapX(s.x2);
    const y2 = mapY(s.y2);
    const color = COLORS[s.kind] ?? "#64748b";

    ctx.save();
    ctx.strokeStyle = color;
    ctx.fillStyle = color;
    if (s.kind === 15) {
      ctx.globalAlpha = 0.35;
      ctx.lineWidth = 8 * scale;
      ctx.lineCap = "round";
    } else {
      ctx.lineWidth = (s.kind === 1 || s.kind === 2 || s.kind === 3 || s.kind === 4 ? 2.6 : 1.7) * scale;
    }
    if (s.style === 1) ctx.setLineDash([6 * scale, 4 * scale]);

    ctx.beginPath();
    ctx.moveTo(x1, y1);
    ctx.lineTo(x2, y2);
    ctx.stroke();

    if (s.style === 2) {
      drawArrowHead(ctx, x1, y1, x2, y2, 8 * scale);
    }
    ctx.restore();
  }

  ctx.save();
  ctx.font = `600 ${Math.round(12 * scale)}px system-ui, sans-serif`;
  ctx.textAlign = "center";
  const labelColor = dark ? "#e2e8f0" : "#1e293b";
  const markerView = { mapX, mapY, h, scale, labelColor, showEdgeRays };
  for (const m of result.markers) {
    drawMarker(ctx, m, result, markerView);
  }
  ctx.restore();
}

/** Copies a Rust-computed RGBA buffer of size `w × h` onto `canvas`. */
export function blitRgba(canvas, rgba, w, h) {
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  const ctx = canvas.getContext("2d");
  ctx.putImageData(new ImageData(new Uint8ClampedArray(rgba), w, h), 0, 0);
}
