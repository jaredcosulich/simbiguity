/**
 * Helmholtz silent-source visualizers: isometric 3D glass globe and
 * 32-electrode voltage overlay chart.
 */

import { divergingColor, drawArrow } from "./draw-utils.js";

const GLOBE_YAW = 0.45;
const GLOBE_PITCH = 0.35;

export function projectGlobePoint(x, y, z, cx, cy, R, headR = 0.092) {
  const nx = x / headR;
  const ny = y / headR;
  const nz = z / headR;
  const rx = nx * Math.cos(GLOBE_YAW) + nz * Math.sin(GLOBE_YAW);
  const rz1 = -nx * Math.sin(GLOBE_YAW) + nz * Math.cos(GLOBE_YAW);
  const ry = ny * Math.cos(GLOBE_PITCH) - rz1 * Math.sin(GLOBE_PITCH);
  const depth = ny * Math.sin(GLOBE_PITCH) + rz1 * Math.cos(GLOBE_PITCH);
  return { px: cx + rx * R, py: cy - ry * R, depth };
}

export function drawGlassGlobe(canvas, sensors, sources, mode, title) {
  const ctx = canvas.getContext("2d");
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  const cx = w / 2;
  const cy = h / 2 + 8;
  const R = Math.min(w, h) * 0.39;
  const headR = 0.092;

  ctx.fillStyle = "#212529";
  ctx.font = "700 13px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText(title, cx, 18);

  // Glass sphere shell
  const grad = ctx.createRadialGradient(cx - R * 0.3, cy - R * 0.35, R * 0.1, cx, cy, R);
  grad.addColorStop(0, "rgba(255, 255, 255, 0.92)");
  grad.addColorStop(0.7, "rgba(231, 245, 255, 0.45)");
  grad.addColorStop(1, "rgba(165, 216, 255, 0.35)");
  ctx.beginPath();
  ctx.arc(cx, cy, R, 0, Math.PI * 2);
  ctx.fillStyle = grad;
  ctx.fill();
  ctx.strokeStyle = "#74c0fc";
  ctx.lineWidth = 2;
  ctx.stroke();

  // Equator ellipse
  ctx.beginPath();
  ctx.ellipse(cx, cy, R, R * Math.sin(GLOBE_PITCH), 0, 0, Math.PI * 2);
  ctx.strokeStyle = "rgba(51, 154, 240, 0.25)";
  ctx.lineWidth = 1;
  ctx.stroke();

  let maxV = 1e-6;
  for (const s of sensors) {
    maxV = Math.max(maxV, Math.abs(s.vTrueUv));
  }

  for (const s of sensors) {
    const p = projectGlobePoint(s.x, s.y, s.z, cx, cy, R, headR);
    const v = mode === "true" ? s.vTrueUv : s.vCombinedUv;
    const [r, g, b] = divergingColor(v / maxV, "eeg");
    ctx.beginPath();
    ctx.arc(p.px, p.py, p.depth >= 0 ? 4.2 : 2.8, 0, Math.PI * 2);
    ctx.fillStyle = `rgba(${r},${g},${b},${p.depth >= 0 ? 0.95 : 0.4})`;
    ctx.fill();
    ctx.strokeStyle = p.depth >= 0 ? "#343a40" : "rgba(52,58,64,0.3)";
    ctx.lineWidth = 1;
    ctx.stroke();
  }

  let maxM = 1e-6;
  for (const src of sources) {
    const m = mode === "true" ? src.trueMoment : src.combinedMoment;
    maxM = Math.max(maxM, Math.hypot(m[0], m[1], m[2]));
  }
  const arrowScale = 0.032 / Math.max(maxM, 1);

  for (const src of sources) {
    const m = mode === "true" ? src.trueMoment : src.combinedMoment;
    const mag = Math.hypot(m[0], m[1], m[2]);
    const p0 = projectGlobePoint(src.x, src.y, src.z, cx, cy, R, headR);

    if (mag < 0.08) {
      ctx.beginPath();
      ctx.arc(p0.px, p0.py, 2, 0, Math.PI * 2);
      ctx.fillStyle = "rgba(134, 142, 150, 0.45)";
      ctx.fill();
      continue;
    }

    const p1 = projectGlobePoint(
      src.x + m[0] * arrowScale,
      src.y + m[1] * arrowScale,
      src.z + m[2] * arrowScale,
      cx,
      cy,
      R,
      headR,
    );
    const color = mode === "true" ? "#e03131" : "#7048e8";
    drawArrow(ctx, p0.px, p0.py, p1.px, p1.py, color, "rgba(255,255,255,0.75)");
  }
}

export function drawSensorComparison(canvas, sensors) {
  const ctx = canvas.getContext("2d");
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  const pad = { left: 46, right: 16, top: 24, bottom: 26 };
  const plotW = w - pad.left - pad.right;
  const plotH = h - pad.top - pad.bottom;
  const midY = pad.top + plotH / 2;

  let maxV = 1e-6;
  for (const s of sensors) {
    maxV = Math.max(maxV, Math.abs(s.vTrueUv), Math.abs(s.vCombinedUv));
  }

  ctx.strokeStyle = "#ced4da";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(pad.left, midY);
  ctx.lineTo(w - pad.right, midY);
  ctx.stroke();

  ctx.fillStyle = "#495057";
  ctx.font = "10px monospace";
  ctx.textAlign = "right";
  ctx.fillText(`+${maxV.toFixed(1)} µV`, pad.left - 5, pad.top + 8);
  ctx.fillText("0", pad.left - 5, midY + 3);
  ctx.fillText(`-${maxV.toFixed(1)} µV`, pad.left - 5, h - pad.bottom);

  const step = plotW / sensors.length;
  sensors.forEach((s, i) => {
    const x = pad.left + (i + 0.5) * step;
    const yTrue = midY - (s.vTrueUv / maxV) * (plotH * 0.44);
    const yComb = midY - (s.vCombinedUv / maxV) * (plotH * 0.44);

    ctx.strokeStyle = "#adb5bd";
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(x, midY);
    ctx.lineTo(x, yTrue);
    ctx.stroke();

    ctx.beginPath();
    ctx.arc(x, yTrue, 4.5, 0, Math.PI * 2);
    ctx.fillStyle = "#e03131";
    ctx.fill();

    ctx.beginPath();
    ctx.arc(x, yComb, 6.2, 0, Math.PI * 2);
    ctx.strokeStyle = "#7048e8";
    ctx.lineWidth = 1.8;
    ctx.stroke();
  });

  ctx.fillStyle = "#495057";
  ctx.font = "11px system-ui, sans-serif";
  ctx.textAlign = "center";
  ctx.fillText("32 Scalp Electrodes (red dot = Arrangement A, purple ring = Arrangement B)", w / 2, h - 7);
}
