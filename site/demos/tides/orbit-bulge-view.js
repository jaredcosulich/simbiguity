// orbit-bulge-view.js — Earth-Moon-Sun orbital diagram & equilibrium tidal bulges.

import { prepareCanvas } from "./canvas-utils.js";

/**
 * Draws a polar-view Earth-Moon-Sun tidal bulge diagram onto `canvas`.
 * Uses `ring` from `sky.evalBulgeRing(...)` so the bulge shapes, Moon/Sun
 * alignment, and equator-vs-latitude attenuation come directly from Rust.
 *
 * @param {HTMLCanvasElement} canvas
 * @param {object} ring decoded output of `sky.evalBulgeRing`
 * @param {{ compareLatitude?: number | null, observerLonDeg?: number }} [opts]
 */
export function drawOrbitBulgeView(canvas, ring, opts = {}) {
  const { ctx, width: w, height: h } = prepareCanvas(canvas, 540, 290);
  if (!ctx || !ring) return;

  const compareLat = opts.compareLatitude ?? null;
  const cx = w * 0.43;
  const cy = h * 0.52;
  const earthR = Math.min(w, h) * 0.16;
  const bulgeScale = earthR * 0.95;

  // Deep twilight sky backdrop
  const bg = ctx.createLinearGradient(0, 0, w, h);
  bg.addColorStop(0, "#0b1324");
  bg.addColorStop(1, "#162440");
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, w, h);

  // Subtle starfield dots (deterministic)
  ctx.fillStyle = "rgba(255, 255, 255, 0.35)";
  for (let i = 0; i < 28; i++) {
    const sx = ((i * 97 + 23) % 100) * 0.01 * w;
    const sy = ((i * 53 + 17) % 100) * 0.01 * h;
    ctx.fillRect(sx, sy, 1.5, 1.5);
  }

  // Sun stays to the right (+x); Moon orbits by `elongationDeg` counter-clockwise.
  const sunAngle = 0;
  const moonAngle = -(ring.elongationDeg * Math.PI) / 180;
  const rotOffset = -(ring.sunSubLonDeg * Math.PI) / 180;

  // Lunar orbit ring
  const orbitR = Math.min(w * 0.34, h * 0.36);
  ctx.save();
  ctx.strokeStyle = "rgba(148, 163, 184, 0.25)";
  ctx.setLineDash([4, 4]);
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.arc(cx, cy, orbitR, 0, Math.PI * 2);
  ctx.stroke();
  ctx.restore();

  // Sunlight rays indicator from the right edge
  const sunX = Math.min(w - 34, cx + orbitR + 62);
  const sunY = cy;
  const sunGlow = ctx.createRadialGradient(sunX, sunY, 6, sunX, sunY, 34);
  sunGlow.addColorStop(0, "#fde047");
  sunGlow.addColorStop(0.55, "rgba(250, 204, 21, 0.45)");
  sunGlow.addColorStop(1, "rgba(250, 204, 21, 0)");
  ctx.fillStyle = sunGlow;
  ctx.beginPath();
  ctx.arc(sunX, sunY, 34, 0, Math.PI * 2);
  ctx.fill();

  ctx.fillStyle = "#facc15";
  ctx.beginPath();
  ctx.arc(sunX, sunY, 15, 0, Math.PI * 2);
  ctx.fill();
  ctx.fillStyle = "#fef9c3";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText("Sun", sunX, sunY + 28);

  // Solar-only bulge dashed ellipse (teaches the 0.46x solar contribution)
  if (ring.points && ring.points.length > 0) {
    drawRingPolygon(ctx, cx, cy, earthR, bulgeScale, ring.points, rotOffset, (p) => p.solarM, {
      stroke: "rgba(250, 204, 21, 0.65)",
      fill: "rgba(250, 204, 21, 0.09)",
      dash: [4, 3],
      lineWidth: 1.5,
    });

    // Equatorial total equilibrium bulge
    drawRingPolygon(
      ctx,
      cx,
      cy,
      earthR,
      bulgeScale,
      ring.points,
      rotOffset,
      (p) => p.equatorTotalM,
      {
        stroke: "#38bdf8",
        fill: "rgba(56, 189, 248, 0.24)",
        lineWidth: 2.2,
      },
    );

    // High-latitude bulge comparison overlay when requested
    if (compareLat !== null && compareLat > 0) {
      drawRingPolygon(ctx, cx, cy, earthR, bulgeScale, ring.points, rotOffset, (p) => p.totalM, {
        stroke: "#fb923c",
        fill: "rgba(251, 146, 60, 0.22)",
        lineWidth: 2.2,
      });
    }
  }

  // Earth disc
  const earthGrad = ctx.createRadialGradient(cx - 6, cy - 6, 4, cx, cy, earthR);
  earthGrad.addColorStop(0, "#22c55e");
  earthGrad.addColorStop(0.55, "#15803d");
  earthGrad.addColorStop(1, "#0f4c5c");
  ctx.fillStyle = earthGrad;
  ctx.beginPath();
  ctx.arc(cx, cy, earthR, 0, Math.PI * 2);
  ctx.fill();
  ctx.strokeStyle = "rgba(255, 255, 255, 0.4)";
  ctx.lineWidth = 1.2;
  ctx.stroke();

  // Observer marker on Earth's surface if specified
  if (typeof opts.observerLonDeg === "number") {
    const theta = (opts.observerLonDeg * Math.PI) / 180 + rotOffset;
    const ox = cx + Math.cos(theta) * earthR;
    const oy = cy - Math.sin(theta) * earthR;
    ctx.fillStyle = "#f43f5e";
    ctx.beginPath();
    ctx.arc(ox, oy, 4.5, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = "#ffffff";
    ctx.lineWidth = 1.4;
    ctx.stroke();
  }

  ctx.fillStyle = "#ecfdf5";
  ctx.font = "600 11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText("Earth", cx, cy + 4);

  // Moon along its orbit
  const mx = cx + Math.cos(moonAngle) * orbitR;
  const my = cy + Math.sin(moonAngle) * orbitR;
  ctx.fillStyle = "#e2e8f0";
  ctx.beginPath();
  ctx.arc(mx, my, 10, 0, Math.PI * 2);
  ctx.fill();
  ctx.strokeStyle = "#94a3b8";
  ctx.lineWidth = 1;
  ctx.stroke();
  // Shade night half of Moon (away from +x Sun)
  ctx.fillStyle = "#334155";
  ctx.beginPath();
  ctx.arc(mx, my, 10, Math.PI * 0.5, Math.PI * 1.5);
  ctx.fill();
  ctx.fillStyle = "#e2e8f0";
  ctx.fillText("Moon", mx, my + 22);

  // Legend
  ctx.textAlign = "left";
  ctx.font = "600 11px system-ui, sans-serif";
  let ly = 18;
  drawLegendItem(ctx, 12, ly, "#38bdf8", "Equatorial total bulge (0° N)");
  ly += 16;
  if (compareLat !== null && compareLat > 0) {
    drawLegendItem(ctx, 12, ly, "#fb923c", `Selected latitude (${Math.round(compareLat)}° N)`);
    ly += 16;
  }
  drawLegendItem(ctx, 12, ly, "#facc15", "Solar bulge (0.46× lunar)");

  // Alignment angle annotation
  ctx.fillStyle = "#cbd5e1";
  ctx.font = "11px ui-monospace, SFMono-Regular, monospace";
  ctx.textAlign = "right";
  ctx.fillText(`Elongation ${Math.round(ring.elongationDeg)}°`, w - 12, 18);
  const _ = sunAngle;
}

function drawRingPolygon(ctx, cx, cy, earthR, scale, points, rotOffset, valueFn, style) {
  ctx.save();
  if (style.dash) ctx.setLineDash(style.dash);
  ctx.beginPath();
  for (let i = 0; i < points.length; i++) {
    const p = points[i];
    const theta = (p.lonDeg * Math.PI) / 180 + rotOffset;
    const r = Math.max(earthR * 0.5, earthR + 12 + valueFn(p) * scale);
    const x = cx + Math.cos(theta) * r;
    const y = cy - Math.sin(theta) * r;
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.closePath();
  if (style.fill) {
    ctx.fillStyle = style.fill;
    ctx.fill();
  }
  ctx.strokeStyle = style.stroke;
  ctx.lineWidth = style.lineWidth;
  ctx.stroke();
  ctx.restore();
}

function drawLegendItem(ctx, x, y, color, label) {
  ctx.fillStyle = color;
  ctx.fillRect(x, y - 8, 10, 8);
  ctx.fillStyle = "#e2e8f0";
  ctx.fillText(label, x + 15, y);
}
